'use client';

import { Bell } from 'lucide-react';
import { motion } from 'motion/react';
import { type Moment, Region, Stage, Thread } from './stage';

const before: Moment[] = [
  { say: 'Two threads of one program. The word they use to wait for each other is at address 0x40, which the page table leads to frame F of the memory.' },
  { say: 'One thread goes to sleep until the word changes. The kernel files its wait in a drawer, under the name of the frame: F.' },
  { say: 'The other thread forks. Nothing is copied yet: parent and child share frame F until one of them writes to it.' },
  { say: 'The parent writes the word. Now it gets a copy of its own, frame G, and its address 0x40 leads there.' },
  { say: 'It asks the kernel to wake whoever waits at 0x40. The kernel follows the address to frame G and opens drawer G.' },
  { say: 'Nobody is there: the wait is still in drawer F.', bad: true },
  { say: 'The thread sleeps for ever, though what it waited for has happened.', bad: true },
];

const after: Moment[] = [
  { say: 'The same two threads, the same word at address 0x40, in frame F.' },
  { say: 'The wait is filed under the address space and the address in it: the parent’s 0x40. The frame is not in the name.', good: true },
  { say: 'The other thread forks. Parent and child share frame F until one of them writes to it.' },
  { say: 'The parent writes the word and moves to frame G, as before. Its address is still 0x40.' },
  { say: 'It asks the kernel to wake whoever waits at the parent’s 0x40: the same name, the same drawer.' },
  { say: 'The wait is there.', good: true },
  { say: 'The thread wakes and goes on.', good: true },
];

const F = { x: 548, y: 66 };
const G = { x: 728, y: 128 };
const DRAWERS = [
  { x: 356, y: 318 },
  { x: 584, y: 318 },
];

/** Why a wait filed under the frame of memory is lost when a fork changes the frame. */
export function FutexFork({ fixed = false }: { fixed?: boolean }) {
  return (
    <Stage title={fixed ? 'After the change' : 'Before the change'} moments={fixed ? after : before} height={430}>
      {(at) => {
        const forked = at >= 2;
        const copied = at >= 3;
        const lost = !fixed && at >= 5;
        const awake = at === 0 || (fixed && at >= 6);
        const filed = at >= 1 && !(fixed && at >= 6);
        const rung = fixed ? DRAWERS[0] : DRAWERS[1];
        const names = fixed ? ['parent, 0x40', 'child, 0x40'] : ['frame F', 'frame G'];
        return (
          <>
            <Region x={20} y={20} width={250} height={180} name="Parent">
              <Address y={164} />
            </Region>
            <Thread x={84} y={88} name="waits" asleep={!awake} lost={lost} />
            <Thread x={200} y={88} name="works" />

            <motion.g initial={false} animate={{ opacity: forked ? 1 : 0, y: forked ? 0 : -60 }}>
              <Region x={20} y={234} width={250} height={170} name="Child" dashed>
                <Address y={270} />
              </Region>
              <Thread x={145} y={342} />
            </motion.g>

            <Region x={480} y={20} width={320} height={180} name="Memory">
              {Array.from({ length: 8 }, (_, i) => (
                <rect key={i} x={548 + (i % 4) * 60} y={66 + Math.floor(i / 4) * 62} width={48} height={48} rx={7} className="fill-fd-muted/40 stroke-fd-border" strokeDasharray="3 4" />
              ))}
            </Region>

            <Wire to={{ x: F.x, y: F.y + 34 }} from={{ x: 254, y: 258 }} shown={forked} dim />
            <Wire to={copied ? { x: G.x, y: G.y + 48 } : { x: F.x, y: F.y + 24 }} from={{ x: 254, y: 159 }} shown below={copied} />

            <Frame name="F" x={F.x} y={F.y} word="0" shown />
            <Frame name="G" x={copied ? G.x : F.x} y={copied ? G.y : F.y} word={copied ? '1' : '0'} shown={copied} fresh />

            <Region x={330} y={262} width={470} height={142} name="Kernel: who waits, and where" />
            {DRAWERS.map((drawer, index) => {
              const opened = at >= 4 && rung === drawer && (at < 6 || !fixed);
              return (
                <motion.g
                  key={names[index]}
                  initial={false}
                  animate={{ x: at === 5 && lost && index === 1 ? [0, -5, 5, -4, 4, 0] : 0 }}
                  transition={{ duration: 0.5 }}
                >
                  <rect
                    x={drawer.x}
                    y={drawer.y}
                    width={196}
                    height={70}
                    rx={9}
                    strokeWidth={opened ? 2 : 1.5}
                    className={`transition-colors duration-500 ${opened ? (fixed ? 'fill-helox/10 stroke-helox' : at >= 5 ? 'fill-red-500/10 stroke-red-500' : 'fill-helox/10 stroke-helox') : 'fill-fd-card stroke-fd-border'}`}
                  />
                  <text x={drawer.x + 12} y={drawer.y + 20} fontSize={12} className="fill-fd-muted-foreground font-mono">
                    {names[index]}
                  </text>
                  {at >= 5 && lost && index === 1 && (
                    <motion.text initial={{ opacity: 0 }} animate={{ opacity: 1 }} x={drawer.x + 98} y={drawer.y + 49} textAnchor="middle" fontSize={13} fontWeight={600} className="fill-red-500">
                      empty
                    </motion.text>
                  )}
                </motion.g>
              );
            })}

            {/* The wait itself: it leaves the thread, and lies in the drawer until somebody takes it out. */}
            <motion.g initial={false} animate={filed ? { x: DRAWERS[0].x + 98, y: DRAWERS[0].y + 43, opacity: 1 } : { x: 84, y: 88, opacity: 0 }}>
              <rect x={-38} y={-14} width={76} height={28} rx={14} className={`transition-colors duration-500 ${lost ? 'fill-red-500/15 stroke-red-500' : 'fill-amber-500/15 stroke-amber-500'}`} strokeWidth={1.5} />
              <text textAnchor="middle" y={4.5} fontSize={12} fontWeight={600} className="fill-fd-foreground">
                zz wait
              </text>
            </motion.g>

            {/* The wake: a bell, from the thread that works to the drawer the kernel opens. */}
            <motion.g
              initial={false}
              animate={at === 4 || at === 5 ? { x: rung.x + 166, y: rung.y - 2, opacity: 1 } : { x: 200, y: 88, opacity: 0 }}
              transition={{ duration: at === 4 ? 1.3 : 0.3, ease: 'easeInOut' }}
            >
              <motion.g animate={{ rotate: [0, -16, 16, -10, 10, 0] }} transition={{ duration: 0.8, repeat: Infinity, repeatDelay: 0.6 }}>
                <circle r={17} className="fill-fd-background stroke-helox" strokeWidth={1.5} />
                <Bell x={-9} y={-9} width={18} height={18} className="text-helox" />
              </motion.g>
            </motion.g>
          </>
        );
      }}
    </Stage>
  );
}

