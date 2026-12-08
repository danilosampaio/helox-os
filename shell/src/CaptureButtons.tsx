import { cn } from "cn";
import { Camera, Square, Video } from "lucide-react";
import { useEffect, useState } from "react";

import { t } from "./messages";

const BUTTON = "grid size-6 flex-none place-items-center border outline-none";
const PLAIN = "border-transparent text-primary hover:border-primary/60 hover:bg-primary/15 focus-visible:border-primary focus-visible:bg-primary/15";

/**
 * The strip's two buttons for the screen: a screenshot, and a recording, which the same button starts and
 * ends (it is red while one runs, as is a bar along the top of the screen). The same as Ctrl+Alt+S and
 * Ctrl+Alt+R, which work wherever the keyboard is. There while the program that does it (helox-logs) is:
 * the window program says how it stands in an attribute of the document.
 */
export function CaptureButtons({ onCapture }: { onCapture: (what: "shot" | "record") => void }) {
  const [state, setState] = useState(() => document.documentElement.dataset.heloxCapture);
  useEffect(() => {
    const told = () => setState(document.documentElement.dataset.heloxCapture);
    addEventListener("helox-capture", told);
    return () => removeEventListener("helox-capture", told);
  }, []);
  if (!state) return null;
  const recording = state === "recording";
  return (
    <div className="flex flex-none items-center gap-1.5">
      <button type="button" aria-label={t.capture.shot} title={t.capture.shot} className={cn(BUTTON, PLAIN)} onClick={() => onCapture("shot")}>
        <Camera aria-hidden className="size-3.5" />
      </button>
      <button
        type="button"
        aria-pressed={recording}
        aria-label={recording ? t.capture.stop : t.capture.record}
        title={recording ? t.capture.stop : t.capture.record}
        className={cn(BUTTON, recording ? "animate-pulse border-destructive bg-destructive/20 text-destructive" : PLAIN)}
        onClick={() => onCapture("record")}
      >
        {recording ? <Square aria-hidden className="size-3 fill-current" /> : <Video aria-hidden className="size-3.5" />}
      </button>
    </div>
  );
}
