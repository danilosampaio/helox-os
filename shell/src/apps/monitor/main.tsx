import { createRoot } from "react-dom/client";

import { errorText, language, t } from "../../messages";
import { Gauge, sizeText, Trend, useReading, type Stats } from "../../meters";
import { call } from "../client";

function Monitor() {
  const { reading, failure } = useReading((method, params) => call<Stats>(method, params), true);
  const stats = reading?.stats;
  const error = failure ? errorText(failure) : null;

  return (
    <div className="flex h-full flex-col bg-background text-sm text-foreground">
      {error && (
        <p role="alert" className="flex-none border-b bg-destructive/10 px-4 py-2 text-destructive">
          {error}
        </p>
      )}
      {reading && stats && (
        <div className="grid flex-none grid-cols-2 gap-x-6 gap-y-4 border-b p-4">
          <div className="grid gap-2">
            <Gauge label={t.monitor.processor} part={reading.cpu} detail={t.monitor.cores(stats.cpu.cores)} />
            <Trend values={reading.past.cpu} className="h-12 w-full border border-primary/25 text-primary" />
          </div>
          <div className="grid gap-2">
            <Gauge label={t.monitor.memory} part={reading.memory} detail={t.monitor.of(sizeText(stats.memory.used), sizeText(stats.memory.total))} />
            <Trend values={reading.past.memory} className="h-12 w-full border border-primary/25 text-primary" />
          </div>
          <div className="col-span-2">
            <Gauge label={t.monitor.storage} part={reading.storage} detail={t.monitor.of(sizeText(stats.storage.used), sizeText(stats.storage.total))} />
          </div>
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-auto">
        <table className="w-full border-collapse" aria-label={t.monitor.processes}>
          <thead className="sticky top-0 bg-muted text-left text-xs text-muted-foreground">
            <tr>
              <th className="px-4 py-1 font-medium">{t.monitor.name}</th>
              <th className="w-20 px-2 py-1 text-right font-medium">{t.monitor.pid}</th>
              <th className="w-20 px-2 py-1 text-right font-medium">{t.monitor.user}</th>
              <th className="w-20 px-2 py-1 text-right font-medium">{t.monitor.threads}</th>
              {/* What the system says the process has set aside, which on Redox can be more than it uses. */}
              <th className="w-24 px-4 py-1 text-right font-medium">{t.monitor.reserved}</th>
            </tr>
          </thead>
          <tbody>
            {stats?.processes.map((process) => (
              <tr key={process.pid} className="hover:bg-muted/60">
                <td className="max-w-0 truncate px-4 py-1 font-mono text-xs" title={process.name}>
                  {process.name}
                </td>
                <td className="px-2 py-1 text-right text-muted-foreground tabular-nums">{process.pid}</td>
                <td className="px-2 py-1 text-right text-muted-foreground tabular-nums">{process.user}</td>
                <td className="px-2 py-1 text-right text-muted-foreground tabular-nums">{process.threads}</td>
                <td className="px-4 py-1 text-right tabular-nums">{sizeText(process.memory)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
createRoot(document.getElementById("root")!).render(<Monitor />);
