'use client';

import { Key, User } from 'lucide-react';
import { motion } from 'motion/react';
import { type Moment, Stage } from './stage';

const moments: (Moment & { screen: string })[] = [
  { who: 'The firmware', say: 'starts the machine and runs the boot loader it finds on the disk, or on the stick.', screen: 'nothing yet' },
  { who: 'The boot loader', say: 'draws a moon in eclipse, then loads the kernel and the first programs.', note: 'From a stick it copies the whole system into memory, and the shadow leaves the moon as the copy goes.', screen: 'the boot loader’s picture' },
  { who: 'The kernel', say: 'takes over the processors and the memory, and starts the first program. The boot loader is gone.', note: 'It draws nothing: its log goes to the serial line, not over the picture.', screen: 'the same picture' },
  { who: 'The drivers', say: 'start, each a program: disk, screen, USB. With the disk’s there, RedoxFS opens the system’s files.', screen: 'fbbootlogd, which goes on with the moon' },
  { who: 'Orbital', say: 'starts after the network and the sound, and takes the screen only once it has something to show.', screen: 'still the moon' },
  { who: 'websession', say: 'opens the sign-in page, as a user who can do nothing else. The landscape comes out of the dark around the moon.', note: 'It is the only part of the desktop that runs as root.', screen: 'the sign-in page' },
  { who: 'You', say: 'sign in. The bridge checks the name and the password, says who it is, and ends with the page.', screen: 'the sign-in page' },
  { who: 'websession', say: 'starts the desktop’s page and a bridge for it, this time as you.', screen: 'the desktop', good: true },
  { who: 'At a sign-out', say: 'everything of yours is ended, and websession goes back to the sign-in page.', screen: 'the sign-in page' },
];

const BLOCKS: { name: string; under: string; from: number; until?: number; root?: boolean; person?: boolean; mine?: boolean }[] = [
  { name: 'Firmware', under: 'UEFI', from: 0 },
  { name: 'Boot loader', under: 'finds and loads', from: 1, until: 2 },
  { name: 'Kernel', under: 'in the boot loader’s place', from: 2, root: true },
  { name: 'Drivers, RedoxFS', under: 'a program each', from: 3, root: true },
  { name: 'Orbital', under: 'windows', from: 4, root: true },
  { name: 'websession', under: 'the session', from: 5, root: true, mine: true },
  { name: 'Sign-in page', under: 'as “greeter”', from: 5, until: 7, mine: true },
  { name: 'Desktop and bridge', under: 'as you', from: 7, until: 8, person: true, mine: true },
  { name: 'Sign-in page', under: 'as “greeter”', from: 8, mine: true },
];
const FLOOR = [0, 1, 1, 2, 3, 4, 5, 5, 5];

/** What is on the screen and what is running, from the power button to the desktop. */
export function Booting() {
  return (
    <Stage title="From power-on to the desktop" moments={moments} height={392}>
      {(at) => (
        <>
          <Screen at={at} />
          <text x={236} y={356} textAnchor="middle" fontSize={12} className="fill-fd-muted-foreground">
            On the screen: <tspan className="fill-fd-foreground">{moments[at].screen}</tspan>
          </text>
          <text x={664} y={24} textAnchor="middle" fontSize={12} className="fill-fd-muted-foreground">What is running</text>
          {BLOCKS.map((block, index) => {
            const here = at >= block.from && (block.until === undefined || at < block.until);
            const y = 332 - FLOOR[index] * 59;
            const fresh = at === block.from;
            return (
              <motion.g key={index} initial={false} animate={{ opacity: here ? 1 : 0, y: here ? y : y - 46, x: !here && block.until !== undefined && at >= block.until ? 60 : 0 }} transition={{ duration: 0.6, delay: fresh && block.from === 5 ? FLOOR[index] * 0.25 - 1 : 0 }}>
                <rect x={532} y={0} width={264} height={50} rx={10} strokeWidth={fresh ? 2 : 1.5} className={`transition-colors duration-500 ${block.mine ? 'fill-helox/15' : 'fill-fd-background'} ${fresh ? 'stroke-helox' : block.mine ? 'stroke-helox/50' : 'stroke-fd-border'}`} />
                <text x={548} y={22} fontSize={13.5} fontWeight={600} className="fill-fd-foreground">{block.name}</text>
                <text x={548} y={39} fontSize={11.5} className="fill-fd-muted-foreground">{block.under}</text>
                {block.root && <Key x={768} y={18} width={14} height={14} className="text-amber-500" />}
                {block.person && <User x={768} y={18} width={14} height={14} className="text-helox" />}
              </motion.g>
            );
          })}
        </>
      )}
    </Stage>
  );
}

