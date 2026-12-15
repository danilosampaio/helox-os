'use client';

import { Check, FolderTree, Key, Monitor, Network, Settings, TerminalSquare } from 'lucide-react';
import { motion } from 'motion/react';
import { useState } from 'react';
import { type Moment, Stage } from './stage';

const PLACES = {
  settings: { x: 110, y: 104, name: 'Settings', under: 'a page in its window' },
  desktop: { x: 110, y: 272, name: 'The desktop', under: 'a page, behind the rest' },
  view: { x: 330, y: 188, name: 'webdesk-view', under: 'shows the pages' },
  bridge: { x: 528, y: 188, name: 'webdesk-bridge', under: 'runs as you' },
  session: { x: 716, y: 104, name: 'websession', under: 'runs as root' },
  system: { x: 716, y: 272, name: 'The system', under: 'files, programs' },
} as const;
type Place = keyof typeof PLACES;

/** A stretch of the way: through these places, with this written on it. `asks` is what is looked at on arrival. */
type Leg = Moment & { way: Place[]; carries: string; asks?: string; files?: boolean };

const cases: { id: string; label: string; legs: Leg[] }[] = [
  {
    id: 'read',
    label: 'Settings reads the settings',
    legs: [
      { who: 'Settings', say: 'asks for the settings on the one channel a page has, which leads to the program that shows it.', way: ['settings', 'view'], carries: 'settings.get' },
      { who: 'webdesk-view', say: 'hands it to the desktop’s page, with the number of the window it came from.', way: ['view', 'desktop'], carries: 'settings.get, window 7' },
      { who: 'The desktop', say: 'knows which app has that window, and what that app is allowed.', way: ['desktop'], carries: 'settings.get', asks: 'Settings? May it read them?', good: true },
      { who: 'The desktop', say: 'sends it on as a line of JSON, behind a token that only this page was given.', way: ['desktop', 'view', 'bridge'], carries: 'settings.get' },
      { who: 'The bridge', say: 'reads the files of the settings. Anybody may read them, so root is not needed.', way: ['bridge', 'system'], carries: 'read' },
      { who: 'The answer', say: 'goes back the same way, and the page shows it.', way: ['system', 'bridge', 'view', 'desktop', 'view', 'settings'], carries: 'keymap: us', good: true, seconds: 5 },
    ],
  },
  {
    id: 'change',
    label: 'Settings changes the keyboard',
    legs: [
      { who: 'Settings', say: 'asks for another keyboard layout. Through webdesk-view it reaches the desktop, as before.', way: ['settings', 'view', 'desktop'], carries: 'set keymap br', asks: 'May Settings change it?' },
      { who: 'The desktop', say: 'passes it to the bridge.', way: ['desktop', 'view', 'bridge'], carries: 'set keymap br' },
      { who: 'The bridge', say: 'runs as you, and the layout is the whole system’s. It writes one line to websession.', way: ['bridge', 'session'], carries: 'set keymap br' },
      { who: 'websession', say: 'looks again for itself. It knows a short list of such lines, and the layouts the system has.', way: ['session'], carries: 'set keymap br', asks: 'Is “br” a layout it has?', good: true, note: 'Whatever went wrong before this point, nothing that is not on its list gets done as root.' },
      { who: 'websession', say: 'writes the file and applies the layout.', way: ['session', 'system'], carries: 'br' },
      { who: 'The answer', say: 'goes back to the page: ok.', way: ['system', 'session', 'bridge', 'view', 'desktop', 'view', 'settings'], carries: 'ok', good: true, seconds: 5 },
    ],
  },
  {
    id: 'open',
    label: 'The dock opens Files',
    legs: [
      { who: 'The desktop', say: 'is clicked on the icon of Files, and asks the bridge to start it.', way: ['desktop', 'view', 'bridge'], carries: 'app.start files' },
      { who: 'The bridge', say: 'asks websession, which starts every program of the session.', way: ['bridge', 'session'], carries: 'start files' },
      { who: 'websession', say: 'looks the name up among the programs it knows. A name is all it takes: never a command.', way: ['session'], carries: 'start files', asks: 'A program it knows?', good: true },
      { who: 'websession', say: 'runs COSMIC Files as you, not as root.', way: ['session', 'system'], carries: 'cosmic-files', files: true },
      { who: 'Files', say: 'has a window of Orbital’s now, and reaches your files by itself, like any program.', way: ['system'], carries: 'running', files: true, good: true, seconds: 5 },
    ],
  },
];

const LINKS: [Place, Place][] = [['settings', 'view'], ['desktop', 'view'], ['view', 'bridge'], ['bridge', 'session'], ['bridge', 'system'], ['session', 'system']];

