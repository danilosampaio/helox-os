import { ArrowUp, ClipboardPaste, Copy, File, FilePen, FileText, Folder, FolderPlus, Pencil, RefreshCw, Scissors, Trash2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";

import { Button } from "../../components/ui/button";
import { errorText, language, locale, t, timeZone } from "../../messages";
import { call } from "../client";

type Entry = { name: string; kind: "dir" | "file" | "other"; size: number; modified: number | null };
type Listing = { path: string; parent: string | null; entries: Entry[] };
type Preview = { name: string; text: string; truncated: boolean };
/** What was copied or cut, waiting to be pasted: kept where every Files window finds it. */
type Held = { mode: "copy" | "cut"; path: string };
/** The line under the toolbar that asks for a name: of a new folder, or a new one for what is selected. */
type Naming = { kind: "folder" | "rename"; value: string };

const PICTURES = new Set(["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico"]);
const HELD = "webdesk-files-held";
let heldHere: Held | null = null;
function held(): Held | null {
  try {
    return JSON.parse(localStorage.getItem(HELD) ?? "null") as Held | null;
  } catch {
    return heldHere;
  }
}
function hold(what: Held | null) {
  heldHere = what;
  try {
    if (what) localStorage.setItem(HELD, JSON.stringify(what));
    else localStorage.removeItem(HELD);
  } catch {
    // No storage for pages opened from files on this engine: the window keeps it for itself.
  }
}

const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);
const folderOf = (path: string) => path.slice(0, path.lastIndexOf("/")) || "/";

/** A name not yet in the folder: the same, or with a number before its extension. */
function freeName(name: string, taken: ReadonlySet<string>): string {
  if (!taken.has(name)) return name;
  const dot = name.lastIndexOf(".");
  const [stem, extension] = dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
  for (let n = 2; ; n++) {
    const candidate = t.files.copyOf(stem, n) + extension;
    if (!taken.has(candidate)) return candidate;
  }
}

const join = (folder: string, name: string) => (folder.endsWith("/") ? folder + name : `${folder}/${name}`);

