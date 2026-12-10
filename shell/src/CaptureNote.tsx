import { useEffect, useRef, useState } from "react";

import { t } from "./messages";
import { notify } from "./notices";
import { program } from "./program";
import { useVeil } from "./veil";

/**
 * After a screenshot or a recording was kept for the person, helox-logs names it and the window program
 * passes that on: its number, what it is, whether the system keeps a log (on the stick it was started
 * from), and the file it is in ("E012 screenshot 1 /home/user/Pictures/..."). A notice says where the file
 * is, and a small panel takes a few words about what went wrong: they are kept in a text file beside the
 * picture or the recording and, where a log is kept, in the log under the event's number. Without any,
 * nothing is added. One taken by mistake can be discarded: its file is removed. Drawn over whatever
 * window is in use (`data-over-windows`, see App.tsx), which keeps the keyboard until the panel is clicked;
 * left alone, it goes away by itself.
 */
export function CaptureNote() {
  const [event, setEvent] = useState<{ id: string; recording: boolean; path: string } | null>(null);
  const [words, setWords] = useState("");
  const touched = useRef(false);

  useEffect(() => {
    (window as unknown as { __heloxCaptured: (named: string) => void }).__heloxCaptured = (named) => {
      const [id = "", what, , ...rest] = named.trim().split(" ");
      const path = rest.join(" ");
      if (!/^[EA]\d{3}$/.test(id)) return;
      if (path) notify(what === "recording" ? t.capture.recorded(path) : t.shot.saved(path));
      touched.current = false;
      setWords("");
      setEvent({ id, recording: what === "recording", path });
    };
  }, []);

  // What ends it: kept with the words there are, if any.
  const end = useRef(() => {});
  end.current = () => {
    if (event && words.trim()) program.note(event.id, event.path, words.trim());
    setEvent(null);
  };
  // The person turned to another window: what was written so far is kept.
  useVeil(event !== null, () => end.current());
  useEffect(() => {
    if (!event) return;
    const timer = setTimeout(() => {
      if (!touched.current) setEvent(null);
    }, 45000);
    return () => clearTimeout(timer);
  }, [event]);

  if (!event) return null;
  return (
    <form
      data-over-windows
      className="hud-corners absolute top-3 left-1/2 z-40 grid w-[26rem] -translate-x-1/2 gap-2 border border-primary/50 bg-card p-3 text-sm text-foreground shadow-[0_0_14px_-8px_var(--primary)]"
      onSubmit={(submitted) => {
        submitted.preventDefault();
        end.current();
      }}
    >
      <p className="font-mono text-xs tracking-[0.14em] text-primary uppercase">{t.capture.kept(event.id, event.recording)}</p>
      <textarea
        rows={3}
        value={words}
        placeholder={t.capture.describe}
        aria-label={t.capture.describe}
        className="resize-none border border-primary/30 bg-background/60 px-2 py-1.5 outline-none select-text placeholder:text-muted-foreground focus:border-primary"
        onFocus={() => (touched.current = true)}
        onChange={(changed) => setWords(changed.target.value)}
        onKeyDown={(pressed) => {
          if (pressed.key === "Enter" && !pressed.shiftKey) {
            pressed.preventDefault();
            end.current();
          } else if (pressed.key === "Escape") setEvent(null);
        }}
      />
      <div className="flex justify-end gap-2 font-mono text-xs tracking-[0.14em] uppercase">
        <button
          type="button"
          className="mr-auto border border-destructive/40 px-3 py-1.5 text-destructive/80 outline-none hover:border-destructive hover:text-destructive focus-visible:border-destructive"
          onClick={() => {
            program.drop(event.id, event.path);
            notify(t.capture.dropped(event.id));
            setEvent(null);
          }}
        >
          {t.capture.drop}
        </button>
        <button type="button" className="border border-primary/30 px-3 py-1.5 text-muted-foreground outline-none hover:border-primary hover:text-foreground focus-visible:border-primary" onClick={() => setEvent(null)}>
          {t.capture.skip}
        </button>
        <button type="submit" className="border border-primary bg-primary/15 px-3 py-1.5 text-primary outline-none hover:bg-primary/25 focus-visible:bg-primary/25">
          {t.capture.keep}
        </button>
      </div>
    </form>
  );
}
