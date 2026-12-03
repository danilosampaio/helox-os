import { FilePlus, FolderOpen, Save, SaveAll } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { createRoot } from "react-dom/client";

import { Button } from "../../components/ui/button";
import { errorText, language, t } from "../../messages";
import { call } from "../client";

type FileRead = { text: string; truncated: boolean; binary: boolean };
/** What the strip under the toolbar is asking, when it is asking something. */
type Asking = { kind: "open" | "saveAs"; path: string } | { kind: "discard"; then: () => void } | { kind: "replace"; path: string };

const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);

function Editor() {
  const [path, setPath] = useState<string | null>(null);
  const [text, setText] = useState("");
  /** The text as it is in the file: what is on screen differs from it while there is something to save. */
  const [saved, setSaved] = useState("");
  const [asking, setAsking] = useState<Asking | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [caret, setCaret] = useState({ line: 1, column: 1 });
  const home = useRef("/");
  const area = useRef<HTMLTextAreaElement>(null);
  const modified = text !== saved;

  const load = useCallback(async (from: string) => {
    try {
      const file = await call<FileRead>("fs.read", { path: from });
      if (file.binary || file.truncated) return setError(file.binary ? t.editor.notText : t.editor.tooBig);
      setPath(from);
      setText(file.text);
      setSaved(file.text);
      setError(null);
      area.current?.focus();
    } catch (failure) {
      setError(errorText(failure));
    }
  }, []);

  const write = async (to: string) => {
    try {
      await call("fs.write", { path: to, text });
      setPath(to);
      setSaved(text);
      setError(null);
    } catch (failure) {
      setError(errorText(failure));
    }
    area.current?.focus();
  };

  // Opened for a file when the address names one; and the home folder is where a new file is offered a place.
  useEffect(() => {
    const given = new URLSearchParams(location.search).get("path");
    if (given) void load(given);
    call<{ home: string | null }>("sys.info").then((info) => (home.current = info.home ?? "/"), () => undefined);
  }, [load]);

  // The window is called by its file, with a mark while there is something to save.
  useEffect(() => {
    void call("window.title", { title: `${modified ? "• " : ""}${path ? nameOf(path) : t.editor.untitled}` }).catch(() => undefined);
  }, [path, modified]);

  const unlessModified = (then: () => void) => (modified ? setAsking({ kind: "discard", then }) : then());
  const startNew = () =>
    unlessModified(() => {
      setPath(null);
      setText("");
      setSaved("");
      setAsking(null);
      setError(null);
      setCaret({ line: 1, column: 1 });
      area.current?.focus();
    });
  const askOpen = () => unlessModified(() => setAsking({ kind: "open", path: path ?? `${home.current}/` }));
  const askSaveAs = () => setAsking({ kind: "saveAs", path: path ?? `${home.current}/${t.editor.untitled}.txt` });
  const save = () => (path ? void write(path) : askSaveAs());

  const answer = async (event: FormEvent) => {
    event.preventDefault();
    if (asking?.kind !== "open" && asking?.kind !== "saveAs") return;
    const chosen = asking.path.trim();
    if (!chosen) return;
    if (asking.kind === "open") {
      setAsking(null);
      return load(chosen);
    }
    // Never over another file without asking: whether one is there is told by trying to read it.
    const taken = chosen !== path && (await call("fs.read", { path: chosen }).then(() => true, () => false));
    if (taken) return setAsking({ kind: "replace", path: chosen });
    setAsking(null);
    await write(chosen);
  };

  // Keys act on the latest state without the listener being set again at every letter.
  const keys = useRef({ save, askOpen, startNew });
  keys.current = { save, askOpen, startNew };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!event.ctrlKey || event.altKey) return;
      const action = { s: keys.current.save, o: keys.current.askOpen, n: keys.current.startNew }[event.key.toLowerCase()];
      if (!action) return;
      event.preventDefault();
      action();
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, []);

  const follow = () => {
    const field = area.current;
    if (!field) return;
    const before = field.value.slice(0, field.selectionStart);
    setCaret({ line: before.split("\n").length, column: before.length - before.lastIndexOf("\n") });
  };

  return (
    <div className="flex h-full flex-col bg-background text-sm text-foreground">
      <header className="flex flex-none items-center gap-1 border-b p-1.5">
        <Button variant="ghost" size="sm" onClick={startNew}>
          <FilePlus /> {t.editor.newFile}
        </Button>
        <Button variant="ghost" size="sm" onClick={askOpen}>
          <FolderOpen /> {t.editor.open}
        </Button>
        <Button variant="ghost" size="sm" disabled={path !== null && !modified} onClick={save}>
          <Save /> {t.editor.save}
        </Button>
        <Button variant="ghost" size="sm" onClick={askSaveAs}>
          <SaveAll /> {t.editor.saveAs}
        </Button>
      </header>

      {(asking?.kind === "open" || asking?.kind === "saveAs") && (
        <form className="flex flex-none items-center gap-1.5 border-b p-1.5" onSubmit={(event) => void answer(event)}>
          <input
            autoFocus
            spellCheck={false}
            className="h-7 min-w-0 flex-1 rounded-md border bg-background px-2 font-mono text-xs outline-none focus-visible:border-ring"
            aria-label={t.editor.path}
            placeholder={t.editor.path}
            value={asking.path}
            onChange={(event) => setAsking({ ...asking, path: event.target.value })}
            onKeyDown={(event) => event.key === "Escape" && setAsking(null)}
          />
          <Button size="sm" type="submit">
            {asking.kind === "open" ? t.editor.open : t.editor.save}
          </Button>
          <Button size="sm" variant="ghost" type="button" onClick={() => setAsking(null)}>
            {t.editor.cancel}
          </Button>
        </form>
      )}
      {(asking?.kind === "discard" || asking?.kind === "replace") && (
        <div role="alertdialog" aria-label={asking.kind === "discard" ? t.editor.discard : t.editor.replaceYes} className="flex flex-none items-center gap-1.5 border-b p-1.5">
          <span className="min-w-0 flex-1 truncate">{asking.kind === "discard" ? t.editor.discard : t.editor.replace(nameOf(asking.path))}</span>
          <Button
            size="sm"
            variant="destructive"
            onClick={() => {
              const settled = asking;
              setAsking(null);
              if (settled.kind === "discard") settled.then();
              else void write(settled.path);
            }}
          >
            {asking.kind === "discard" ? t.editor.discardYes : t.editor.replaceYes}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setAsking(null)}>
            {t.editor.cancel}
          </Button>
        </div>
      )}
      {error && (
        <p role="alert" className="flex-none border-b bg-destructive/10 px-2.5 py-1.5 text-destructive">
          {error}
        </p>
      )}

      <textarea
        ref={area}
        autoFocus
        spellCheck={false}
        aria-label={t.editor.text}
        className="min-h-0 flex-1 resize-none bg-transparent p-2.5 font-mono text-[13px] leading-relaxed whitespace-pre outline-none"
        value={text}
        onChange={(event) => setText(event.target.value)}
        onSelect={follow}
        onKeyDown={(event) => {
          // Tab writes a tab here, as in any editor; the toolbar is reached with Shift+Tab.
          if (event.key !== "Tab" || event.shiftKey || event.ctrlKey || event.altKey) return;
          event.preventDefault();
          const field = event.currentTarget;
          field.setRangeText("\t", field.selectionStart, field.selectionEnd, "end");
          setText(field.value);
        }}
      />

      <footer className="flex flex-none items-center gap-3 border-t px-2.5 py-1 font-mono text-xs text-muted-foreground">
        <output className="min-w-0 flex-1 truncate" aria-label={t.editor.path}>
          {path ?? t.editor.untitled}
        </output>
        <span className="tabular-nums">{t.editor.position(caret.line, caret.column)}</span>
        <span role="status" className={modified ? "text-primary" : undefined}>
          {modified ? t.editor.modified : t.editor.saved}
        </span>
      </footer>
    </div>
  );
}

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
createRoot(document.getElementById("root")!).render(<Editor />);
