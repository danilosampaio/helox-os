import { HardDrive, TriangleAlert } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

import { Button } from "../../components/ui/button";
import { errorText, language, t } from "../../messages";
import { Gauge, sizeText } from "../../meters";
import { call } from "../client";

type Partition = { number: number; name: string; first: number; sectors: number; bytes: number; efi: boolean; holds: string };
type Free = { first: number; sectors: number; bytes: number; enough: boolean };
type DiskInfo = { path: string; bytes?: number; partitions?: Partition[]; free?: Free[]; least?: number; unusable?: string };
type Disks = { live: boolean; disks: DiskInfo[] };
/** Where Helox is to go: a stretch of free space, of which so many sectors are taken, or a partition that is there. */
type Place = { disk: DiskInfo; free?: Free; partition?: Partition };
type Status = { started: boolean; step: string | null; percent: number | null; error: string | null; entry?: string | null; noEntry?: string | null; next?: boolean; done: boolean; ended: boolean };

const SECTOR = 512;
const GB = 1024 * 1024 * 1024;
/** A megabyte in sectors: partitions begin and end on one. */
const ALIGN = 2048;

/** The name of a disk as a person would say it: what follows "disk." in Redox's name for it. */
const diskName = (path: string) => path.replace(/^\/scheme\/disk\.?/, "").replace(/\/(\d+)$/, " · $1");

function Installer() {
  const [disks, setDisks] = useState<Disks | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [place, setPlace] = useState<Place | null>(null);
  const [gigabytes, setGigabytes] = useState(0);
  const [sure, setSure] = useState(false);
  const [status, setStatus] = useState<Status | null>(null);

  const look = useCallback(() => {
    setError(null);
    call<Disks>("install.disks").then(setDisks, (failure) => setError(errorText(failure)));
  }, []);
  useEffect(look, [look]);

  // While an installation runs, what the installer says is asked for every second.
  useEffect(() => {
    if (!status || status.ended) return;
    const timer = setInterval(() => void call<Status>("install.status").then(setStatus, () => undefined), 1000);
    return () => clearInterval(timer);
  }, [status]);

  const choose = (chosen: Place) => {
    setPlace(chosen);
    setSure(false);
    // All of a free stretch, up to 64 GB, in whole gigabytes: the person may ask for less.
    if (chosen.free) setGigabytes(Math.min(Math.floor(chosen.free.bytes / GB), 64));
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
              {(!status.entry ? t.install.nextByStick : status.next ? t.install.next : t.install.next.slice(1)).map((step) => (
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
    <div className="grid h-full content-start gap-4 overflow-auto bg-background p-5 text-sm text-foreground">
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
                      <li key={row.first} className={`flex items-center gap-3 px-2 py-1.5 ${mine ? "bg-primary/15" : ""}`}>
                        <span className="w-20 flex-none text-right tabular-nums">{sizeText(free ? free.bytes : partition!.bytes)}</span>
                        <span className="min-w-0 flex-1 truncate">
                          {free ? <strong className="font-medium text-primary">{t.install.free}</strong> : <>{partition!.name || t.install.unnamed} <span className="text-muted-foreground">· {partition!.efi ? t.install.efi : (t.install.holds[partition!.holds] ?? partition!.holds)}</span></>}
                        </span>
                        {free && (
                          <Button size="sm" variant={mine ? "default" : "outline"} disabled={!big} title={big ? undefined : t.install.tooSmall} onClick={() => choose({ disk, free })}>
                            {t.install.here}
                          </Button>
                        )}
                        {partition && !partition.efi && (
                          <Button size="sm" variant="ghost" disabled={!big} title={big ? undefined : t.install.tooSmall} onClick={() => choose({ disk, partition })}>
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

      {place && (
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
