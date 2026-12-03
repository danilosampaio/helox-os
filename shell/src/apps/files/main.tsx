import { ArrowUp, File, FileText, Folder, FolderPlus, RefreshCw, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

import { Button } from "../../components/ui/button";
import { errorText, language, locale, t } from "../../messages";
import { call } from "../client";

type Entry = { name: string; kind: "dir" | "file" | "other"; size: number; modified: number | null };
type Listing = { path: string; parent: string | null; entries: Entry[] };
type Preview = { name: string; text: string; truncated: boolean };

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
  const [naming, setNaming] = useState<string | null>(null);
  const [removing, setRemoving] = useState(false);

  const open = useCallback(async (path: string) => {
    try {
      setListing(await call<Listing>("fs.list", { path }));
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
    if (!listing) return;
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

  return (
    <div className="flex h-full flex-col bg-background text-sm text-foreground">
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
        <Button variant="ghost" size="sm" disabled={!listing} onClick={() => setNaming("")}>
          <FolderPlus /> {t.files.newFolder}
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label={t.files.remove} title={t.files.remove} disabled={!selected} onClick={() => setRemoving(true)}>
          <Trash2 />
        </Button>
      </header>

      {naming !== null && listing && (
        <form
          className="flex flex-none items-center gap-1.5 border-b p-1.5"
          onSubmit={(event) => {
            event.preventDefault();
            const name = naming.trim();
            setNaming(null);
            if (name) void act(() => call("fs.mkdir", { path: join(listing.path, name) }));
          }}
        >
          <input
            className="h-7 min-w-0 flex-1 rounded-md border bg-background px-2 outline-none focus-visible:border-ring"
            aria-label={t.files.folderName}
            placeholder={t.files.folderName}
            value={naming}
            onChange={(event) => setNaming(event.target.value)}
          />
          <Button size="sm" type="submit">
            {t.files.create}
          </Button>
          <Button size="sm" variant="ghost" type="button" onClick={() => setNaming(null)}>
            {t.files.cancel}
          </Button>
        </form>
      )}
      {removing && selected && listing && (
        <div role="alertdialog" aria-label={t.files.remove} className="flex flex-none items-center gap-1.5 border-b p-1.5">
          <span className="min-w-0 flex-1 truncate">{t.files.confirmRemove(selected)}</span>
          <Button size="sm" variant="destructive" onClick={() => void act(() => call("fs.remove", { path: join(listing.path, selected) }))}>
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
                    onDoubleClick={() => entry.kind === "dir" && void open(join(listing.path, entry.name))}
                    onKeyDown={(event) => {
                      if (event.key !== "Enter") return;
                      if (entry.kind === "dir") void open(join(listing.path, entry.name));
                      else void choose(entry);
                    }}
                  >
                    <td className="max-w-0 truncate px-2.5 py-1">
                      <Icon className="mr-1.5 inline size-4 align-[-3px] text-muted-foreground" aria-hidden />
                      {entry.name}
                    </td>
                    <td className="px-2 py-1 text-right text-muted-foreground tabular-nums">{entry.kind === "file" ? sizeText(entry.size) : ""}</td>
                    <td className="px-2 py-1 text-muted-foreground tabular-nums">{entry.modified ? new Date(entry.modified * 1000).toLocaleDateString(locale) : ""}</td>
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
