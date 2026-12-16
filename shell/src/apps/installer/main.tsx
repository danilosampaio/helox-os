import { HardDrive, TriangleAlert } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

import { Button } from "../../components/ui/button";
import { errorText, language, t } from "../../messages";
import { Gauge, sizeText } from "../../meters";
import { call } from "../client";
import { ALIGN, GB, SECTOR, type DiskInfo, type Free, type Look, type Partition, mostToFree, pieces, sectorsLeft, toOffer, within } from "./room";

type Disks = { live: boolean; disks: DiskInfo[] };
/** Where Helox is to go: a stretch of free space, of which so many sectors are taken, or a partition that is there. */
type Place = { disk: DiskInfo; free?: Free; partition?: Partition };
type Status = { started: boolean; step: string | null; percent: number | null; error: string | null; name?: string | null; entry?: string | null; noEntry?: string | null; next?: boolean; done: boolean; ended: boolean };

/** Another system's partition that is to give room: made smaller, or taken out whole. */
type Room = { disk: DiskInfo; partition: Partition; deed: "shrink" | "delete"; look: Look | null };
/** A change that can be taken back: the partition as large as it was. */
type Undo = { disk: string; number: number; sectors: number; freed: number };

/** The name of a disk as a person would say it: what follows "disk." in Redox's name for it. */
const diskName = (path: string) => path.replace(/^\/scheme\/disk\.?/, "").replace(/\/(\d+)$/, " · $1");

const COLOURS = { efi: "bg-muted-foreground/50", theirs: "bg-muted-foreground/25", chosen: "bg-primary/45", free: "border border-dashed border-primary" } as const;

/** The disk as a bar: each partition as wide as its share, and none too narrow to be seen. */
function Bar({ label, parts }: { label: string; parts: ReturnType<typeof pieces> }) {
  return (
    <div className="grid grid-cols-[4rem_1fr] items-center gap-2">
      <span className="text-right text-xs text-muted-foreground">{label}</span>
      <div className="flex h-6 gap-0.5" role="img" aria-label={parts.map((part) => `${part.kind === "free" ? t.install.free : t.install.partition} ${sizeText(part.bytes)}`).join(", ")}>
        {parts.map((part) => (
          <span key={part.key} style={{ flexGrow: part.bytes / GB, flexBasis: 0 }} className={`grid min-w-1.5 place-items-center overflow-hidden text-[11px] whitespace-nowrap tabular-nums ${COLOURS[part.kind]}`}>
            {part.bytes > parts.reduce((sum, one) => sum + one.bytes, 0) * 0.12 ? sizeText(part.bytes) : ""}
          </span>
        ))}
      </div>
    </div>
  );
}

