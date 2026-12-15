'use client';

import { HardDrive, Key, Keyboard, type LucideIcon, MonitorCheck, Network, Volume2 } from 'lucide-react';
import { AnimatePresence, MotionConfig, motion } from 'motion/react';
import Link from 'next/link';
import { type ReactNode, useEffect, useRef, useState } from 'react';

type System = 'helox' | 'redox';
type Origin = 'helox' | 'changed' | 'redox';

type Part = {
  id: string;
  name: string;
  /** What it is called, or what it holds, in a few words under the name. */
  under?: string;
  box: [x: number, y: number, width: number, height: number];
  /** The system it is in; in both when left out. */
  only?: System;
  origin: Origin;
  root?: boolean;
  say: string;
  links?: [label: string, href: string][];
  picture?: 'desktop' | 'app' | 'terminal' | 'firefox' | 'launcher' | 'login' | 'netsurf';
  icon?: LucideIcon;
};

const source = (path: string): [string, string] => ['Source', `https://github.com/danilosampaio/helox-os/tree/main/${path}`];

const parts: Part[] = [
  // What you see
  { id: 'desktop', name: 'The desktop', box: [36, 46, 316, 140], only: 'helox', origin: 'helox', picture: 'desktop', say: 'One web page, written in React: the strip, the dock, the app list, the gauges and the locked screen. It stays behind every other window. The sign-in screen is a page too.', links: [source('shell')] },
  { id: 'apps', name: 'Settings, monitor, installer', box: [368, 46, 128, 140], only: 'helox', origin: 'helox', picture: 'app', say: 'The desktop’s own apps: each a web page in a window of its own. A page cannot reach the system. It asks the desktop, which knows what each app is allowed.', links: [source('shell/src/apps')] },
  { id: 'launcher', name: 'launcher', box: [36, 46, 316, 140], only: 'redox', origin: 'redox', picture: 'launcher', say: 'Redox’s panel and app menu: a small native program. In Helox the desktop’s page takes its place, with the strip, the dock and the app list.' },
  { id: 'orblogin', name: 'orblogin', box: [368, 46, 128, 140], only: 'redox', origin: 'redox', picture: 'login', say: 'Redox’s sign-in screen, which starts the launcher for whoever signs in. In Helox websession and a web page take its place.' },
  { id: 'cosmic', name: 'COSMIC apps', box: [512, 46, 128, 140], origin: 'redox', picture: 'terminal', say: 'Files, Terminal and Text Editor of the COSMIC desktop, as Redox builds them: native programs, the same in both systems. Helox gives them its colours.' },
  { id: 'firefox', name: 'Firefox', box: [656, 46, 128, 140], only: 'helox', origin: 'changed', picture: 'firefox', say: 'Built by Helox from Redox’s port, with an output for sound. Redox publishes the package, but as it comes it does not start: it needs a Wayland display.', links: [['What it took', 'https://github.com/danilosampaio/helox-os/blob/main/docs/firefox/README.md']] },
  { id: 'netsurf', name: 'NetSurf', box: [656, 46, 128, 140], only: 'redox', origin: 'redox', picture: 'netsurf', say: 'The browser in Redox’s desktop image: small and quick, for simple pages. Helox has Firefox in its place.' },

  // Programs
  { id: 'websession', name: 'websession', under: 'the session', box: [36, 238, 140, 60], only: 'helox', origin: 'helox', root: true, say: 'A script, and the only part of the desktop that runs as root. It shows the sign-in screen, starts everything else as the person who signed in, and looks at each thing it is asked again before it does it.', links: [source('recipe/webdesk')] },
  { id: 'bridge', name: 'webdesk-bridge', under: 'reaches the system', box: [192, 238, 140, 60], only: 'helox', origin: 'helox', say: 'A small service in Rust, running as the person signed in. The desktop asks it, in lines of JSON behind a token made at each start, for the settings, the gauges and the network. What only root may do, it passes to websession.', links: [source('bridge')] },
  { id: 'view', name: 'webdesk-view', under: 'WebKit', box: [348, 238, 148, 60], only: 'helox', origin: 'helox', say: 'A web engine with nothing around it: one window for the desktop and one for each of its apps. It draws in software, since Redox has no graphics acceleration yet. This is what Helox’s desktop costs.', links: [source('recipe/webdesk'), ['The cost', 'https://github.com/danilosampaio/helox-os/blob/main/docs/benchmark/README.md']] },
  { id: 'wayland', name: 'webdesk-wayland', under: 'Wayland in a window', box: [656, 238, 128, 60], only: 'helox', origin: 'helox', say: 'Firefox speaks Wayland and Orbital does not. This program, in Rust, speaks Wayland to one program and shows it in a window of Orbital.', links: [source('wayland')] },

  // Orbital
  { id: 'orbital', name: 'Orbital', under: 'windows, title bars, focus, keys', box: [348, 346, 436, 50], origin: 'changed', root: true, say: 'Redox’s display server and window manager. Helox keeps it and adds what its desktop needs: a window that stays at the back, room left for the strip and the dock, and a list of the open windows, with their pictures.' },

  // Services and drivers, each a program
  { id: 'redoxfs', name: 'RedoxFS', under: 'files', box: [36, 436, 140, 50], origin: 'changed', root: true, say: 'The file system, a program like any other. Helox made it several times faster, and sure that what a program asks to have kept is on the disk before the program is told so.' },
  { id: 'netstack', name: 'Network stack', under: 'TCP, UDP, addresses', box: [192, 436, 140, 50], origin: 'changed', root: true, say: 'TCP/IP in a program of its own. Helox mended its timing and the ports it lost, and taught it to use two cards: cable and Wi-Fi.' },
  { id: 'audiod', name: 'audiod', under: 'mixes the sound', box: [348, 436, 140, 50], origin: 'redox', root: true, say: 'Redox’s mixer: programs give it sound, and it gives the card one stream. Firefox reaches it through a small PulseAudio library that Helox wrote.' },
  { id: 'inputd', name: 'inputd', under: 'keyboard and pointer', box: [504, 436, 128, 50], origin: 'changed', root: true, say: 'Gathers keys and movements from every keyboard and mouse, and hands them to Orbital. Helox added the Brazilian keyboard.' },
  { id: 'disks', name: 'Disks', under: 'NVMe, SATA', box: [36, 506, 140, 50], origin: 'changed', root: true, icon: HardDrive, say: 'Drivers are programs too. Helox made the NVMe one ask for more at a time, and all of them empty the disk’s own cache when a file has to be safe.' },
  { id: 'cards', name: 'Network cards', under: 'cable, Wi-Fi', box: [192, 506, 140, 50], origin: 'changed', root: true, icon: Network, say: 'Redox’s drivers for wired cards, with the RTL8125 made to work, and Helox’s own driver for a wireless one, the Intel AX200, with its WPA2 handshake.', links: [source('wifi')] },
  { id: 'sound', name: 'Sound card', under: 'Intel HD Audio', box: [348, 506, 140, 50], origin: 'changed', root: true, icon: Volume2, say: 'Redox’s driver. Helox made it find the output that really has the loudspeakers.' },
  { id: 'usb', name: 'USB', under: 'keys, mice, sticks', box: [504, 506, 128, 50], origin: 'changed', root: true, icon: Keyboard, say: 'Redox’s USB driver, mended for the keyboards, mice and sticks of a real PC, which it did not always get to work.' },
  { id: 'screen', name: 'Screen', under: 'vesad', box: [648, 506, 136, 50], origin: 'redox', root: true, icon: MonitorCheck, say: 'The picture memory that the firmware set up, at the screen’s own size. Nothing is accelerated: every point is drawn by the processor.' },

  // Under every program
  { id: 'relibc', name: 'relibc', under: 'the C library', box: [36, 592, 748, 34], origin: 'changed', say: 'Redox’s C library, in Rust: how programs ask the kernel for things. A web engine and a browser use corners of it that nothing had used before, and most of Helox’s fixes are here.' },
  { id: 'kernel', name: 'Kernel', under: 'processes, memory, messages between programs', box: [36, 640, 748, 46], origin: 'changed', root: true, say: 'Redox’s microkernel. It does little, on purpose: it shares out the processor and the memory and carries messages between programs. Files, network and drivers are the programs above. Helox mended how it wakes threads that wait.' },
];