function Address({ y }: { y: number }) {
  return (
    <g>
      <rect x={170} y={y - 18} width={84} height={26} rx={6} className="fill-fd-muted stroke-fd-border" />
      <text x={212} y={y} textAnchor="middle" fontSize={12} className="fill-fd-foreground font-mono">
        0x40
      </text>
    </g>
  );
}

function Wire({ from, to, shown, dim, below }: { from: { x: number; y: number }; to: { x: number; y: number }; shown: boolean; dim?: boolean; below?: boolean }) {
  const path = below
    ? `M ${from.x} ${from.y} C ${from.x + 180} ${from.y + 80} ${to.x - 20} ${to.y + 90} ${to.x + 24} ${to.y}`
    : `M ${from.x} ${from.y} C ${from.x + 120} ${from.y} ${to.x - 140} ${to.y} ${to.x} ${to.y}`;
  return (
    <motion.path
      initial={false}
      animate={{ d: path, opacity: shown ? (dim ? 0.55 : 1) : 0 }}
      fill="none"
      className={dim ? 'stroke-fd-muted-foreground' : 'stroke-helox'}
      strokeWidth={2}
      strokeDasharray={dim ? '4 5' : undefined}
    />
  );
}

function Frame({ name, x, y, word, shown, fresh }: { name: string; x: number; y: number; word: string; shown: boolean; fresh?: boolean }) {
  return (
    <motion.g initial={false} animate={{ x, y, opacity: shown ? 1 : 0 }}>
      <rect width={48} height={48} rx={7} strokeWidth={2} className={fresh ? 'fill-fd-background stroke-helox' : 'fill-fd-background stroke-fd-muted-foreground'} />
      <text x={7} y={15} fontSize={10} fontWeight={600} className="fill-fd-muted-foreground">
        {name}
      </text>
      <text x={25} y={35} textAnchor="middle" fontSize={17} fontWeight={600} className={`font-mono ${fresh ? 'fill-helox' : 'fill-fd-foreground'}`}>
        {word}
      </text>
    </motion.g>
  );
}
