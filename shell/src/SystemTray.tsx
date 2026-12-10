import { cn } from "cn";
import { Cpu, EthernetPort, HardDrive, MemoryStick, Unplug, Wifi, type LucideIcon } from "lucide-react";
import { Popover } from "radix-ui";
import { useState, type ReactNode } from "react";

import { t } from "./messages";
import { Gauge, Level, sizeText, Trend, type Reading } from "./meters";
import type { Network } from "./network";
import { bridge } from "./system";
import { useVeil } from "./veil";
import { Wireless } from "./Wireless";

/** One meter of the strip: its sign and a small drawing of the measure, and a panel with the rest when chosen. */
function Meter({ label, Icon, hot, wide, drawing, children }: { label: string; Icon: LucideIcon; hot?: boolean; wide?: boolean; drawing: ReactNode; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  useVeil(open, () => setOpen(false));
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger
        aria-label={label}
        title={label}
        className={cn(
          "flex h-6 flex-none items-center gap-1.5 border border-transparent px-1 outline-none hover:border-primary/60 focus-visible:border-primary data-[state=open]:border-primary data-[state=open]:bg-primary/15",
          hot ? "text-destructive" : "text-primary",
        )}
      >
        <Icon aria-hidden className="size-3.5" />
        {drawing}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          align="end"
          sideOffset={8}
          className={cn("hud-corners relative z-50 grid gap-3 border border-primary/40 bg-card p-4 text-sm text-foreground shadow-[0_0_14px_-8px_var(--primary)] outline-none", wide ? "w-104" : "w-72")}
        >
          {children}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** A measure over the last two minutes, large, with what its ends are. */
function Past({ values }: { values: readonly number[] }) {
  return (
    <div className="grid gap-1">
      <Trend values={values} className="h-16 w-full border border-primary/25 bg-background/60 text-primary" />
      <div className="flex justify-between text-[11px] text-muted-foreground">
        <span>{t.tray.before}</span>
        <span>{t.tray.now}</span>
      </div>
    </div>
  );
}

const Fact = ({ name, value }: { name: string; value: string }) => (
  <div className="flex justify-between gap-3">
    <dt className="text-muted-foreground">{name}</dt>
    <dd className="font-mono text-xs tabular-nums">{value}</dd>
  </div>
);

/**
 * The meters at the right of the top strip: processor, memory, disk and network, each a small drawing that
 * opens into the figures behind it. They show what the System monitor app shows, with the same parts.
 */
export function SystemTray({ reading, network, onMonitor }: { reading: Reading | null; network: Network | null; onMonitor: () => void }) {
  const more = (
    <button type="button" className="justify-self-start border border-primary/50 px-2.5 py-1 font-mono text-[11px] tracking-[0.14em] text-foreground uppercase outline-none hover:bg-primary/15 focus-visible:bg-primary/15" onClick={onMonitor}>
      {t.apps.monitor}
    </button>
  );

  return (
    <div role="group" aria-label={t.tray.title} className="flex flex-none animate-in items-center gap-1 normal-case tracking-normal duration-700 fade-in">
      {reading && (
        <>
          <Meter label={t.monitor.processor} Icon={Cpu} hot={reading.cpu >= 0.9} drawing={<Trend values={reading.past.cpu} className="h-3.5 w-9 border-b border-current/40" />}>
            <Gauge label={t.monitor.processor} part={reading.cpu} detail={t.monitor.cores(reading.stats.cpu.cores)} />
            <Past values={reading.past.cpu} />
            {more}
          </Meter>
          <Meter label={t.monitor.memory} Icon={MemoryStick} hot={reading.memory >= 0.9} drawing={<Trend values={reading.past.memory} className="h-3.5 w-9 border-b border-current/40" />}>
            <Gauge label={t.monitor.memory} part={reading.memory} detail={t.monitor.of(sizeText(reading.stats.memory.used), sizeText(reading.stats.memory.total))} />
            <Past values={reading.past.memory} />
            {more}
          </Meter>
          <Meter label={t.monitor.storage} Icon={HardDrive} hot={reading.storage >= 0.9} drawing={<Level part={reading.storage} className="h-3.5 w-2" />}>
            <Gauge label={t.monitor.storage} part={reading.storage} detail={t.monitor.of(sizeText(reading.stats.storage.used), sizeText(reading.stats.storage.total))} />
            <dl className="grid gap-1">
              <Fact name={t.tray.free} value={sizeText(reading.stats.storage.total - reading.stats.storage.used)} />
            </dl>
            {more}
          </Meter>
        </>
      )}
      {network && (
        <Meter label={network.address ? t.network.on(network.address) : t.network.off} Icon={!network.address ? Unplug : network.wireless ? Wifi : EthernetPort} hot={!network.address} wide drawing={null}>
          <h2 className="font-mono text-xs font-semibold tracking-[0.2em] text-primary uppercase">{t.tray.network}</h2>
          <dl className="grid gap-1">
            <Fact name={t.tray.address} value={network.address ?? t.network.off} />
            <Fact name={t.tray.router} value={network.router ?? "—"} />
            <Fact name={t.tray.names} value={network.names ?? "—"} />
          </dl>
          {/* The wireless networks, to join one or leave it from here: the same part as in Settings. */}
          <h2 className="border-t border-primary/25 pt-3 font-mono text-xs font-semibold tracking-[0.2em] text-primary uppercase">{t.settings.wifi}</h2>
          <Wireless strip call={(method, params) => bridge.call(method, params)} />
        </Meter>
      )}
    </div>
  );
}