/** Who talks to whom, downwards; the third says in which system when not in both. */
const wires: [from: string, to: string, only?: System][] = [
  ['desktop', 'view', 'helox'], ['apps', 'view', 'helox'], ['firefox', 'wayland', 'helox'],
  ['websession', 'bridge', 'helox'], ['bridge', 'view', 'helox'],
  ['view', 'orbital', 'helox'], ['wayland', 'orbital', 'helox'], ['cosmic', 'orbital'],
  ['launcher', 'orbital', 'redox'], ['orblogin', 'orbital', 'redox'], ['netsurf', 'orbital', 'redox'],
  ['bridge', 'redoxfs', 'helox'], ['bridge', 'netstack', 'helox'],
  ['orbital', 'inputd'], ['orbital', 'screen'],
  ['redoxfs', 'disks'], ['netstack', 'cards'], ['audiod', 'sound'], ['inputd', 'usb'],
  ['disks', 'relibc'], ['cards', 'relibc'], ['sound', 'relibc'], ['usb', 'relibc'], ['screen', 'relibc'], ['relibc', 'kernel'],
];

const tour: Record<System, string[]> = {
  helox: ['desktop', 'apps', 'view', 'bridge', 'websession', 'cosmic', 'firefox', 'wayland', 'orbital', 'redoxfs', 'cards', 'relibc', 'kernel'],
  redox: ['orblogin', 'launcher', 'cosmic', 'netsurf', 'orbital', 'redoxfs', 'disks', 'relibc', 'kernel'],
};

