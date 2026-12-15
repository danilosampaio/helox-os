'use client';

import {
  AlarmClock, AppWindow, Bell, Cable, Clock, Code, Cpu, Database, Eye, FileText, Flag, FolderTree, GitBranch, Globe, Hand, HardDrive, Image as Picture, Key, Keyboard, List,
  Lock, type LucideIcon, Mail, MemoryStick, Monitor, Mouse, MousePointer2, Network, Package, Play, Plug, Route, Server, Settings, Skull, Tag, Terminal, Ticket, User, Wifi, X, Zap,
} from 'lucide-react';
import { motion } from 'motion/react';
import { Crossed, type Moment, Stage, Thread } from './scenes/stage';

/** One thing that happens: who does it, what, how it ends up, and what moves because of it. */
export type Step = {
  lane: number;
  text: string;
  /** ok: goes on; wait: sleeps, as it should; stuck: will never go on; fix: what the change does. */
  kind?: 'ok' | 'wait' | 'stuck' | 'fix';
  /** More about it, said under the drawing. */
  note?: string;
  /** Things that change hands: to a lane, to the shelf they all reach, or out of the picture. */
  move?: Record<string, number | 'shelf' | 'gone'>;
  /** Something sent: from this lane unless said otherwise. A lost one never arrives. */
  send?: { to: number; from?: number; icon: IconName; label?: string; lost?: boolean };
};

/** A thing the lanes hold, hand over, take and lose: a lock, a port, a piece of memory. */
export type Thing = { icon: IconName; label: string; at?: number | 'shelf' };

const icons = {
  alarm: AlarmClock, bell: Bell, clock: Clock, cpu: Cpu, eye: Eye, file: FileText, flag: Flag, hand: Hand, key: Key, keyboard: Keyboard, list: List, lock: Lock, mail: Mail, memory: MemoryStick,
  mouse: Mouse, package: Package, play: Play, plug: Plug, pointer: MousePointer2, route: Route, screen: Monitor, skull: Skull, tag: Tag, ticket: Ticket, window: AppWindow, x: X, zap: Zap,
} satisfies Record<string, LucideIcon>;
type IconName = keyof typeof icons;

