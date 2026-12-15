'use client';

import { ChevronLeft, ChevronRight, Pause, Play } from 'lucide-react';
import { MotionConfig, motion } from 'motion/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

/** One moment of a scene: what is happening, in a sentence, and how long it stays when played by itself. */
export type Moment = { say: string; who?: string; note?: string; seconds?: number; bad?: boolean; good?: boolean };

/**
 * A drawing that moves through its moments, with what happens told under it. Plays by itself while on the
 * screen; the dots and the buttons go to any moment.
 */
export function Stage({ title, moments, height, children }: { title: string; moments: Moment[]; height: number; children: (at: number) => ReactNode }) {
  const [at, setAt] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [inView, setInView] = useState(false);
  const frame = useRef<HTMLElement>(null);

  useEffect(() => setPlaying(!window.matchMedia('(prefers-reduced-motion: reduce)').matches), []);
  useEffect(() => {
    const seen = new IntersectionObserver(([entry]) => setInView(entry.isIntersecting), { threshold: 0.5 });
    if (frame.current) seen.observe(frame.current);
    return () => seen.disconnect();
  }, []);
  useEffect(() => {
    if (!playing || !inView) return;
    const last = at === moments.length - 1;
    const timer = setTimeout(() => setAt(last ? 0 : at + 1), (moments[at].seconds ?? (last ? 5 : 3.2)) * 1000);
    return () => clearTimeout(timer);
  }, [at, inView, moments, playing]);

  const go = (to: number) => {
    setPlaying(false);
    setAt(Math.min(Math.max(to, 0), moments.length - 1));
  };
  const now = moments[at];
  const button = 'rounded-md p-1.5 text-fd-muted-foreground transition-colors hover:bg-fd-accent hover:text-fd-foreground disabled:opacity-30';
  return (
    <MotionConfig reducedMotion="user" transition={{ duration: 0.7, ease: [0.3, 0, 0.2, 1] }}>
      <figure ref={frame} className="not-prose my-6 overflow-hidden rounded-xl border bg-fd-card">
        <figcaption className="border-b px-4 py-2.5 text-sm font-medium">{title}</figcaption>
        <div className="overflow-x-auto bg-[radial-gradient(var(--color-fd-border)_1px,transparent_1px)] [background-size:20px_20px]">
          <svg viewBox={`0 0 820 ${height}`} role="img" aria-label={moments.map((moment) => [moment.who && `${moment.who}:`, moment.say, moment.note].filter(Boolean).join(' ')).join('. ')} className="min-w-[640px] w-full select-none font-sans">
            {children(at)}
          </svg>
        </div>
        <div className="flex flex-col gap-2 border-t px-4 py-3">
          <motion.div
            key={at}
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.25 }}
            aria-live={playing ? 'off' : 'polite'}
            className={`min-h-11 text-sm ${now.bad ? 'text-red-600 dark:text-red-400' : now.good ? 'text-helox' : 'text-fd-foreground'}`}
          >
            {now.who && <span className="font-medium">{now.who}: </span>}
            {now.say}
            {now.note && <p className="mt-0.5 text-fd-muted-foreground">{now.note}</p>}
          </motion.div>
          <div className="flex items-center gap-1">
            <button type="button" aria-label={playing ? 'Pause' : 'Play'} className={button} onClick={() => setPlaying(!playing)}>
              {playing ? <Pause className="size-4" /> : <Play className="size-4" />}
            </button>
            <button type="button" aria-label="Back" className={button} disabled={at === 0} onClick={() => go(at - 1)}>
              <ChevronLeft className="size-4" />
            </button>
            <button type="button" aria-label="Next" className={button} disabled={at === moments.length - 1} onClick={() => go(at + 1)}>
              <ChevronRight className="size-4" />
            </button>
            <div className="ml-2 flex gap-1.5">
              {moments.map((moment, index) => (
                <button
                  key={`${index} ${moment.say}`}
                  type="button"
                  aria-label={`Moment ${index + 1}`}
                  aria-current={index === at}
                  onClick={() => go(index)}
                  className={`h-1.5 rounded-full transition-all ${index === at ? 'w-6 bg-helox' : 'w-1.5 bg-fd-muted-foreground/40 hover:bg-fd-muted-foreground'}`}
                />
              ))}
            </div>
          </div>
        </div>
      </figure>
    </MotionConfig>
  );
}

/** Two eyes crossed out: whoever has them will not go on. */
export function Crossed({ x = 0, y = 0, apart, size }: { x?: number; y?: number; apart: number; size: number }) {
  return (
    <path
      d={[-1, 1].map((side) => `M ${x + side * apart - size} ${y - size} l ${size * 2} ${size * 2} m 0 ${-size * 2} l ${-size * 2} ${size * 2}`).join(' ')}
      className="fill-none stroke-red-500"
      strokeWidth={2}
      strokeLinecap="round"
    />
  );
}

/** A thread, as someone who can sleep, or be stuck. */
export function Thread({ x, y, name, asleep, lost, stuck, dim, r = 24 }: { x: number; y: number; name?: string; asleep?: boolean; lost?: boolean; stuck?: boolean; dim?: boolean; r?: number }) {
  const tone = lost || stuck ? 'stroke-red-500' : asleep ? 'stroke-amber-500' : dim ? 'stroke-fd-muted-foreground/60' : 'stroke-helox';
  return (
    <motion.g initial={false} animate={{ x, y }}>
      <motion.circle r={r} className={`fill-fd-background transition-colors duration-500 ${tone}`} strokeWidth={2} />
      {stuck && <Crossed apart={r * 0.36} size={r * 0.13} />}
      {!stuck && [-1, 1].map((side) => (
        <motion.ellipse key={side} cx={side * r * 0.36} cy={-r * 0.05} rx={r * 0.12} className="fill-fd-foreground" initial={false} animate={{ ry: asleep ? r * 0.03 : r * 0.18 }} transition={{ duration: 0.25 }} />
      ))}
      {asleep &&
        [0, 1, 2].map((z) => (
          <motion.text
            key={z}
            className={lost ? 'fill-red-500' : 'fill-amber-500'}
            fontSize={10 + z * 3}
            fontWeight={600}
            initial={{ opacity: 0, x: r * 0.7, y: -r * 0.7 }}
            animate={{ opacity: [0, 1, 0], x: r * 0.7 + 8 + z * 9, y: -r * 0.8 - 8 - z * 9 }}
            transition={{ duration: 2.4, delay: z * 0.5, repeat: Infinity }}
          >
            z
          </motion.text>
        ))}
      {name && (
        <text y={r + 17} textAnchor="middle" fontSize={12} className="fill-fd-muted-foreground">
          {name}
        </text>
      )}
    </motion.g>
  );
}

/** A named region: a process, the memory, the kernel. */
export function Region({ x, y, width, height, name, children, dashed }: { x: number; y: number; width: number; height: number; name: string; children?: ReactNode; dashed?: boolean }) {
  return (
    <g>
      <rect x={x} y={y} width={width} height={height} rx={14} className="fill-fd-background/80 stroke-fd-border" strokeWidth={1.5} strokeDasharray={dashed ? '5 5' : undefined} />
      <text x={x + 16} y={y + 24} fontSize={13} fontWeight={600} className="fill-fd-foreground">
        {name}
      </text>
      {children}
    </g>
  );
}