function sizeText(bytes: number): string {
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toLocaleString(locale, { maximumFractionDigits: unit ? 1 : 0 })} ${units[unit]}`;
}

function Files() {
  const [listing, setListing] = useState<Listing | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [naming, setNaming] = useState<Naming | null>(null);
  const [removing, setRemoving] = useState(false);
  const [canPaste, setCanPaste] = useState(() => held() !== null);

  /** The entry chosen last: a click on a row both focuses and clicks it, and it is to be read once. */
  const last = useRef<string | null>(null);

  const open = useCallback(async (path: string) => {
    try {
      setListing(await call<Listing>("fs.list", { path }));
      last.current = null;
      setSelected(null);
      setPreview(null);
      setRemoving(false);
      setError(null);
    } catch (failure) {
      setError(errorText(failure));
    }
  }, []);

  // Starts at the home folder of whoever the session belongs to.
  useEffect(() => {
    call<{ home: string | null }>("sys.info").then(
      (info) => open(info.home ?? "/"),
      (failure) => setError(errorText(failure)),
    );
  }, [open]);

  const act = async (action: () => Promise<unknown>) => {
    try {
      await action();
      if (listing) await open(listing.path);
    } catch (failure) {
      setError(errorText(failure));
    }
  };

  const choose = async (entry: Entry) => {
    if (!listing || last.current === entry.name) return;
    last.current = entry.name;
    setSelected(entry.name);
    setRemoving(false);
    setPreview(null);
    if (entry.kind !== "file") return;
    try {
      const file = await call<{ text: string; truncated: boolean }>("fs.read", { path: join(listing.path, entry.name) });
      setPreview({ name: entry.name, ...file });
    } catch (failure) {
      setError(errorText(failure));
    }
  };

  const chosen = listing?.entries.find((entry) => entry.name === selected);
  // A picture goes to the app that shows pictures, anything else to the editor, which refuses what is not text.
  const edit = (path: string) => {
    const ending = path.slice(path.lastIndexOf(".") + 1).toLowerCase();
    void call("app.open", { app: PICTURES.has(ending) ? "viewer" : "editor", path }).catch((failure) => setError(errorText(failure)));
  };
  const take = (mode: Held["mode"]) => {
    if (!listing || !selected) return;
    hold({ mode, path: join(listing.path, selected) });
    setCanPaste(true);
  };
  const paste = () => {
    const what = held();
    if (!listing || !what) return;
    // Cut and pasted where it already is: nothing to do.
    if (what.mode === "cut" && folderOf(what.path) === listing.path) return;
    const to = join(listing.path, freeName(nameOf(what.path), new Set(listing.entries.map((entry) => entry.name))));
    void act(async () => {
      await call(what.mode === "copy" ? "fs.copy" : "fs.rename", { from: what.path, to });
      if (what.mode === "cut") {
        hold(null);
        setCanPaste(false);
      }
    });
  };
  const onKey = (event: KeyboardEvent) => {
    // Not while a name is being typed.
    if ((event.target as HTMLElement).tagName === "INPUT") return;
    const key = event.key.toLowerCase();
    if (event.key === "Delete" && selected) setRemoving(true);
    else if (event.key === "F2" && selected) setNaming({ kind: "rename", value: selected });
    else if (event.ctrlKey && key === "c") take("copy");
    else if (event.ctrlKey && key === "x") take("cut");
    else if (event.ctrlKey && key === "v") paste();
    else return;
    event.preventDefault();
  };
  // Heard on the whole page: after a folder is opened nothing in it has the keyboard yet.
  const keys = useRef(onKey);
  keys.current = onKey;
  useEffect(() => {
    const listen = (event: KeyboardEvent) => keys.current(event);
    addEventListener("keydown", listen);
    return () => removeEventListener("keydown", listen);
  }, []);

  return (
    <div className="flex h-full flex-col bg-background text-sm text-foreground" onFocus={() => setCanPaste(held() !== null)}>
      <header className="flex flex-none items-center gap-1 border-b p-1.5">
        <Button variant="ghost" size="icon-sm" aria-label={t.files.up} title={t.files.up} disabled={!listing?.parent} onClick={() => listing?.parent && open(listing.parent)}>
          <ArrowUp />
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label={t.files.reload} title={t.files.reload} disabled={!listing} onClick={() => listing && open(listing.path)}>
          <RefreshCw />
        </Button>
        <output className="min-w-0 flex-1 truncate px-1 font-mono text-xs" aria-label="path">
          {listing?.path}
        </output>
        <Button variant="ghost" size="icon-sm" aria-label={t.files.newFolder} title={t.files.newFolder} disabled={!listing} onClick={() => setNaming({ kind: "folder", value: "" })}>
          <FolderPlus />
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label={t.files.open} title={t.files.open} disabled={chosen?.kind !== "file"} onClick={() => listing && selected && edit(join(listing.path, selected))}>
          <FilePen />
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label={t.files.rename} title={`${t.files.rename} (F2)`} disabled={!selected} onClick={() => selected && setNaming({ kind: "rename", value: selected })}>
          <Pencil />
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label={t.files.copy} title={`${t.files.copy} (Ctrl+C)`} disabled={!selected} onClick={() => take("copy")}>
          <Copy />
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label={t.files.cut} title={`${t.files.cut} (Ctrl+X)`} disabled={!selected} onClick={() => take("cut")}>
          <Scissors />
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label={t.files.paste} title={`${t.files.paste} (Ctrl+V)`} disabled={!listing || !canPaste} onClick={paste}>
          <ClipboardPaste />
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label={t.files.remove} title={`${t.files.remove} (Del)`} disabled={!selected} onClick={() => setRemoving(true)}>
          <Trash2 />
        </Button>
      </header>

      {naming !== null && listing && (
        <form
          className="flex flex-none items-center gap-1.5 border-b p-1.5"
          onSubmit={(event) => {
            event.preventDefault();
            const name = naming.value.trim();
            setNaming(null);
            // A name is one step of a path, never a way to somewhere else.
            if (!name || name.includes("/")) return;
            if (naming.kind === "folder") void act(() => call("fs.mkdir", { path: join(listing.path, name) }));
            else if (selected && name !== selected) void act(() => call("fs.rename", { from: join(listing.path, selected), to: join(listing.path, name) }));
          }}
        >
          <input
            autoFocus
            className="h-7 min-w-0 flex-1 rounded-md border bg-background px-2 outline-none focus-visible:border-ring"
            aria-label={naming.kind === "folder" ? t.files.folderName : t.files.newName}
            placeholder={naming.kind === "folder" ? t.files.folderName : t.files.newName}
            value={naming.value}
            onChange={(event) => setNaming({ ...naming, value: event.target.value })}
            onKeyDown={(event) => event.key === "Escape" && setNaming(null)}
          />
          <Button size="sm" type="submit">
            {naming.kind === "folder" ? t.files.create : t.files.rename}
          </Button>
          <Button size="sm" variant="ghost" type="button" onClick={() => setNaming(null)}>
            {t.files.cancel}
          </Button>
        </form>
      )}
      {removing && selected && listing && (
        <div role="alertdialog" aria-label={t.files.remove} className="flex flex-none items-center gap-1.5 border-b p-1.5">
          <span className="min-w-0 flex-1 truncate">{chosen?.kind === "dir" ? t.files.confirmRemoveFolder(selected) : t.files.confirmRemove(selected)}</span>
          <Button size="sm" variant="destructive" onClick={() => void act(() => call("fs.remove", { path: join(listing.path, selected), all: chosen?.kind === "dir" }))}>
            {t.files.remove}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setRemoving(false)}>
            {t.files.cancel}
          </Button>
        </div>
      )}
      {error && (
        <p role="alert" className="flex-none border-b bg-destructive/10 px-2.5 py-1.5 text-destructive">
          {error}
        </p>
      )}

      <div className="flex min-h-0 flex-1">
        <div className="min-w-0 flex-1 overflow-auto">
          <table className="w-full border-collapse">
            <thead className="sticky top-0 bg-muted text-left text-xs text-muted-foreground">
              <tr>
                <th className="px-2.5 py-1 font-medium">{t.files.name}</th>
                <th className="w-20 px-2 py-1 text-right font-medium">{t.files.size}</th>
                <th className="w-28 px-2 py-1 font-medium">{t.files.modified}</th>
              </tr>
            </thead>
            <tbody>
              {listing?.entries.map((entry) => {
                const Icon = entry.kind === "dir" ? Folder : entry.kind === "file" ? FileText : File;
                return (
                  <tr
                    key={entry.name}
                    tabIndex={0}
                    aria-selected={selected === entry.name}
                    className="cursor-default outline-none hover:bg-muted/60 focus-visible:bg-muted aria-selected:bg-primary/15"
                    onClick={() => void choose(entry)}
                    onDoubleClick={() => (entry.kind === "dir" ? void open(join(listing.path, entry.name)) : entry.kind === "file" && edit(join(listing.path, entry.name)))}
                    onFocus={() => void choose(entry)}
                    onKeyDown={(event) => {
                      if (event.key !== "Enter") return;
                      if (entry.kind === "dir") void open(join(listing.path, entry.name));
                      else if (entry.kind === "file") edit(join(listing.path, entry.name));
                    }}
                  >
                    <td className="max-w-0 truncate px-2.5 py-1">
                      <Icon className="mr-1.5 inline size-4 align-[-3px] text-muted-foreground" aria-hidden />
                      {entry.name}
                    </td>
                    <td className="px-2 py-1 text-right text-muted-foreground tabular-nums">{entry.kind === "file" ? sizeText(entry.size) : ""}</td>
                    <td className="px-2 py-1 text-muted-foreground tabular-nums">{entry.modified ? new Date(entry.modified * 1000).toLocaleDateString(locale, { timeZone }) : ""}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {listing?.entries.length === 0 && <p className="p-3 text-muted-foreground">{t.files.empty}</p>}
        </div>
        {preview && (
          <aside className="flex w-2/5 min-w-0 flex-col border-l" aria-label={preview.name}>
            <h2 className="flex-none truncate border-b px-2.5 py-1 text-xs font-medium">{preview.name}</h2>
            <pre className="min-h-0 flex-1 overflow-auto p-2.5 font-mono text-xs whitespace-pre-wrap">{preview.text}</pre>
            {preview.truncated && <p className="flex-none border-t px-2.5 py-1 text-xs text-muted-foreground">{t.files.truncated}</p>}
          </aside>
        )}
      </div>
    </div>
  );
}

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
createRoot(document.getElementById("root")!).render(<Files />);
