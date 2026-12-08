import { locale, t, timeZone } from "./messages";
import { rateText, sizeText, Trend, type Reading } from "./meters";
import type { Network } from "./network";
import { useNow } from "./now";

/** One instrument of the side panel: a ring filled as far as the measure goes, its figure inside and its name under it. */
function Dial({ name, part, figure, unit, detail, hot }: { name: string; part: number; figure: string; unit?: string; detail?: string; hot?: boolean }) {
  const round = 2 * Math.PI * 42;
  return (
    <div className={`grid justify-items-center gap-1 ${hot ? "text-destructive" : "text-primary"}`}>
      <div className="relative grid size-[4.5rem] place-items-center">
        <svg viewBox="0 0 100 100" fill="none" stroke="currentColor" className="absolute inset-0 size-full -rotate-90">
          <circle cx="50" cy="50" r="48" strokeWidth="1" strokeDasharray="2 6" opacity="0.5" />
          <circle cx="50" cy="50" r="42" strokeWidth="7" opacity="0.14" />
          <circle cx="50" cy="50" r="42" strokeWidth="7" strokeDasharray={`${(Math.min(Math.max(part, 0), 1) * round).toFixed(1)} ${round.toFixed(1)}`} className="transition-[stroke-dasharray] duration-700" />
        </svg>
        <span className="relative grid justify-items-center font-mono text-sm leading-none font-semibold text-foreground tabular-nums">
          {figure}
          {unit && <span className="mt-1 text-[8px] font-normal tracking-[0.1em] text-muted-foreground">{unit}</span>}
        </span>
      </div>
      <span className="font-mono text-[10px] tracking-[0.22em] uppercase">{name}</span>
      {detail && <span className="-mt-1 font-mono text-[9px] text-muted-foreground tabular-nums">{detail}</span>}
    </div>
  );
}

/**
 * The network's instrument: how much is coming in each second as its figure, the ring filled against the
 * most of the last two minutes (100 KB/s at least, so that a quiet line does not look busy), and what is
 * going out under it. Where the system does not count traffic, only whether there is a network.
 */
function NetworkDial({ network }: { network: Network }) {
  if (!network.address) return <Dial name={t.side.network} part={0} figure={t.side.off} hot />;
  if (network.down === null) return <Dial name={t.side.network} part={1} figure={t.side.on} detail={network.address} />;
  const most = Math.max(...network.past, 100_000);
  const [figure, unit] = rateText(network.down).split(" ");
  return <Dial name={t.side.network} part={network.down / most} figure={figure ?? ""} unit={unit} detail={`↑ ${rateText(network.up ?? 0)}`} />;
}

/** How a measure went over the last two minutes, small, with its name in the corner. */
function Past({ name, values }: { name: string; values: readonly number[] }) {
  return (
    <div className="relative col-span-2 h-9 border border-primary/20 text-primary">
      <Trend values={values} className="size-full" />
      <span className="absolute top-0.5 left-1 font-mono text-[8px] tracking-[0.2em] text-muted-foreground uppercase">{name}</span>
    </div>
  );
}

/**
 * What is on the wall behind the windows (the wall itself, a night picture, is the page's ground: `hud-wall`
 * in shell.css), down its right side: a ring of instruments around the time, and
 * under it the machine's figures (processor, memory, disk, network), the ones the strip's meters show.
 */
export function Backdrop({ reading = null, network = null }: { reading?: Reading | null; network?: Network | null }) {
  const now = useNow();
  const percent = (part: number) => `${Math.round(part * 100)}%`;
  return (
    <div aria-hidden className="pointer-events-none absolute inset-0 overflow-hidden">
      <div className="absolute top-5 right-5 grid size-44 place-items-center text-primary">
        <svg viewBox="0 0 400 400" fill="none" stroke="currentColor" className="absolute inset-0 size-full">
          <g className="hud-turn">
            <circle cx="200" cy="200" r="192" strokeWidth="2" strokeDasharray="2 12" opacity="0.7" />
            <circle cx="200" cy="200" r="178" strokeWidth="8" strokeDasharray="150 34 46 34 12 34" opacity="0.85" />
          </g>
          <circle cx="200" cy="200" r="160" strokeWidth="2" opacity="0.35" />
          <g className="hud-turn-back">
            <circle cx="200" cy="200" r="142" strokeWidth="16" strokeDasharray="230 70 90 56" opacity="0.14" />
            <circle cx="200" cy="200" r="142" strokeWidth="3" strokeDasharray="70 22 8 22" opacity="0.9" />
          </g>
          <circle cx="200" cy="200" r="120" strokeWidth="9" strokeDasharray="1.5 7.9" opacity="0.55" />
          <circle cx="200" cy="200" r="104" strokeWidth="2" opacity="0.6" />
        </svg>
        <div className="relative text-center font-mono">
          <time dateTime={now.toISOString()} className="hud-glow block text-2xl font-semibold tracking-wider text-foreground tabular-nums">
            {now.toLocaleTimeString(locale, { timeZone, hour: "2-digit", minute: "2-digit", hour12: false })}
          </time>
          <span className="mt-0.5 block text-[8px] tracking-[0.12em] uppercase">{now.toLocaleDateString(locale, { timeZone, weekday: "short", day: "2-digit", month: "short" })}</span>
        </div>
      </div>

      {(reading || network) && (
        <div className="absolute top-[13.5rem] right-5 grid w-44 grid-cols-2 gap-x-3 gap-y-4 border-t border-primary/15 pt-4 animate-in duration-700 fade-in">
          {reading && (
            <>
              <Dial name={t.side.cpu} part={reading.cpu} figure={percent(reading.cpu)} hot={reading.cpu >= 0.9} />
              <Dial name={t.side.memory} part={reading.memory} figure={percent(reading.memory)} detail={sizeText(reading.stats.memory.used)} hot={reading.memory >= 0.9} />
              <Dial name={t.side.storage} part={reading.storage} figure={percent(reading.storage)} detail={sizeText(reading.stats.storage.total - reading.stats.storage.used)} hot={reading.storage >= 0.9} />
            </>
          )}
          {network && <NetworkDial network={network} />}
          {reading && <Past name={t.side.cpu} values={reading.past.cpu} />}
          {network && network.down !== null && <Past name={`${t.side.network} ↓`} values={network.past.map((rate) => rate / Math.max(...network.past, 100_000))} />}
        </div>
      )}
    </div>
  );
}