/** One request and the doors it goes through: three of them to choose from. */
export function Request() {
  const [chosen, setChosen] = useState(cases[0].id);
  const { label, legs } = cases.find((item) => item.id === chosen) ?? cases[0];
  return (
    <div className="not-prose">
      <div role="group" aria-label="Which request" className="mt-6 -mb-3 inline-flex flex-wrap gap-1 rounded-lg border bg-fd-muted/40 p-0.5 text-sm">
        {cases.map((item) => (
          <button
            key={item.id}
            type="button"
            aria-pressed={item.id === chosen}
            onClick={() => setChosen(item.id)}
            className={`rounded-md px-3 py-1 font-medium transition-colors ${item.id === chosen ? 'bg-fd-background text-fd-foreground shadow-sm' : 'text-fd-muted-foreground hover:text-fd-foreground'}`}
          >
            {item.label}
          </button>
        ))}
      </div>
      <Stage key={chosen} title={label} moments={legs} height={372}>
        {(at) => {
          const leg = legs[at];
          const end = PLACES[leg.way.at(-1)!];
          const used = (a: Place, b: Place) => leg.way.some((place, i) => (place === a && leg.way[i + 1] === b) || (place === b && leg.way[i + 1] === a));
          const width = leg.carries.length * 6.9 + 26;
          const asked = (leg.asks?.length ?? 0) * 5.3 + 40;
          return (
            <>
              {/* The two walls. */}
              <rect x={626} y={16} width={180} height={176} rx={14} strokeDasharray="5 5" className="fill-amber-500/5 stroke-amber-500/50" />
              <text x={640} y={36} fontSize={11.5} className="fill-amber-600 dark:fill-amber-400">root</text>
              <rect x={14} y={16} width={598} height={342} rx={14} strokeDasharray="5 5" className="fill-none stroke-fd-border" />
              <text x={598} y={36} textAnchor="end" fontSize={11.5} className="fill-fd-muted-foreground">you, the person signed in</text>

              {LINKS.map(([a, b]) => (
                <path key={a + b} d={`M ${PLACES[a].x} ${PLACES[a].y} L ${PLACES[b].x} ${PLACES[b].y}`} strokeWidth={used(a, b) ? 2 : 1.5} strokeDasharray={used(a, b) ? undefined : '2 6'} strokeLinecap="round" className={`transition-colors duration-300 ${used(a, b) ? 'stroke-helox/70' : 'stroke-fd-muted-foreground/40'}`} />
              ))}
              {(Object.keys(PLACES) as Place[]).map((id) => (
                <Stop key={id} id={id} lit={leg.way.includes(id)} files={id === 'system' && leg.files} />
              ))}

              <motion.g key={`${chosen}-${at}`} initial={{ x: PLACES[leg.way[0]].x, y: PLACES[leg.way[0]].y - 46 }} animate={{ x: leg.way.map((place) => PLACES[place].x), y: leg.way.map((place) => PLACES[place].y - 46) }} transition={{ duration: Math.max(0.1, (leg.way.length - 1) * 0.75), ease: 'easeInOut' }}>
                <rect x={-width / 2} y={-13} width={width} height={26} rx={13} strokeWidth={1.5} className="fill-fd-background stroke-helox" />
                <text textAnchor="middle" y={4} fontSize={11.5} className="fill-fd-foreground font-mono">{leg.carries}</text>
              </motion.g>
              {leg.asks && (
                <motion.g key={`asks-${chosen}-${at}`} initial={{ opacity: 0, scale: 0.8 }} animate={{ opacity: 1, scale: 1 }} transition={{ delay: (leg.way.length - 1) * 0.75 + 0.2, duration: 0.3 }} style={{ transformOrigin: `${end.x}px ${end.y + 62}px` }}>
                  <rect x={end.x - asked / 2} y={end.y + 49} width={asked} height={27} rx={13.5} strokeWidth={1.5} className="fill-fd-background stroke-emerald-500" />
                  <text x={end.x - 9} y={end.y + 66.5} textAnchor="middle" fontSize={11.5} className="fill-fd-foreground">{leg.asks}</text>
                  <Check x={end.x + asked / 2 - 25} y={end.y + 55} width={15} height={15} strokeWidth={3} className="text-emerald-500" />
                </motion.g>
              )}
            </>
          );
        }}
      </Stage>
    </div>
  );
}

function Stop({ id, lit, files }: { id: Place; lit: boolean; files?: boolean }) {
  const { x, y, name, under } = PLACES[id];
  const Icon = { settings: Settings, desktop: Monitor, view: TerminalSquare, bridge: Network, session: Key, system: FolderTree }[id];
  const page = id === 'settings' || id === 'desktop';
  return (
    <g>
      <rect x={x - 80} y={y - 30} width={160} height={68} rx={11} strokeWidth={lit ? 2 : 1.5} className={`transition-colors duration-300 ${lit ? 'fill-fd-background stroke-helox' : 'fill-fd-background stroke-fd-border'}`} />
      {page && <path d={`M ${x - 80} ${y - 17} h 160`} className={`transition-colors duration-300 ${lit ? 'stroke-helox/60' : 'stroke-fd-border'}`} />}
      <Icon x={x - 68} y={y - 3} width={19} height={19} className={`transition-colors duration-300 ${id === 'session' ? 'text-amber-500' : lit ? 'text-helox' : 'text-fd-muted-foreground'}`} />
      <text x={x - 41} y={y + 6} fontSize={13} fontWeight={600} className="fill-fd-foreground">{files ? 'COSMIC Files' : name}</text>
      <text x={x - 41} y={y + 23} fontSize={under.length > 20 ? 9.8 : 10.5} className="fill-fd-muted-foreground">{files ? 'runs as you' : under}</text>
    </g>
  );
}
