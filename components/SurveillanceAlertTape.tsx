"use client";

import type { Alert, Severity } from "@/lib/surveillance";

const SEV: Record<Severity, { dot: string; label: string }> = {
  low: { dot: "bg-neutral-400", label: "text-neutral-400" },
  medium: { dot: "bg-amber-400", label: "text-amber-400" },
  high: { dot: "bg-orange-500", label: "text-orange-400" },
  critical: { dot: "bg-rose-500", label: "text-rose-400" },
};

function ts(nanos: number): string {
  const ms = Math.floor(nanos / 1_000_000);
  return new Date(ms).toLocaleTimeString([], {
    hour12: false,
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export default function SurveillanceAlertTape({ alerts }: { alerts: Alert[] }) {
  if (alerts.length === 0) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-neutral-500">
        no alerts yet — the tape lights up as manipulation patterns are detected
      </div>
    );
  }
  return (
    <ul className="divide-y divide-neutral-800 overflow-y-auto">
      {alerts.map((a) => {
        const sev = SEV[a.severity] ?? SEV.low;
        return (
          <li key={a.id} className="flex gap-2 px-3 py-2 text-xs">
            <span className={`mt-1 h-2 w-2 shrink-0 rounded-full ${sev.dot}`} />
            <div className="min-w-0 flex-1">
              <div className="flex items-center justify-between gap-2">
                <span className={`font-semibold uppercase tracking-wide ${sev.label}`}>
                  {a.type}
                </span>
                <span className="text-neutral-500">{ts(a.ts_ns)}</span>
              </div>
              <div className="text-neutral-300">
                <span className="text-neutral-400">
                  {a.exchange} · {a.symbol}
                </span>{" "}
                — {a.explanation}
              </div>
              <div className="mt-0.5 text-[10px] text-neutral-500">
                score {(a.score * 100).toFixed(0)}%
                {Object.entries(a.features)
                  .slice(0, 4)
                  .map(([k, v]) => ` · ${k}=${v}`)
                  .join("")}
              </div>
            </div>
          </li>
        );
      })}
    </ul>
  );
}
