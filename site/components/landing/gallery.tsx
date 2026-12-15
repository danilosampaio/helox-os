'use client';

import { AnimatePresence, motion } from 'motion/react';
import Image from 'next/image';
import { useState } from 'react';

export type Shot = { id: string; label: string; src: string; alt: string; caption: string };

/** Pictures of the running system, one at a time, chosen by tabs. */
export function Gallery({ shots }: { shots: Shot[] }) {
  const [current, setCurrent] = useState(shots[0].id);
  const shot = shots.find((item) => item.id === current) ?? shots[0];
  return (
    <div className="flex flex-col gap-4">
      <div role="tablist" className="mx-auto inline-flex flex-wrap justify-center gap-1 rounded-lg border bg-fd-muted/40 p-1">
        {shots.map((item) => (
          <button
            key={item.id}
            role="tab"
            aria-selected={item.id === current}
            onClick={() => setCurrent(item.id)}
            className={`rounded-md px-3 py-1.5 text-sm font-medium transition-colors ${
              item.id === current ? 'bg-fd-background text-fd-foreground shadow-sm' : 'text-fd-muted-foreground hover:text-fd-foreground'
            }`}
          >
            {item.label}
          </button>
        ))}
      </div>
      <div className="overflow-hidden rounded-xl border bg-black shadow-2xl shadow-helox/10">
        <AnimatePresence mode="wait" initial={false}>
          <motion.div key={shot.id} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.25 }}>
            <Image src={shot.src} alt={shot.alt} width={1920} height={1080} className="h-auto w-full" priority={shot.id === shots[0].id} />
          </motion.div>
        </AnimatePresence>
      </div>
      <p className="text-center text-sm text-fd-muted-foreground">{shot.caption}</p>
    </div>
  );
}
