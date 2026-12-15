'use client';

import { ChevronLeft, ChevronRight, Pause, Play } from 'lucide-react';
import Image from 'next/image';
import { useCallback, useEffect, useRef, useState } from 'react';

/** A screen of the system: a picture, or a recording whose first picture is the still. */
export type Scene = { id: string; label: string; alt: string; caption: string; still: string; video?: string };

const STILL_SECONDS = 6;

/** The system's main screens, one after the other: recordings play to their end, pictures stay a while. */
export function Tour({ scenes }: { scenes: Scene[] }) {
  const [at, setAt] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [inView, setInView] = useState(false);
  const [hidden, setHidden] = useState(false);
  const [done, setDone] = useState(0);
  const frame = useRef<HTMLDivElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const scene = scenes[at];
  const running = playing && inView && !hidden;

  const go = useCallback(
    (to: number) => {
      setDone(0);
      setAt((to + scenes.length) % scenes.length);
    },
    [scenes.length],
  );

  // Nothing moves by itself for who asked the system for less motion.
  useEffect(() => setPlaying(!window.matchMedia('(prefers-reduced-motion: reduce)').matches), []);

  // Behind another window or tab it waits, and goes on from where it was.
  useEffect(() => {
    const look = () => setHidden(document.visibilityState === 'hidden');
    look();
    document.addEventListener('visibilitychange', look);
    return () => document.removeEventListener('visibilitychange', look);
  }, []);

  useEffect(() => {
    const seen = new IntersectionObserver(([entry]) => setInView(entry.isIntersecting), { threshold: 0.4 });
    if (frame.current) seen.observe(frame.current);
    return () => seen.disconnect();
  }, []);

  useEffect(() => {
    if (scene.video) {
      // Only a browser that does not let videos start by themselves stops it: a start cut short, as when the
      // browser saves power, is not that.
      if (running) video.current?.play().catch((error: DOMException) => error.name === 'NotAllowedError' && setPlaying(false));
      else video.current?.pause();
      return;
    }
    if (!running) return;
    const start = performance.now();
    const timer = setInterval(() => {
      const passed = (performance.now() - start) / 1000 / STILL_SECONDS;
      if (passed >= 1) go(at + 1);
      else setDone(passed);
    }, 100);
    return () => clearInterval(timer);
  }, [at, go, running, scene.video]);

  return (
    <section
      aria-roledescription="carousel"
      aria-label="Helox on the screen"
      className="flex flex-col gap-4"
      onKeyDown={(event) => {
        if (event.key === 'ArrowLeft') go(at - 1);
        else if (event.key === 'ArrowRight') go(at + 1);
        else return;
        event.preventDefault();
      }}
    >
      <div ref={frame} className="group relative aspect-video overflow-hidden rounded-xl border bg-black shadow-2xl shadow-helox/20">
        {scene.video ? (
          <video
            key={scene.id}
            ref={video}
            className="size-full"
            poster={scene.still}
            aria-label={scene.alt}
            muted
            playsInline
            preload="auto"
            onTimeUpdate={({ currentTarget: { currentTime, duration } }) => setDone(duration ? currentTime / duration : 0)}
            onEnded={() => go(at + 1)}
          >
            <source src={`${scene.video}.webm`} type="video/webm" />
            <source src={`${scene.video}.mp4`} type="video/mp4" />
          </video>
        ) : (
          <Image src={scene.still} alt={scene.alt} width={1920} height={1080} priority={at === 0} className="size-full" />
        )}
        <Control side="left-3" label="Previous screen" onClick={() => go(at - 1)}>
          <ChevronLeft className="size-5" />
        </Control>
        <Control side="right-3" label="Next screen" onClick={() => go(at + 1)}>
          <ChevronRight className="size-5" />
        </Control>
      </div>
      <p aria-live={running ? 'off' : 'polite'} className="min-h-10 text-balance text-center text-sm text-fd-muted-foreground">
        {scene.caption}
      </p>
      <div className="flex flex-wrap items-center justify-center gap-1">
        {scenes.map((item, index) => (
          <button
            key={item.id}
            type="button"
            aria-current={index === at}
            onClick={() => go(index)}
            className={`relative overflow-hidden rounded-md px-3 py-1.5 text-sm font-medium transition-colors ${
              index === at ? 'bg-fd-accent text-fd-foreground' : 'text-fd-muted-foreground hover:text-fd-foreground'
            }`}
          >
            {item.label}
            {index === at && (
              <span aria-hidden className="absolute inset-x-0 bottom-0 h-0.5 origin-left bg-helox" style={{ transform: `scaleX(${done})` }} />
            )}
          </button>
        ))}
        <button
          type="button"
          aria-label={playing ? 'Pause' : 'Play'}
          onClick={() => setPlaying(!playing)}
          className="ml-1 rounded-md p-2 text-fd-muted-foreground transition-colors hover:bg-fd-accent hover:text-fd-foreground"
        >
          {playing ? <Pause className="size-4" /> : <Play className="size-4" />}
        </button>
      </div>
    </section>
  );
}

function Control({ side, label, onClick, children }: { side: string; label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      onClick={onClick}
      className={`absolute top-1/2 ${side} -translate-y-1/2 rounded-full border border-white/15 bg-black/60 p-2 text-white opacity-70 backdrop-blur transition-opacity hover:opacity-100 focus-visible:opacity-100 md:opacity-0 md:group-hover:opacity-100`}
    >
      {children}
    </button>
  );
}