type Look = { body: 'thread' | 'program' | 'window' | 'device'; icon?: LucideIcon };
/** How each is drawn, by the first of these found in its name. */
const looks: [RegExp, Look][] = [
  [/^(you|developer)/i, { body: 'device', icon: User }],
  [/github releases/i, { body: 'device', icon: Package }],
  [/github actions/i, { body: 'program', icon: GitBranch }],
  [/server/i, { body: 'device', icon: Server }],
  [/hidden window|window under|first window|app window|desktop window|webdesk-view/i, { body: 'window' }],
  [/sign-in page|settings/i, { body: 'window', icon: Settings }],
  [/terminal \(|command/i, { body: 'window', icon: Terminal }],
  [/pseudo-terminal|^shell/i, { body: 'program', icon: Terminal }],
  [/mouse driver/i, { body: 'program', icon: Mouse }],
  [/keyboard driver/i, { body: 'program', icon: Keyboard }],
  [/^mouse/i, { body: 'device', icon: Mouse }],
  [/cable/i, { body: 'device', icon: Cable }],
  [/wireless/i, { body: 'device', icon: Wifi }],
  [/rtl8125/i, { body: 'device', icon: Network }],
  [/hpet|clock/i, { body: 'device', icon: Clock }],
  [/disk cache/i, { body: 'device', icon: MemoryStick }],
  [/medium/i, { body: 'device', icon: Database }],
  [/controller/i, { body: 'device', icon: Cpu }],
  [/thread|joiner|reactor|enumerator|starter|processor/i, { body: 'thread' }],
  [/kernel/i, { body: 'program', icon: Cpu }],
  [/file system/i, { body: 'program', icon: FolderTree }],
  [/disk driver/i, { body: 'program', icon: HardDrive }],
  [/network stack|helox-net|bridge/i, { body: 'program', icon: Network }],
  [/other side/i, { body: 'device', icon: Globe }],
  [/orbital/i, { body: 'program', icon: AppWindow }],
  [/fbbootlogd/i, { body: 'program', icon: Picture }],
  [/helox-update/i, { body: 'program', icon: Package }],
  [/root/i, { body: 'program', icon: Key }],
  [/./, { body: 'program', icon: Code }],
];
const lookOf = (name: string) => looks.find(([pattern]) => pattern.test(name))![1];

const WIDTH = 820;
const FIGURE = 108;
const SAID = 186;
const SAID_HEIGHT = 84;
const HELD = SAID + SAID_HEIGHT + 24;
const ROW = 32;

/**
 * Threads, programs and devices, each drawn as what it is, and what each does in turn: they sleep, get stuck,
 * send things to one another and take things from one another's hands.
 */
export function Sequence({ lanes, steps, title, things = {}, shelf = 'Free' }: { lanes: string[]; steps: Step[]; title?: string; things?: Record<string, Thing>; shelf?: string }) {
  const column = (WIDTH - 24) / lanes.length;
  const center = (lane: number) => 12 + column * (lane + 0.5);

  // Where every thing is at every step, so that going back is as easy as going on.
  const places: Record<string, number | 'shelf' | 'gone'>[] = [];
  for (const step of steps) {
    const before = places.at(-1) ?? Object.fromEntries(Object.entries(things).map(([id, thing]) => [id, thing.at ?? 'gone']));
    places.push({ ...before, ...step.move });
  }
  const heldBy = (at: number, place: number | 'shelf') => Object.keys(things).filter((id) => places[at][id] === place);
  const rows = Math.max(0, ...steps.flatMap((_, at) => lanes.map((__, lane) => heldBy(at, lane).length)));
  const shelved = Object.values(things).some((thing) => thing.at === 'shelf') || steps.some((step) => Object.values(step.move ?? {}).includes('shelf'));
  const shelfAt = HELD + rows * ROW + (rows ? 8 : -6);
  const height = shelved ? shelfAt + 56 : HELD + rows * ROW - (rows ? 4 : 12);

  const moments: Moment[] = steps.map((step) => ({
    who: lanes[step.lane],
    say: step.text,
    note: step.note,
    bad: step.kind === 'stuck',
    good: step.kind === 'fix',
    seconds: 2 + (step.text.length + (step.note?.length ?? 0)) / 24,
  }));

  return (
    <Stage title={title ?? 'What happens'} moments={moments} height={height}>
      {(at) => {
        const step = steps[at];
        const sent = step.send && { ...step.send, from: step.send.from ?? step.lane };
        return (
          <>
            <path d={`M ${center(0)} ${FIGURE} H ${center(lanes.length - 1)}`} className="stroke-fd-muted-foreground/30" strokeWidth={1.5} strokeDasharray="2 6" strokeLinecap="round" />
            {shelved && (
              <g>
                <rect x={20} y={shelfAt} width={WIDTH - 40} height={44} rx={11} className="fill-fd-background/70 stroke-fd-border" strokeDasharray="5 5" />
                <text x={34} y={shelfAt + 26.5} fontSize={11.5} className="fill-fd-muted-foreground">{shelf}</text>
              </g>
            )}
            {lanes.map((lane, index) => {
              const latest = steps.slice(0, at + 1).findLast((item) => item.lane === index);
              return <Actor key={lane} name={lane} x={center(index)} width={column - 14} step={latest} acting={step.lane === index} />;
            })}
            {Object.entries(things).map(([id, thing]) => {
              const place = places[at][id];
              const row = place === 'gone' ? 0 : heldBy(at, place).indexOf(id);
              // What leaves the picture fades where it last was.
              const last = place === 'gone' ? places.slice(0, at).findLast((item) => item[id] !== 'gone')?.[id] ?? nextPlace(places, id) : place;
              const x = last === 'shelf' ? WIDTH / 2 + (heldBy(at, 'shelf').indexOf(id) - (heldBy(at, 'shelf').length - 1) / 2) * 190 : center(Number(last ?? 0));
              const y = last === 'shelf' ? shelfAt + 22 : HELD + row * ROW + 8;
              return <Held key={id} thing={thing} x={x} y={y} shown={place !== 'gone'} moved={step.move?.[id] !== undefined} bad={step.kind === 'stuck' && step.move?.[id] !== undefined} />;
            })}
            {sent && <Sent key={at} {...sent} from={center(sent.from)} to={center(sent.to)} bad={step.kind === 'stuck'} />}
          </>
        );
      }}
    </Stage>
  );
}

const nextPlace = (places: Record<string, number | 'shelf' | 'gone'>[], id: string) => places.find((item) => item[id] !== 'gone')?.[id];

function Actor({ name, x, width, step, acting }: { name: string; x: number; width: number; step?: Step; acting: boolean }) {
  const look = lookOf(name);
  const Icon = look.icon;
  const stuck = step?.kind === 'stuck';
  const asleep = step?.kind === 'wait';
  const fixed = step?.kind === 'fix' && acting;
  const tone = stuck ? 'stroke-red-500' : asleep ? 'stroke-amber-500' : acting ? 'stroke-helox' : 'stroke-fd-muted-foreground/60';
  const said = stuck
    ? 'border-red-500/60 bg-red-500/10 text-red-700 dark:text-red-300'
    : asleep
      ? 'border-amber-500/50 bg-amber-500/10 text-amber-700 dark:text-amber-300'
      : fixed
        ? 'border-helox bg-helox/15 text-fd-foreground'
        : 'border-fd-border bg-fd-background text-fd-foreground';
  return (
    <motion.g initial={false} animate={{ opacity: acting ? 1 : step ? 0.72 : 0.5 }} transition={{ duration: 0.3 }}>
      {acting && <motion.circle cx={x} cy={FIGURE} initial={{ r: 30, opacity: 0.5 }} animate={{ r: 58, opacity: 0 }} transition={{ duration: 1.5, repeat: Infinity, ease: 'easeOut' }} className={`fill-none ${tone}`} strokeWidth={2} />}
      <motion.g initial={false} animate={stuck && acting ? { x: [0, -5, 5, -4, 4, 0] } : { x: 0 }} transition={{ duration: 0.5 }}>
        {look.body === 'thread' && <Thread x={x} y={FIGURE} r={30} asleep={asleep} stuck={stuck} dim={!acting && !asleep && !stuck} />}
        {look.body === 'program' && (
          <g>
            <rect x={x - 44} y={FIGURE - 32} width={88} height={64} rx={16} strokeWidth={2} className={`fill-fd-background transition-colors duration-300 ${tone}`} />
            {stuck ? <Crossed x={x} y={FIGURE + 8} apart={11} size={4} /> : <Eyes x={x} y={FIGURE + 8} closed={asleep} />}
            {Icon && <Icon x={x - 8} y={FIGURE - 24} width={16} height={16} className="text-fd-muted-foreground" />}
            {asleep && <Snore x={x + 44} y={FIGURE - 30} />}
          </g>
        )}
        {look.body === 'window' && (
          <g>
            <rect x={x - 50} y={FIGURE - 35} width={100} height={70} rx={8} strokeWidth={2} className={`fill-fd-background transition-colors duration-300 ${tone}`} />
            <path d={`M ${x - 50} ${FIGURE - 20} h 100`} className={`transition-colors duration-300 ${tone}`} strokeWidth={1.5} />
            {[0, 1, 2].map((dot) => (
              <circle key={dot} cx={x - 41 + dot * 8} cy={FIGURE - 27.5} r={2} className="fill-fd-muted-foreground/60" />
            ))}
            {Icon ? (
              <Icon x={x - 12} y={FIGURE - 5} width={24} height={24} className={acting ? 'text-helox' : 'text-fd-muted-foreground'} />
            ) : (
              [[-8, 70], [4, 52], [16, 62]].map(([dy, length]) => <rect key={dy} x={x - 38} y={FIGURE + dy} width={length} height={4} rx={2} className={acting && !stuck ? 'fill-helox/70' : 'fill-fd-muted-foreground/40'} />)
            )}
          </g>
        )}
        {look.body === 'device' && Icon && (
          <g>
            <circle cx={x} cy={FIGURE} r={34} strokeWidth={2} className={`fill-fd-background transition-colors duration-300 ${tone}`} />
            <Icon x={x - 16} y={FIGURE - 16} width={32} height={32} strokeWidth={1.5} className={`transition-colors duration-300 ${stuck ? 'text-red-500' : asleep ? 'text-amber-500' : acting ? 'text-helox' : 'text-fd-muted-foreground'}`} />
          </g>
        )}
      </motion.g>
      <text x={x} y={FIGURE + 58} textAnchor="middle" fontSize={name.length * 7.2 > width ? Math.max(9.5, width / name.length / 0.55) : 13} fontWeight={600} className="fill-fd-foreground">
        {name}
      </text>
      <foreignObject x={x - width / 2} y={SAID} width={width} height={SAID_HEIGHT}>
        {step && (
          <motion.div
            key={step.text}
            initial={{ opacity: 0, scale: 0.94 }}
            animate={{ opacity: 1, scale: 1 }}
            transition={{ duration: 0.25 }}
            className={`mx-auto w-fit max-w-full rounded-xl border px-3 py-1.5 text-center text-[13px] leading-[1.35] ${said}`}
          >
            {step.text}
          </motion.div>
        )}
      </foreignObject>
    </motion.g>
  );
}

function Eyes({ x, y, closed }: { x: number; y: number; closed: boolean }) {
  return [-11, 11].map((side) => <motion.ellipse key={side} cx={x + side} cy={y} rx={3.4} className="fill-fd-foreground" initial={false} animate={{ ry: closed ? 0.9 : 5 }} transition={{ duration: 0.2 }} />);
}

function Snore({ x, y }: { x: number; y: number }) {
  return [0, 1].map((z) => (
    <motion.text key={z} fontSize={11 + z * 3} fontWeight={600} className="fill-amber-500" initial={{ opacity: 0, x, y }} animate={{ opacity: [0, 1, 0], x: x + 6 + z * 8, y: y - 6 - z * 9 }} transition={{ duration: 2.2, delay: z * 0.6, repeat: Infinity }}>
      z
    </motion.text>
  ));
}

function Held({ thing, x, y, shown, moved, bad }: { thing: Thing; x: number; y: number; shown: boolean; moved: boolean; bad: boolean }) {
  const Icon = icons[thing.icon];
  const width = thing.label.length * 6.5 + 40;
  return (
    <motion.g initial={false} animate={{ x, y, opacity: shown ? 1 : 0, scale: shown ? 1 : 0.6 }} transition={{ duration: 0.75, ease: [0.3, 0, 0.2, 1] }}>
      <rect x={-width / 2} y={-13} width={width} height={26} rx={13} strokeWidth={1.5} className={`fill-fd-background transition-colors duration-500 ${bad ? 'stroke-red-500' : moved ? 'stroke-helox' : 'stroke-fd-muted-foreground/50'}`} />
      <Icon x={-width / 2 + 9} y={-7} width={14} height={14} className={bad ? 'text-red-500' : 'text-helox'} />
      <text x={-width / 2 + 29} y={4} fontSize={12} className="fill-fd-foreground">
        {thing.label}
      </text>
    </motion.g>
  );
}

/** What goes from one to another: over their heads, and down again; or off the way when it is lost. */
function Sent({ from, to, icon, label, lost, bad }: { from: number; to: number; icon: IconName; label?: string; lost?: boolean; bad: boolean }) {
  const Icon = icons[icon];
  const top = 30;
  const start = FIGURE - 44;
  const width = label ? label.length * 6.5 + 40 : 28;
  const tone = bad || lost ? 'red' : 'helox';
  const middle = (from + to) / 2;
  const way = lost
    ? { x: [from, middle, middle + (to - from) * 0.15], y: [start, top, start + 24], opacity: [0, 1, 0] }
    : { x: [from, middle, to], y: [start, top, start - 4], opacity: [0, 1, 1] };
  return (
    <g>
      <motion.path d={`M ${from} ${start} Q ${middle} ${top - 34} ${to} ${start}`} fill="none" strokeWidth={1.5} strokeDasharray="4 5" className={tone === 'red' ? 'stroke-red-500/60' : 'stroke-helox/60'} initial={{ opacity: 0 }} animate={{ opacity: 1 }} />
      <motion.g initial={{ x: from, y: start, opacity: 0 }} animate={way} transition={{ duration: 1.3, ease: 'easeInOut' }}>
        <rect x={-width / 2} y={-13} width={width} height={26} rx={13} strokeWidth={1.5} className={`fill-fd-background ${tone === 'red' ? 'stroke-red-500' : 'stroke-helox'}`} />
        <Icon x={label ? -width / 2 + 9 : -7} y={-7} width={14} height={14} className={tone === 'red' ? 'text-red-500' : 'text-helox'} />
        {label && (
          <text x={-width / 2 + 29} y={4} fontSize={12} className="fill-fd-foreground">
            {label}
          </text>
        )}
      </motion.g>
    </g>
  );
}
