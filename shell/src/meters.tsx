import { useEffect, useRef, useState } from "react";

import { locale } from "./messages";

// The machine's figures and how they are drawn: shared by the System monitor app and by the meters in the
// desktop's top strip, so that both show the same thing the same way.

export type Process = { pid: number; user: number; name: string; memory: number; threads: number };
export type Stats = {
  cpu: { busy: number; total: number; cores: number };
  memory: { total: number; used: number };
  storage: { total: number; used: number };
  processes: Process[];
};
/** The latest figures, the part of each in use from 0 to 1, and how those parts went over the last minutes. */
export type Reading = { stats: Stats; cpu: number; memory: number; storage: number; past: { cpu: number[]; memory: number[] } };

/** How often the machine is asked, and how many answers are remembered: two minutes of them. */
export const EVERY = 2000;
const REMEMBERED = 60;

export function sizeText(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toLocaleString(locale, { maximumFractionDigits: unit > 1 ? 1 : 0 })} ${units[unit]}`;
}

/**
 * Asks the machine for its figures every two seconds. `ask` is whatever reaches the system from where this
 * runs: the bridge for the desktop, the desktop for an app.
 */
export function useReading(ask: (method: string, params: object) => Promise<Stats>, withProcesses: boolean): { reading: Reading | null; failure: unknown } {
  const [reading, setReading] = useState<Reading | null>(null);
  const [failure, setFailure] = useState<unknown>(null);
  const asking = useRef(ask);
  asking.current = ask;

  useEffect(() => {
    let before: Stats["cpu"] | null = null;
    let past = { cpu: [] as number[], memory: [] as number[] };
    const once = () =>
      asking.current("sys.stats", { processes: withProcesses }).then(
        (stats) => {
          // How busy the processor was since it was last asked: the system only tells what it has spent in all.
          const cpu = before && stats.cpu.total > before.total ? (stats.cpu.busy - before.busy) / (stats.cpu.total - before.total) : 0;
          const memory = stats.memory.total ? stats.memory.used / stats.memory.total : 0;
          if (before) past = { cpu: [...past.cpu, cpu].slice(-REMEMBERED), memory: [...past.memory, memory].slice(-REMEMBERED) };
          before = stats.cpu;
          setReading({ stats, cpu, memory, storage: stats.storage.total ? stats.storage.used / stats.storage.total : 0, past });
          setFailure(null);
        },
        (error) => setFailure(error),
      );
    void once();
    const timer = setInterval(once, EVERY);
    return () => clearInterval(timer);
  }, [withProcesses]);

  return { reading, failure };
}

/** A rate in bytes a second, short: "850 B/s", "12 KB/s", "3,4 MB/s". */
export function rateText(bytes: number): string {
  if (bytes < 1000) return `${Math.round(bytes)} B/s`;
  if (bytes < 1e6) return `${Math.round(bytes / 1000)} KB/s`;
  return `${(bytes / 1e6).toLocaleString(locale, { maximumFractionDigits: 1 })} MB/s`;
}

const whole = (part: number) => Math.round(Math.min(Math.max(part, 0), 1) * 100);

/** A measure from nothing to all, as a bar and the number beside it. */
export function Gauge({ label, part, detail }: { label: string; part: number; detail: string }) {
  const percent = whole(part);
  return (
    <div className="grid gap-1.5">
      <div className="flex items-baseline justify-between gap-3">
        <h2 className="font-mono text-xs font-semibold tracking-[0.2em] text-primary uppercase">{label}</h2>
        <span className="text-xs text-muted-foreground normal-case tracking-normal">{detail}</span>
      </div>
      <div role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent} className="flex items-center gap-3">
        <div className="h-2 flex-1 bg-primary/15">
          <div className={`h-full transition-[width] duration-500 ${percent >= 90 ? "bg-destructive" : "bg-primary shadow-[0_0_4px_var(--primary)]"}`} style={{ width: `${percent}%` }} />
        </div>
        <span className="w-12 text-right font-mono text-sm tabular-nums">{percent}%</span>
      </div>
    </div>
  );
}

/**
 * How a measure went: the oldest at the left, now at the right, filled under the line. Drawn for as many
 * points as are remembered, so that it grows from the right as the first ones come in.
 */
export function Trend({ values, className }: { values: readonly number[]; className?: string }) {
  const step = 100 / (REMEMBERED - 1);
  const points = values.map((value, i) => `${((REMEMBERED - values.length + i) * step).toFixed(2)},${(100 - whole(value)).toFixed(0)}`);
  const first = (REMEMBERED - values.length) * step;
  return (
    <svg aria-hidden viewBox="0 0 100 100" preserveAspectRatio="none" className={className}>
      {points.length > 1 && (
        <>
          <polygon points={`${first.toFixed(2)},100 ${points.join(" ")} 100,100`} fill="currentColor" opacity="0.3" />
          <polyline points={points.join(" ")} fill="none" stroke="currentColor" strokeWidth="2" vectorEffect="non-scaling-stroke" />
        </>
      )}
    </svg>
  );
}

/** How full something is, as a small upright bar: for what changes too slowly to be worth a line. */
export function Level({ part, className }: { part: number; className?: string }) {
  return (
    <span aria-hidden className={`relative inline-block overflow-hidden border border-current/60 ${className ?? ""}`}>
      <span className="absolute inset-x-0 bottom-0 bg-current" style={{ height: `${whole(part)}%` }} />
    </span>
  );
}
