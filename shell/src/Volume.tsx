import { Volume1, Volume2, VolumeX } from "lucide-react";
import { DropdownMenu } from "radix-ui";
import { useEffect, useRef, useState } from "react";

import { t } from "./messages";
import { bridge } from "./system";
import { useVeil } from "./veil";

type Sound = { present: boolean; volume?: number };

/**
 * How loud the machine is: a button in the strip that opens a slider. It is there only on a machine
 * whose sound the system can play (the bridge says). The bridge sets the loudness and plays a short
 * note at it, so the person hears what they chose.
 */
export function Volume() {
  const [volume, setVolume] = useState<number | null>(null);
  const [open, setOpen] = useState(false);
  const asked = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useVeil(open, () => setOpen(false));

  const take = (sound: Sound) => setVolume(sound.present && typeof sound.volume === "number" ? sound.volume : null);
  useEffect(() => {
    // Asked again each time it is opened: another program may have changed it.
    bridge.call<Sound>("sound.status").then(take, () => undefined);
  }, [open]);

  if (volume === null) return null;

  const choose = (now: number) => {
    setVolume(now);
    // The slider tells every step of a drag; the system is told where it came to rest.
    clearTimeout(asked.current);
    asked.current = setTimeout(() => void bridge.call<Sound>("sound.volume", { volume: now }).then(take, () => undefined), 150);
  };
  const Icon = volume === 0 ? VolumeX : volume < 50 ? Volume1 : Volume2;

  return (
    <DropdownMenu.Root open={open} onOpenChange={setOpen}>
      <DropdownMenu.Trigger
        aria-label={t.sound.level(volume)}
        title={t.sound.level(volume)}
        className="grid size-6 flex-none place-items-center border border-transparent text-primary outline-none hover:border-primary/60 hover:bg-primary/15 focus-visible:border-primary focus-visible:bg-primary/15 data-[state=open]:border-primary data-[state=open]:bg-primary/15"
      >
        <Icon aria-hidden className="size-3.5" />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          side="bottom"
          align="end"
          sideOffset={8}
          className="hud-corners z-50 flex w-64 items-center gap-3 border border-primary/40 bg-card px-3 py-2.5 font-mono text-xs tracking-[0.14em] text-foreground uppercase shadow-[0_0_14px_-8px_var(--primary)]"
        >
          <button type="button" aria-label={volume === 0 ? t.sound.unmute : t.sound.mute} title={volume === 0 ? t.sound.unmute : t.sound.mute} className="grid size-6 flex-none place-items-center text-primary outline-none hover:bg-primary/15 focus-visible:bg-primary/15" onClick={() => choose(volume === 0 ? 50 : 0)}>
            <Icon aria-hidden className="size-4" />
          </button>
          <input
            type="range"
            min={0}
            max={100}
            step={5}
            value={volume}
            aria-label={t.sound.name}
            autoFocus
            onChange={(event) => choose(Number(event.target.value))}
            className="h-1 min-w-0 flex-1 cursor-pointer accent-[var(--primary)]"
          />
          <span className="w-9 flex-none text-right tabular-nums text-primary">{volume}%</span>
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}
