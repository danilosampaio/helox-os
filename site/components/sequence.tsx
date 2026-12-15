'use client';

import { AnimatePresence, MotionConfig, motion } from 'motion/react';
import { useEffect, useState } from 'react';

/** One thing that happens on one lane: what it does, and how it ends up. */
export type Step = {
  lane: number;
  text: string;
  /** ok: goes on; wait: sleeps, as it should; stuck: will never go on; fix: what the change does. */
  kind?: 'ok' | 'wait' | 'stuck' | 'fix';
  /** Said under the diagram while this step is the newest. */
  note?: string;
};

const tone: Record<NonNullable<Step['kind']>, string> = {
  ok: 'border-fd-border bg-fd-card text-fd-card-foreground',
  wait: 'border-amber-500/40 bg-amber-500/10 text-amber-700 dark:text-amber-300',
  stuck: 'border-red-500/50 bg-red-500/10 text-red-700 dark:text-red-300',
  fix: 'border-helox/60 bg-helox/10 text-fd-foreground',
};

/**
 * Threads (or programs) side by side, and what each does in turn, shown one step at a time: played by
 * itself, or stepped through with the buttons.
 */
export function Sequence({ lanes, steps, title }: { lanes: string[]; steps: Step[]; title?: string }) {
  const [shown, setShown] = useState(1);
  const [playing, setPlaying] = useState(true);

  useEffect(() => {
    if (!playing) return;
    const timer = setTimeout(() => setShown((n) => (n >= steps.length ? 1 : n + 1)), shown >= steps.length ? 4000 : 1600);
    return () => clearTimeout(timer);
  }, [playing, shown, steps.length]);

  const newest = steps[shown - 1];
  return (
    <MotionConfig reducedMotion="user">
    <figure className="not-prose my-6 overflow-hidden rounded-xl border bg-fd-background">
      {title && <figcaption className="border-b px-4 py-2 text-sm font-medium">{title}</figcaption>}
      <div className="grid gap-3 p-4" style={{ gridTemplateColumns: `repeat(${lanes.length}, minmax(0, 1fr))` }}>
        {lanes.map((lane) => (
          <div key={lane} className="border-b pb-2 text-center font-mono text-xs text-fd-muted-foreground">
            {lane}
          </div>
        ))}
        {steps.map((step, index) => (
          <motion.div
            key={index}
            initial={false}
            animate={index < shown ? { opacity: 1, y: 0 } : { opacity: 0, y: -6 }}
            transition={{ duration: 0.3 }}
            aria-hidden={index >= shown}
            className={`rounded-md border px-3 py-2 text-sm ${tone[step.kind ?? 'ok']} ${index === shown - 1 ? 'ring-2 ring-fd-ring/40' : ''}`}
            style={{ gridColumn: step.lane + 1, gridRow: index + 2 }}
          >
            {step.text}
          </motion.div>
        ))}
      </div>
      <div className="flex items-center gap-3 border-t px-4 py-2 text-sm">
        <button className="rounded-md border px-2 py-0.5 hover:bg-fd-accent" onClick={() => setPlaying((p) => !p)}>
          {playing ? 'Pause' : 'Play'}
        </button>
        <button
          className="rounded-md border px-2 py-0.5 hover:bg-fd-accent disabled:opacity-40"
          disabled={shown <= 1}
          onClick={() => { setPlaying(false); setShown((n) => n - 1); }}
        >
          Back
        </button>
        <button
          className="rounded-md border px-2 py-0.5 hover:bg-fd-accent disabled:opacity-40"
          disabled={shown >= steps.length}
          onClick={() => { setPlaying(false); setShown((n) => n + 1); }}
        >
          Next
        </button>
        <span className="tabular-nums text-fd-muted-foreground">
          {shown} / {steps.length}
        </span>
        <AnimatePresence mode="wait">
          <motion.span
            key={shown}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            className="ml-auto truncate text-fd-muted-foreground"
          >
            {newest?.note}
          </motion.span>
        </AnimatePresence>
      </div>
    </figure>
    </MotionConfig>
  );
}
