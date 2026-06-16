"use client";

import type { Book, Level } from "@/lib/surveillance";

const LEVELS = 12;

function maxSize(levels: Level[]): number {
  return levels.reduce((m, [, s]) => Math.max(m, s), 0) || 1;
}

function Row({
  price,
  size,
  scale,
  side,
}: {
  price: number;
  size: number;
  scale: number;
  side: "bid" | "ask";
}) {
  const pct = Math.min(100, (size / scale) * 100);
  const bar = side === "bid" ? "bg-emerald-500/20" : "bg-rose-500/20";
  const text = side === "bid" ? "text-emerald-400" : "text-rose-400";
  return (
    <div className="relative grid grid-cols-2 px-2 py-0.5 text-xs tabular-nums">
      <div
        className={`absolute inset-y-0 ${side === "bid" ? "right-0" : "left-0"} ${bar}`}
        style={{ width: `${pct}%` }}
      />
      <span className={`relative ${text}`}>{price.toFixed(2)}</span>
      <span className="relative text-right text-neutral-300">{size.toFixed(4)}</span>
    </div>
  );
}

export default function SurveillanceBookHeatmap({ book }: { book: Book | null }) {
  if (!book) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-neutral-500">
        waiting for book…
      </div>
    );
  }
  const asks = book.asks.slice(0, LEVELS);
  const bids = book.bids.slice(0, LEVELS);
  const scale = Math.max(maxSize(asks), maxSize(bids));
  const bestBid = bids[0]?.[0];
  const bestAsk = asks[0]?.[0];
  const mid = bestBid && bestAsk ? (bestBid + bestAsk) / 2 : undefined;
  const spreadBps =
    bestBid && bestAsk && mid ? ((bestAsk - bestBid) / mid) * 10000 : undefined;

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center justify-between border-b border-neutral-800 px-2 py-1 text-xs text-neutral-400">
        <span>
          {book.exchange} · {book.symbol}
        </span>
        <span>seq {book.seq}</span>
      </div>
      <div className="flex flex-col-reverse">
        {asks
          .slice()
          .reverse()
          .map(([p, s], i) => (
            <Row key={`a${i}`} price={p} size={s} scale={scale} side="ask" />
          ))}
      </div>
      <div className="flex items-center justify-between border-y border-neutral-800 bg-neutral-900/60 px-2 py-1 text-xs">
        <span className="font-medium text-neutral-200">
          {mid ? mid.toFixed(2) : "—"}
        </span>
        <span className="text-neutral-500">
          {spreadBps !== undefined ? `${spreadBps.toFixed(1)} bps` : ""}
        </span>
      </div>
      <div>
        {bids.map(([p, s], i) => (
          <Row key={`b${i}`} price={p} size={s} scale={scale} side="bid" />
        ))}
      </div>
    </div>
  );
}