const origins: Record<Origin, string> = { helox: 'Made for Helox', changed: 'Redox’s, changed by Helox', redox: 'Redox’s, as it comes' };
const byId = Object.fromEntries(parts.map((part) => [part.id, part]));

/** What Helox changed in a part of Redox, each with its page. */
export type Changes = { fixes: Change[]; improvements: Change[] };
export type Change = { title: string; url: string };

/** The whole system, cut open: each part can be pointed at, and the drawing turns into Redox as it comes. */
export function SystemMapView({ changes }: { changes: Record<string, Changes> }) {
  const [system, setSystem] = useState<System>('helox');
  const [chosen, setChosen] = useState('desktop');
  const [touring, setTouring] = useState(false);
  const [inView, setInView] = useState(false);
  const frame = useRef<HTMLElement>(null);

  useEffect(() => setTouring(!window.matchMedia('(prefers-reduced-motion: reduce)').matches), []);
  useEffect(() => {
    const seen = new IntersectionObserver(([entry]) => setInView(entry.isIntersecting), { threshold: 0.4 });
    if (frame.current) seen.observe(frame.current);
    return () => seen.disconnect();
  }, []);
  useEffect(() => {
    if (!touring || !inView) return;
    const stops = tour[system];
    const timer = setTimeout(() => setChosen(stops[(stops.indexOf(chosen) + 1) % stops.length]), 5500);
    return () => clearTimeout(timer);
  }, [chosen, inView, system, touring]);

  const choose = (id: string) => {
    setTouring(false);
    setChosen(id);
  };
  const here = parts.filter((part) => !part.only || part.only === system);
  const lit = wires.filter(([from, to, only]) => (!only || only === system) && (from === chosen || to === chosen));
  const near = new Set([chosen, ...lit.flatMap(([from, to]) => [from, to])]);
  const part = byId[chosen];

  return (
    <MotionConfig reducedMotion="user">
      <figure ref={frame} className="not-prose my-6 overflow-hidden rounded-xl border bg-fd-card">
        <figcaption className="flex flex-wrap items-center justify-between gap-3 border-b px-4 py-2.5">
          <div role="group" aria-label="Which system" className="inline-flex rounded-lg border bg-fd-muted/40 p-0.5 text-sm">
            {(['redox', 'helox'] as const).map((item) => (
              <button
                key={item}
                type="button"
                aria-pressed={system === item}
                onClick={() => {
                  setSystem(item);
                  if (byId[chosen].only && byId[chosen].only !== item) setChosen(tour[item][0]);
                }}
                className={`rounded-md px-3 py-1 font-medium transition-colors ${system === item ? 'bg-fd-background text-fd-foreground shadow-sm' : 'text-fd-muted-foreground hover:text-fd-foreground'}`}
              >
                {item === 'redox' ? 'Redox as it comes' : 'Helox'}
              </button>
            ))}
          </div>
          <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-fd-muted-foreground">
            <span className="flex items-center gap-1.5"><i className="size-2.5 rounded-sm bg-helox" /> Helox’s</span>
            <span className="flex items-center gap-1.5"><i className="size-2.5 rounded-sm border-2 border-helox" /> Redox’s, changed</span>
            <span className="flex items-center gap-1.5"><i className="size-2.5 rounded-sm border border-fd-muted-foreground" /> Redox’s</span>
            <span className="flex items-center gap-1.5"><Key className="size-3 text-amber-500" /> runs as root</span>
          </div>
        </figcaption>
        <div className="overflow-x-auto bg-[radial-gradient(var(--color-fd-border)_1px,transparent_1px)] [background-size:20px_20px]">
          <svg viewBox="0 0 820 704" className="w-full min-w-[640px] select-none font-sans">
            <rect x={20} y={14} width={780} height={186} rx={14} className="fill-fd-background/70 stroke-fd-border" />
            <text x={36} y={35} fontSize={12} className="fill-fd-muted-foreground">On the screen</text>
            {wires.map(([from, to, only]) => (
              <Wire key={`${from}-${to}`} from={byId[from]} to={byId[to]} shown={!only || only === system} lit={(!only || only === system) && (from === chosen || to === chosen)} up={to === chosen} />
            ))}
            <g fontSize={12} strokeWidth={8} strokeLinejoin="round" paintOrder="stroke" className="fill-fd-muted-foreground stroke-fd-card">
              {system === 'helox' && <text x={36} y={226}>Behind it</text>}
              <text x={36} y={424}>Services and drivers, each a program of its own</text>
            </g>
            <AnimatePresence initial={false}>
              {here.map((item) => (
                <Node key={item.id} part={item} system={system} chosen={item.id === chosen} near={near.has(item.id)} onChoose={() => choose(item.id)} />
              ))}
            </AnimatePresence>
          </svg>
        </div>
        <motion.div key={chosen} initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.25 }} aria-live={touring ? 'off' : 'polite'} className="min-h-56 border-t px-4 py-3 sm:min-h-44">
          <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
            <span className="font-medium">{part.name}</span>
            <span className="text-xs text-fd-muted-foreground">
              {system === 'redox' ? 'Redox’s' : origins[part.origin]}
              {part.root && ', runs as root'}
            </span>
          </div>
          <p className="mt-1 text-sm text-fd-muted-foreground">{part.say}</p>
          {changes[chosen] && (
            <div className="mt-2 flex flex-col gap-1 text-sm">
              <Changed what={part.origin === 'helox' ? 'Mended in GTK, which it uses' : 'Mended by Helox'} all="/docs/fixes" changes={changes[chosen].fixes} />
              <Changed what="Added by Helox" all="/docs/improvements" changes={changes[chosen].improvements} />
            </div>
          )}
          {part.links && system === 'helox' && (
            <p className="mt-1.5 flex flex-wrap gap-4 text-sm">
              {part.links.map(([label, href]) => (
                <Link key={label} href={href} className="font-medium underline underline-offset-4 hover:text-helox">
                  {label}
                </Link>
              ))}
            </p>
          )}
        </motion.div>
      </figure>
    </MotionConfig>
  );
}

