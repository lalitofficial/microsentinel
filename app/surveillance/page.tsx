"use client";

import { useMemo, useState } from "react";
import { Activity, Radio } from "lucide-react";
import { useAlerts, useBook, type ConnState } from "@/lib/surveillance";
import SurveillanceBookHeatmap from "@/components/SurveillanceBookHeatmap";
import SurveillanceAlertTape from "@/components/SurveillanceAlertTape";

const EXCHANGES = ["binance", "coinbase", "synthetic"];
const SYMBOLS = ["BTC-USDT", "ETH-USDT", "SOL-USDT"];

function ConnPill({ state }: { state: ConnState }) {
  const map: Record<ConnState, string> = {
    open: "bg-emerald-500/15 text-emerald-400",
    connecting: "bg-amber-500/15 text-amber-400",
    closed: "bg-rose-500/15 text-rose-400",
  };
  return (
    <span className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs ${map[state]}`}>
      <Radio className="h-3 w-3" />
      {state}
    </span>
  );
}

function Pills({
  options,
  value,
  onChange,
}: {
  options: string[];
  value: string;
  onChange: (v: string) => void;
}) {
  return (
    <div className="flex gap-1">
      {options.map((o) => (
        <button
          key={o}
          onClick={() => onChange(o)}
          className={`rounded-md px-2.5 py-1 text-xs transition ${
            o === value
              ? "bg-neutral-200 text-neutral-900"
              : "bg-neutral-800 text-neutral-300 hover:bg-neutral-700"
          }`}
        >
          {o}
        </button>
      ))}
    </div>
  );
}

export default function SurveillancePage() {
  const [exchange, setExchange] = useState(EXCHANGES[0]);
  const [symbol, setSymbol] = useState(SYMBOLS[0]);
  const { alerts, conn } = useAlerts(150);
  const { book } = useBook(exchange, symbol);

  const counts = useMemo(() => {
    const c: Record<string, number> = {};
    for (const a of alerts) c[a.type] = (c[a.type] ?? 0) + 1;
    return c;
  }, [alerts]);

  return (
    <main className="mx-auto flex h-screen max-w-7xl flex-col gap-3 p-4 text-neutral-100">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Activity className="h-5 w-5 text-emerald-400" />
          <h1 className="text-lg font-semibold">Market Surveillance</h1>
          <ConnPill state={conn} />
        </div>
        <div className="flex flex-wrap items-center gap-4">
          <Pills options={EXCHANGES} value={exchange} onChange={setExchange} />
          <Pills options={SYMBOLS} value={symbol} onChange={setSymbol} />
        </div>
      </header>

      <section className="flex flex-wrap gap-2">
        {Object.keys(counts).length === 0 ? (
          <span className="text-xs text-neutral-500">no alerts in window</span>
        ) : (
          Object.entries(counts).map(([type, n]) => (
            <span
              key={type}
              className="rounded-md bg-neutral-800 px-2 py-1 text-xs text-neutral-300"
            >
              <span className="uppercase tracking-wide text-neutral-400">{type}</span>{" "}
              <span className="font-semibold">{n}</span>
            </span>
          ))
        )}
      </section>

      <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 lg:grid-cols-[360px_1fr]">
        <div className="overflow-hidden rounded-lg border border-neutral-800 bg-neutral-950/60">
          <SurveillanceBookHeatmap book={book} />
        </div>
        <div className="flex min-h-0 flex-col overflow-hidden rounded-lg border border-neutral-800 bg-neutral-950/60">
          <div className="border-b border-neutral-800 px-3 py-1.5 text-xs font-medium text-neutral-400">
            Live alert tape
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto">
            <SurveillanceAlertTape alerts={alerts} />
          </div>
        </div>
      </div>
    </main>
  );
}