/** The machine's screen: the moon is in one place from the boot loader to the desktop. */
function Screen({ at }: { at: number }) {
  const lit = at >= 1;
  // How far the Earth's shadow has gone from the moon.
  const shadow = [0, 16, 18, 30, 46, 62, 62, 62, 62][at];
  const scenery = at >= 5;
  const signing = at === 5 || at === 6 || at === 8;
  const desktop = at === 7;
  return (
    <g>
      <rect x={32} y={30} width={408} height={248} rx={14} strokeWidth={2} className="fill-[#02070b] stroke-fd-muted-foreground/60" />
      <path d="M 206 278 v 22 h 60 v -22 M 178 302 h 116" className="fill-none stroke-fd-muted-foreground/60" strokeWidth={2} />
      <clipPath id="boot-screen"><rect x={34} y={32} width={404} height={244} rx={12} /></clipPath>
      <clipPath id="boot-moon"><circle cx={292} cy={94} r={25} /></clipPath>
      <g clipPath="url(#boot-screen)">
        <motion.g initial={false} animate={{ opacity: scenery ? 1 : 0 }} transition={{ duration: 1.4 }}>
          <circle cx={292} cy={94} r={62} className="fill-helox/10" />
          <path d="M34 190 L92 122 L140 152 L190 112 L262 172 L300 176 L366 108 L438 150 V276 H34 Z" fill="#0d3040" />
          <path d="M34 218 L130 186 L230 206 L330 184 L438 212 V276 H34 Z" fill="#071c26" />
          <path d="M108 246 Q112 206 96 170 M110 214 Q132 186 152 178 M105 196 Q84 178 66 184" fill="none" stroke="#04070a" strokeWidth={6} strokeLinecap="round" />
          {[[88, 162], [102, 154], [114, 168], [70, 176], [146, 170], [160, 182], [80, 148], [128, 156], [58, 190], [134, 182], [96, 178]].map(([x, y]) => (
            <rect key={`${x}-${y}`} x={x} y={y} width={9} height={7} rx={1.5} fill="#c9799a" transform={`rotate(${x * 7} ${x} ${y})`} />
          ))}
        </motion.g>
        <motion.g initial={false} animate={{ opacity: lit ? 1 : 0 }}>
          <circle cx={292} cy={94} r={25} fill="#c2ccd0" />
          <g clipPath="url(#boot-moon)">
            <motion.circle cy={94} r={31} fill="#3a1512" initial={false} animate={{ cx: 292 + shadow }} transition={{ duration: 1.6, ease: 'easeInOut' }} />
          </g>
        </motion.g>
        <motion.g initial={false} animate={{ opacity: (lit && !scenery) || desktop ? 1 : 0 }}>
          <path d="M34 244 H438" className="stroke-helox/70" />
          {[250, 257, 266].map((y) => <path key={y} d={`M34 ${y} Q 236 ${y - 5} 438 ${y}`} className="fill-none stroke-helox/30" />)}
          {[60, 120, 180, 236, 292, 352, 412].map((x) => <path key={x} d={`M${236 + (x - 236) * 0.8} 244 L${236 + (x - 236) * 1.5} 276`} className="stroke-helox/20" />)}
        </motion.g>
        <motion.g initial={false} animate={{ opacity: signing ? 1 : 0, y: signing ? 0 : 10 }} transition={{ delay: signing && at === 5 ? 0.9 : 0 }}>
          <text x={236} y={168} textAnchor="middle" fontSize={13} className="fill-white font-mono">{at === 6 ? '••••••' : 'user'}</text>
          <path d="M 186 178 H 286" className="stroke-helox" strokeWidth={1.5} />
        </motion.g>
        <motion.g initial={false} animate={{ opacity: desktop ? 1 : 0, y: desktop ? 0 : 14 }}>
          {Array.from({ length: 7 }, (_, i) => <circle key={i} cx={161 + i * 25} cy={260} r={9} strokeWidth={1.3} className="fill-helox/25 stroke-helox" />)}
          <rect x={34} y={32} width={404} height={13} fill="#01040799" />
          <rect x={44} y={37} width={34} height={3} rx={1.5} className="fill-helox" />
          <circle cx={404} cy={76} r={17} strokeWidth={2} strokeDasharray="24 5" className="fill-none stroke-helox" />
          {[[392, 112], [416, 112]].map(([x, y]) => <circle key={x} cx={x} cy={y} r={8} strokeWidth={1.5} className="fill-none stroke-helox/60" />)}
        </motion.g>
      </g>
    </g>
  );
}