/** A few of the changes by name, and how many more there are. */
function Changed({ what, all, changes }: { what: string; all: string; changes: Change[] }) {
  if (changes.length === 0) return null;
  const shown = changes.slice(0, 3);
  return (
    <p className="leading-relaxed">
      <span className="mr-2 inline-flex items-center gap-1.5 font-medium">
        {what}
        <span className="rounded-full bg-helox/15 px-1.5 text-xs tabular-nums text-helox">{changes.length}</span>
      </span>
      {shown.map((change, index) => (
        <span key={change.url} className="text-fd-muted-foreground">
          {index > 0 && ' · '}
          <Link href={change.url} className="underline decoration-fd-border underline-offset-4 hover:text-fd-foreground hover:decoration-helox">
            {change.title}
          </Link>
        </span>
      ))}
      {changes.length > shown.length && (
        <Link href={all} className="ml-2 whitespace-nowrap text-fd-muted-foreground hover:text-fd-foreground">
          and {changes.length - shown.length} more
        </Link>
      )}
    </p>
  );
}

function Node({ part, system, chosen, near, onChoose }: { part: Part; system: System; chosen: boolean; near: boolean; onChoose: () => void }) {
  const [x, y, width, height] = part.box;
  const origin = system === 'redox' ? 'redox' : part.origin;
  const fill = origin === 'helox' ? 'fill-helox/15' : 'fill-fd-background';
  const stroke = chosen ? 'stroke-helox' : origin === 'redox' ? 'stroke-fd-muted-foreground/50' : 'stroke-helox/60';
  const flat = height < 40;
  const Icon = part.icon;
  return (
    <motion.g
      role="button"
      tabIndex={0}
      aria-label={part.name}
      aria-pressed={chosen}
      onClick={onChoose}
      onKeyDown={(event) => {
        if (event.key !== 'Enter' && event.key !== ' ') return;
        event.preventDefault();
        onChoose();
      }}
      initial={{ opacity: 0, y: -18 }}
      animate={{ opacity: near ? 1 : 0.5, y: 0 }}
      exit={{ opacity: 0, y: 18 }}
      whileHover={{ opacity: 1 }}
      transition={{ duration: 0.35 }}
      className="group cursor-pointer outline-none"
    >
      {chosen && <rect x={x - 4} y={y - 4} width={width + 8} height={height + 8} rx={13} className="fill-none stroke-helox/30" strokeWidth={4} />}
      <rect x={x} y={y} width={width} height={height} rx={9} strokeWidth={chosen ? 2 : 1.5} className={`transition-colors group-hover:stroke-helox group-focus-visible:stroke-helox ${part.picture ? 'fill-[#030b10]' : fill} ${stroke}`} />
      {part.picture ? (
        <>
          <svg x={x + 1} y={y + 1} width={width - 2} height={height - 24} viewBox={`0 0 ${width - 2} ${height - 24}`}>
            <Picture kind={part.picture} width={width - 2} height={height - 24} />
          </svg>
          <path d={`M ${x} ${y + height - 23} h ${width}`} className="stroke-white/10" />
          <text x={x + width / 2} y={y + height - 7.5} textAnchor="middle" fontSize={width < 200 && part.name.length > 22 ? 9 : 11.5} fontWeight={600} className="fill-white">
            {part.name}
          </text>
        </>
      ) : (
        <>
          {Icon && <Icon x={x + width - 30} y={y + height / 2 - 9} width={18} height={18} className="text-fd-muted-foreground" />}
          <text x={x + 13} y={flat ? y + height / 2 + 4.5 : y + height / 2 - 2} fontSize={part.name.length > 14 ? 12 : 13} fontWeight={600} className="fill-fd-foreground">
            {part.name}
          </text>
          <text x={flat ? x + 62 : x + 13} y={flat ? y + height / 2 + 4.5 : y + height / 2 + 14} fontSize={width < 130 ? 10 : 11} className="fill-fd-muted-foreground">
            {part.under}
          </text>
        </>
      )}
      {part.root && !part.picture && <Key x={x + width - 17} y={y + 5} width={11} height={11} className="text-amber-500" />}
    </motion.g>
  );
}