function Installer() {
  const [disks, setDisks] = useState<Disks | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [place, setPlace] = useState<Place | null>(null);
  const [gigabytes, setGigabytes] = useState(0);
  const [sure, setSure] = useState(false);
  const [status, setStatus] = useState<Status | null>(null);
  const [room, setRoom] = useState<Room | null>(null);
  const [toFree, setToFree] = useState(0);
  const [word, setWord] = useState("");
  // A change of the partitions under way: what there is to take back once it is made, if it is that kind.
  const [changing, setChanging] = useState<{ undo: Undo | null; around: number; said?: string } | null>(null);
  const [undo, setUndo] = useState<Undo | null>(null);
  // What there is to say once a change that leaves nothing to take back is made.
  const [said, setSaid] = useState<string | null>(null);

  const look = useCallback(() => {
    setError(null);
    return call<Disks>("install.disks").then(
      (found) => {
        setDisks(found);
        return found;
      },
      (failure) => {
        setError(errorText(failure));
        return null;
      },
    );
  }, []);
  useEffect(() => void look(), [look]);

  // While the partitions are changed, likewise; at its end the disks are looked at again, and the free
  // space that came of it is chosen for Helox.
  useEffect(() => {
    if (!changing) return;
    const timer = setInterval(async () => {
      const now = await call<Status>("install.status").catch(() => null);
      if (!now?.ended) return;
      clearInterval(timer);
      setChanging(null);
      const found = await look();
      if (!now.done) return setError(`${t.install.roomFailed} ${now.error ?? ""}`);
      setUndo(changing.undo);
      setSaid(changing.said ?? null);
      const disk = found?.disks.find((one) => one.free?.some((free) => free.enough && changing.around >= free.first && changing.around < free.first + free.sectors));
      const free = disk?.free?.find((one) => one.enough && changing.around >= one.first && changing.around < one.first + one.sectors);
      if (disk && free) choose({ disk, free });
    }, 500);
    return () => clearInterval(timer);
  }, [changing, look]);

  // While an installation runs, what the installer says is asked for every second.
  useEffect(() => {
    if (!status || status.ended) return;
    const timer = setInterval(() => void call<Status>("install.status").then(setStatus, () => undefined), 1000);
    return () => clearInterval(timer);
  }, [status]);

  const choose = (chosen: Place) => {
    setPlace(chosen);
    setRoom(null);
    setSure(false);
    // All of a free stretch, up to 64 GB, in whole gigabytes: the person may ask for less.
    if (chosen.free) setGigabytes(Math.min(Math.floor(chosen.free.bytes / GB), 64));
  };

  const makeRoom = (disk: DiskInfo, partition: Partition, deed: Room["deed"]) => {
    setPlace(null);
    setSure(false);
    setWord("");
    setError(null);
    setSaid(null);
    setRoom({ disk, partition, deed, look: null });
    if (deed === "delete") return;
    call<Look>("install.look", { disk: disk.path, partition: partition.number }).then(
      (found) => {
        setRoom({ disk, partition, deed, look: found });
        setToFree(toOffer(partition, found, disk.least));
      },
      (failure) => {
        setRoom(null);
        setError(errorText(failure));
      },
    );
  };

  const change = (method: "install.resize" | "install.delete" | "install.repair", params: object, after: { undo: Undo | null; around: number; said?: string }) => {
    // What was chosen was chosen on a disk that is about to be another.
    setPlace(null);
    setRoom(null);
    setUndo(null);
    setSaid(null);
    setError(null);
    call(method, params).then(
      () => setChanging(after),
      (failure) => setError(errorText(failure)),
    );
  };

  const putBack = (disk: DiskInfo, partition: Partition, said: string) => change("install.repair", { disk: disk.path, partition: partition.number }, { undo: null, around: -1, said });

  const free = () => {
    if (!room) return;
    const { disk, partition } = room;
    if (room.deed === "delete") return change("install.delete", { disk: disk.path, partition: partition.number }, { undo: null, around: partition.first + ALIGN });
    const sectors = sectorsLeft(partition, toFree);
    change("install.resize", { disk: disk.path, partition: partition.number, sectors }, { undo: { disk: disk.path, number: partition.number, sectors: partition.sectors, freed: (partition.sectors - sectors) * SECTOR }, around: partition.first + sectors + ALIGN });
  };

  const start = () => {
    if (!place) return;
    const least = Math.ceil((place.disk.least ?? 3 * GB) / GB);
    const params = place.free
      ? { disk: place.disk.path, first: place.free.first, sectors: Math.min(Math.floor((Math.max(gigabytes, least) * GB) / SECTOR / ALIGN) * ALIGN, place.free.sectors) }
      : { disk: place.disk.path, partition: place.partition!.number };
    call("install.start", params).then(
      () => setStatus({ started: true, step: null, percent: null, error: null, done: false, ended: false }),
      (failure) => setError(errorText(failure)),
    );
  };

  if (status) {
    const steps = ["partition", "system", "loader", "entry"];
    const at = status.done ? steps.length : Math.max(steps.indexOf(status.step ?? ""), 0);
    const failed = status.error ?? (status.ended && !status.done ? t.install.stopped : null);
    return (
      <div className="grid h-full content-start gap-4 overflow-auto bg-background p-5 text-sm text-foreground">
        <h1 className="font-mono text-xs font-semibold tracking-[0.2em] text-primary uppercase">{status.done ? t.install.doneTitle : t.install.working}</h1>
        {!status.done && !failed && <Gauge label={t.install.steps[at] ?? t.install.steps[0]!} part={status.step === "system" ? (status.percent ?? 0) / 100 : at / steps.length} detail={`${Math.min(at + 1, steps.length)} / ${steps.length}`} />}
        {failed && (
          <p role="alert" className="border border-destructive/50 bg-destructive/10 p-3 text-destructive">
            {t.install.failed} <span className="font-mono text-xs">{failed}</span>
          </p>
        )}
        {status.done && (
          <>
            {!status.entry && (
              <p className="border border-primary/40 p-3">
                {t.install.noEntry} {status.noEntry && <span className="font-mono text-xs">{status.noEntry}</span>}
              </p>
            )}
            <ol className="grid list-decimal gap-2 pl-5">
              {(!status.entry ? t.install.nextByStick(status.name ?? "Helox") : t.install.next(status.name ?? "Helox").slice(status.next ? 0 : 1)).map((step) => (
                <li key={step}>{step}</li>
              ))}
            </ol>
            <div>
              <Button onClick={() => void call("session.reboot").catch((failure) => setError(errorText(failure)))}>{t.install.restart}</Button>
            </div>
            {error && <p role="alert" className="text-destructive">{error}</p>}
          </>
        )}
        {!status.done && !failed && <p className="text-muted-foreground">{t.install.wait}</p>}
      </div>
    );
  }

  return (
    <div className="grid h-full grid-cols-[minmax(0,1fr)] content-start gap-4 overflow-auto bg-background p-5 text-sm text-foreground">
      <p>{t.install.intro}</p>
      {error && (
        <p role="alert" className="border border-destructive/50 bg-destructive/10 p-3 text-destructive">
          {error}
        </p>
      )}
      {disks && !disks.live && <p className="border border-primary/40 p-3">{t.install.notLive}</p>}
      {disks?.disks.length === 0 && <p className="text-muted-foreground">{t.install.noDisks}</p>}

      {disks?.live &&
        disks.disks.map((disk) => (
          <section key={disk.path} aria-label={diskName(disk.path)} className="grid gap-2 border border-primary/25 p-3">
            <h2 className="flex items-center gap-2 font-mono text-xs font-semibold tracking-[0.16em] text-primary uppercase">
              <HardDrive aria-hidden className="size-4" />
              <span className="min-w-0 flex-1 truncate">{diskName(disk.path)}</span>
              {disk.bytes !== undefined && <span className="text-muted-foreground">{sizeText(disk.bytes)}</span>}
            </h2>
            {/usb/i.test(disk.path) ? (
              // The stick the system came from shows among the disks: it is not a place to install to.
              <p className="text-muted-foreground">{t.install.usb}</p>
            ) : disk.unusable ? (
              <p className="text-muted-foreground">{t.install.unusable}</p>
            ) : (
              <ul className="grid gap-1">
                {[...(disk.partitions ?? []).map((partition) => ({ first: partition.first, partition })), ...(disk.free ?? []).map((free) => ({ first: free.first, free }))]
                  .sort((a, b) => a.first - b.first)
                  .map((row) => {
                    const free = "free" in row ? row.free : undefined;
                    const partition = "partition" in row ? row.partition : undefined;
                    const big = free ? free.enough : partition!.bytes >= (disk.least ?? 0);
                    const mine = place?.disk === disk && place.free === free && place.partition === partition;
                    return (
                      <li key={row.first} className={`flex items-center gap-1.5 px-2 py-1.5 ${mine ? "bg-primary/15" : ""}`}>
                        <span className="w-16 flex-none text-right tabular-nums">{sizeText(free ? free.bytes : partition!.bytes)}</span>
                        <span className="min-w-0 flex-1 truncate pl-1.5">
                          {free ? <strong className="font-medium text-primary">{t.install.free}</strong> : <>{partition!.name || t.install.unnamed} <span className={partition!.interrupted ? "text-destructive" : "text-muted-foreground"}>· {partition!.interrupted ? t.install.interrupted : partition!.efi ? t.install.efi : (t.install.holds[partition!.holds] ?? partition!.holds)}</span></>}
                        </span>
                        {free && (
                          <Button size="sm" variant={mine ? "default" : "outline"} disabled={!big} title={big ? undefined : t.install.tooSmall} onClick={() => choose({ disk, free })}>
                            {t.install.here}
                          </Button>
                        )}
                        {partition?.interrupted && (
                          <Button size="sm" disabled={!!changing} title={t.install.refused.interrupted} onClick={() => putBack(disk, partition, t.install.isBack)}>
                            {t.install.putBack}
                          </Button>
                        )}
                        {partition && !partition.interrupted && ["btrfs", "ext", "NTFS"].includes(partition.holds) && (
                          <Button size="sm" variant="ghost" disabled={partition.holds === "NTFS" || !!changing} title={partition.holds === "NTFS" ? t.install.shrinkInWindows : undefined} onClick={() => makeRoom(disk, partition, "shrink")}>
                            {t.install.shrink}
                          </Button>
                        )}
                        {partition && !partition.efi && !partition.interrupted && (
                          <Button size="sm" variant="ghost" disabled={!!changing} onClick={() => makeRoom(disk, partition, "delete")}>
                            {t.install.delete}
                          </Button>
                        )}
                        {partition && !partition.efi && !partition.interrupted && (
                          <Button size="sm" variant="ghost" disabled={!big || !!changing} title={big ? undefined : t.install.tooSmall} onClick={() => choose({ disk, partition })}>
                            {t.install.over}
                          </Button>
                        )}
                      </li>
                    );
                  })}
              </ul>
            )}
          </section>
        ))}

      {changing && <p role="status" className="border border-primary/40 p-3">{t.install.changing}</p>}
      {said && !changing && <p role="status" className="border border-primary/40 p-3">{said}</p>}
      {undo && !changing && (
        <p role="status" className="flex items-center gap-3 border border-primary/40 p-3">
          <span className="flex-1">{t.install.freed(sizeText(undo.freed))}</span>
          <Button size="sm" variant="outline" onClick={() => change("install.resize", { disk: undo.disk, partition: undo.number, sectors: undo.sectors }, { undo: null, around: -1 })}>
            {t.install.undo}
          </Button>
        </p>
      )}

      {room && (
        <section aria-label={room.deed === "shrink" ? t.install.shrink : t.install.delete} className="grid gap-3 border border-primary/50 p-3">
          {room.deed === "shrink" && !room.look && <p className="text-muted-foreground">{t.install.looking}</p>}
          {room.look?.refused && <p>{t.install.refused[room.look.refused] ?? t.install.refused.damaged}</p>}
          {room.look?.refused === "errors" && (
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={sure} onChange={(event) => setSure(event.target.checked)} />
              {t.install.haveCopy}
            </label>
          )}
          {room.look && !room.look.refused && mostToFree(room.partition, room.look) < Math.ceil((room.disk.least ?? 3 * GB) / GB) && <p>{(room.look.moves ? t.install.tooFullMoving : t.install.tooFull)(sizeText(Math.max(0, room.partition.bytes - (room.look.least ?? 0))))}</p>}
          {(room.deed === "delete" || (room.look && mostToFree(room.partition, room.look) >= Math.ceil((room.disk.least ?? 3 * GB) / GB))) && (
            <>
              {room.deed === "shrink" ? (
                <label className="flex items-center gap-2">
                  <span>{t.install.toFree}</span>
                  <input type="number" min={Math.ceil((room.disk.least ?? 3 * GB) / GB)} max={mostToFree(room.partition, room.look!)} value={toFree} onChange={(event) => setToFree(Number(event.target.value))} className="h-8 w-24 rounded-md border bg-background px-2 text-right tabular-nums outline-none focus-visible:border-ring" />
                  <span className="text-muted-foreground">GB ({t.install.upTo(`${mostToFree(room.partition, room.look!)} GB`)})</span>
                </label>
              ) : (
                <p className="flex items-start gap-2 text-destructive">
                  <TriangleAlert aria-hidden className="mt-0.5 size-4 flex-none" />
                  {t.install.deletes(room.partition.name || t.install.unnamed, sizeText(room.partition.bytes), t.install.holds[room.partition.holds] ?? room.partition.holds)}
                </p>
              )}
              <Bar label={t.install.now} parts={pieces(room.disk, room.partition)} />
              <Bar label={t.install.then} parts={pieces(room.disk, room.partition, room.deed === "delete" ? 0 : sectorsLeft(room.partition, within(toFree, mostToFree(room.partition, room.look!))))} />
              {room.deed === "shrink" &&
                (room.look!.moves ? (
                  <p className="flex items-start gap-2 border border-primary/40 p-3">
                    <TriangleAlert aria-hidden className="mt-0.5 size-4 flex-none text-primary" />
                    {t.install.shrinksMoving}
                  </p>
                ) : (
                  <p className="text-muted-foreground">{t.install.shrinks}</p>
                ))}
              {room.deed === "shrink" ? (
                <label className="flex items-center gap-2">
                  <input type="checkbox" checked={sure} onChange={(event) => setSure(event.target.checked)} />
                  {t.install.haveCopy}
                </label>
              ) : (
                <label className="flex items-center gap-2">
                  <span>{t.install.typeWord(t.install.deleteWord)}</span>
                  <input value={word} onChange={(event) => setWord(event.target.value)} className="h-8 w-32 rounded-md border bg-background px-2 outline-none focus-visible:border-ring" />
                </label>
              )}
            </>
          )}
          <div className="flex gap-2">
            {(room.deed === "delete" || (room.look && !room.look.refused)) && (
              <Button variant={room.deed === "delete" ? "destructive" : "default"} disabled={room.deed === "delete" ? word.trim().toLowerCase() !== t.install.deleteWord : !(sure && Number.isInteger(toFree) && toFree >= Math.ceil((room.disk.least ?? 3 * GB) / GB) && toFree <= mostToFree(room.partition, room.look!))} onClick={free}>
                {room.deed === "delete" ? t.install.delete : t.install.freeIt}
              </Button>
            )}
            {(room.look?.refused === "errors" || room.look?.refused === "interrupted") && (
              <Button disabled={room.look.refused === "errors" && !sure} onClick={() => putBack(room.disk, room.partition, room.look!.refused === "errors" ? t.install.repaired : t.install.isBack)}>
                {room.look.refused === "errors" ? t.install.repair : t.install.putBack}
              </Button>
            )}
            <Button variant="ghost" onClick={() => setRoom(null)}>
              {t.install.cancel}
            </Button>
          </div>
        </section>
      )}

      {place && !changing && (
        <section aria-label={t.install.confirm} className="grid gap-3 border border-primary/50 p-3">
          {place.free ? (
            <>
              <label className="flex items-center gap-2">
                <span>{t.install.size}</span>
                <input
                  type="number"
                  min={Math.ceil((place.disk.least ?? 3 * GB) / GB)}
                  max={Math.floor(place.free.bytes / GB)}
                  value={gigabytes}
                  onChange={(event) => setGigabytes(Number(event.target.value))}
                  className="h-8 w-24 rounded-md border bg-background px-2 text-right tabular-nums outline-none focus-visible:border-ring"
                />
                <span className="text-muted-foreground">GB ({t.install.upTo(sizeText(place.free.bytes))})</span>
              </label>
              <p className="text-muted-foreground">{t.install.safe}</p>
            </>
          ) : (
            <>
              <p className="flex items-start gap-2 text-destructive">
                <TriangleAlert aria-hidden className="mt-0.5 size-4 flex-none" />
                {t.install.erases(place.partition!.name || t.install.unnamed, sizeText(place.partition!.bytes))}
              </p>
              <label className="flex items-center gap-2">
                <input type="checkbox" checked={sure} onChange={(event) => setSure(event.target.checked)} />
                {t.install.understood}
              </label>
            </>
          )}
          <div className="flex gap-2">
            <Button disabled={place.free ? !(gigabytes >= Math.ceil((place.disk.least ?? 3 * GB) / GB) && gigabytes * GB <= place.free.bytes) : !sure} onClick={start}>
              {t.install.start}
            </Button>
            <Button variant="ghost" onClick={() => setPlace(null)}>
              {t.install.cancel}
            </Button>
          </div>
        </section>
      )}
    </div>
  );
}

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
createRoot(document.getElementById("root")!).render(<Installer />);