/** A line between two parts, with lights that run along it when one of them is chosen. */
function Wire({ from, to, shown, lit, up }: { from: Part; to: Part; shown: boolean; lit: boolean; up: boolean }) {
  const [fx, fy, fw, fh] = from.box;
  const [tx, ty, tw] = to.box;
  let path: string;
  if (fy === ty) {
    path = `M ${fx + fw} ${fy + fh / 2} H ${tx}`;
  } else {
    // From under the middle of what they have in common, or of each when nothing is.
    const left = Math.max(fx, tx);
    const right = Math.min(fx + fw, tx + tw);
    const common = right - left > 20 ? (left + right) / 2 : undefined;
    const a = common ?? (fx + fw / 2 < tx ? fx + fw - 34 : fx + fw / 2 > tx + tw ? fx + 34 : fx + fw / 2);
    const b = common ?? (fx + fw / 2 < tx ? tx + 26 : tx + tw - 26);
    const middle = (fy + fh + ty) / 2;
    path = `M ${a} ${fy + fh} C ${a} ${middle} ${b} ${middle} ${b} ${ty}`;
  }
  return (
    <g style={{ opacity: shown ? 1 : 0, transition: 'opacity .35s' }}>
      <path d={path} fill="none" strokeWidth={lit ? 2 : 1.5} className={`transition-colors duration-300 ${lit ? 'stroke-helox' : 'stroke-fd-muted-foreground/35'}`} />
      {lit && shown && (
        <motion.path
          d={path}
          fill="none"
          strokeWidth={5}
          strokeLinecap="round"
          strokeDasharray="0.1 26"
          className="stroke-helox"
          initial={{ strokeDashoffset: 0 }}
          animate={{ strokeDashoffset: up ? 26 : -26 }}
          transition={{ duration: 1.1, ease: 'linear', repeat: Infinity }}
        />
      )}
    </g>
  );
}

/** The screens in small: enough to know each by. */
function Picture({ kind, width, height }: { kind: NonNullable<Part['picture']>; width: number; height: number }) {
  const line = (y: number, length: number, tone = 'fill-white/25', x = 12): ReactNode => <rect key={`${x}-${y}`} x={x} y={y} width={length} height={3} rx={1.5} className={tone} />;
  switch (kind) {
    case 'desktop':
      return (
        <>
          <circle cx={200} cy={34} r={30} className="fill-helox/10" />
          <circle cx={200} cy={34} r={14} fill="#b9c4c8" />
          <path d={`M0 72 L46 44 L84 60 L128 40 L176 74 L222 78 L262 42 L${width} 58 V${height} H0 Z`} fill="#0d3040" />
          <path d={`M0 90 L60 76 L130 84 L210 74 L${width} 88 V${height} H0 Z`} fill="#071c26" />
          <path d="M40 92 Q42 74 34 62 M41 80 Q50 68 60 64 M39 74 Q26 66 18 68" fill="none" stroke="#05080c" strokeWidth={3} />
          {[[30, 58], [38, 54], [46, 60], [20, 64], [58, 60], [64, 66], [26, 52], [52, 54], [14, 70]].map(([cx, cy]) => (
            <rect key={`${cx}${cy}`} x={cx} y={cy} width={5} height={4} rx={1} fill="#c9799a" transform={`rotate(${cx * 9} ${cx} ${cy})`} />
          ))}
          <path d={`M0 ${height - 20} H${width}`} className="stroke-helox/50" />
          <rect y={height - 20} width={width} height={20} className="fill-helox/10" />
          {[0, 1, 2, 3, 4, 5].map((i) => (
            <circle key={i} cx={width / 2 - 50 + i * 20} cy={height - 10} r={6} className="fill-helox/20 stroke-helox" />
          ))}
          <rect width={width} height={9} fill="#02060a" />
          {line(3, 26, 'fill-helox', 6)}
          <circle cx={width - 24} cy={30} r={11} fill="none" className="stroke-helox" strokeDasharray="16 4" strokeWidth={1.5} />
          <circle cx={width - 32} cy={56} r={6} fill="none" className="stroke-helox/60" strokeWidth={1.5} />
          <circle cx={width - 15} cy={56} r={6} fill="none" className="stroke-helox/60" strokeWidth={1.5} />
        </>
      );
    case 'app':
      return (
        <>
          <rect width={width} height={11} className="fill-helox/25" />
          {line(24, 34, 'fill-helox')}
          {[38, 54, 70].map((y) => (
            <g key={y}>
              {line(y, 30)}
              <rect x={58} y={y - 4} width={56} height={11} rx={2} fill="none" className="stroke-helox/50" />
            </g>
          ))}
          <rect x={12} y={90} width={40} height={13} rx={2} className="fill-helox" />
        </>
      );
    case 'terminal':
      return (
        <>
          <rect width={width} height={11} className="fill-white/10" />
          <text x={10} y={30} fontSize={9} className="font-mono"><tspan fill="#8fce8f">user</tspan><tspan fill="#fff">$ htop</tspan></text>
          {[40, 50, 60, 70, 80, 90, 100].map((y, i) => line(y, [86, 60, 96, 72, 50, 90, 66][i], i === 1 ? 'fill-helox' : 'fill-white/25', 10))}
        </>
      );
    case 'firefox':
    case 'netsurf':
      return (
        <>
          <rect width={width} height={height} fill={kind === 'firefox' ? '#f4f6f7' : '#dfe3e6'} />
          <rect width={width} height={20} fill="#c8d0d4" />
          <rect x={8} y={7} width={width - 16} height={8} rx={4} fill="#fff" />
          {line(32, 44, 'fill-black/70')}
          {[44, 53, 62, 71, 80, 89, 98].map((y, i) => line(y, kind === 'firefox' && i < 4 ? 54 : 96 - (i % 3) * 14, 'fill-black/20'))}
          {kind === 'firefox' && (
            <>
              <rect x={76} y={32} width={38} height={38} fill="#0a0d10" />
              <circle cx={95} cy={51} r={14} fill="#9aa4a8" />
            </>
          )}
        </>
      );
    case 'launcher':
      return (
        <>
          <rect width={width} height={height} fill="#24435c" />
          <circle cx={width / 2} cy={46} r={22} fill="none" stroke="#7fa4bf" strokeWidth={2} />
          <path d={`M${width / 2 - 34} 46 a34 12 0 1 0 68 0 a34 12 0 1 0 -68 0`} fill="none" stroke="#7fa4bf" strokeWidth={2} />
          <rect y={height - 18} width={width} height={18} fill="#1a1f24" />
          {[0, 1, 2, 3, 4].map((i) => <rect key={i} x={8 + i * 18} y={height - 14} width={10} height={10} rx={2} fill="#8aa0ae" />)}
          {line(height - 11, 24, 'fill-white/60', width - 34)}
        </>
      );
    case 'login':
      return (
        <>
          <rect width={width} height={height} fill="#24435c" />
          <rect x={18} y={34} width={width - 36} height={50} rx={3} fill="#e7ebee" />
          <rect x={27} y={44} width={width - 54} height={11} fill="#fff" stroke="#9fb0bc" />
          <rect x={27} y={62} width={width - 54} height={11} fill="#fff" stroke="#9fb0bc" />
        </>
      );
  }
}
