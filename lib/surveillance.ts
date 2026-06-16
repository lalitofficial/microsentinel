"use client";

// Typed client + React hooks for the Go surveillance gateway.
// REST: /api/book, /api/candles, /api/alerts/recent
// WS:   /ws/alerts (live alert tape), /ws/book (live order book)

import { useEffect, useRef, useState } from "react";

export type Severity = "low" | "medium" | "high" | "critical";

export interface Alert {
  id: string;
  type: string;
  severity: Severity;
  exchange: string;
  symbol: string;
  ts_ns: number;
  score: number;
  explanation: string;
  features: Record<string, string>;
}

export type Level = [price: number, size: number];

export interface Book {
  exchange: string;
  symbol: string;
  seq: number;
  ts_ns: number;
  bids: Level[];
  asks: Level[];
}

export interface Candle {
  t: string;
  o: number;
  h: number;
  l: number;
  c: number;
  v: number;
}

const HTTP_BASE =
  process.env.NEXT_PUBLIC_GATEWAY_HTTP ?? "http://localhost:8090";
const WS_BASE = process.env.NEXT_PUBLIC_GATEWAY_WS ?? "ws://localhost:8090";

export async function getCandles(
  exchange: string,
  symbol: string,
  limit = 300,
): Promise<Candle[]> {
  const url = `${HTTP_BASE}/api/candles?exchange=${exchange}&symbol=${symbol}&limit=${limit}`;
  const res = await fetch(url);
  if (!res.ok) throw new Error(`candles ${res.status}`);
  return res.json();
}

export type ConnState = "connecting" | "open" | "closed";

/** Subscribe to a websocket with auto-reconnect; calls `onMessage` per frame. */
function useReconnectingWs(
  url: string | null,
  onMessage: (data: unknown) => void,
): ConnState {
  const [state, setState] = useState<ConnState>("connecting");
  const cbRef = useRef(onMessage);
  cbRef.current = onMessage;

  useEffect(() => {
    if (!url) return;
    let ws: WebSocket | null = null;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let closed = false;

    const connect = () => {
      setState("connecting");
      ws = new WebSocket(url);
      ws.onopen = () => setState("open");
      ws.onmessage = (ev) => {
        try {
          cbRef.current(JSON.parse(ev.data));
        } catch {
          /* ignore malformed frame */
        }
      };
      ws.onclose = () => {
        setState("closed");
        if (!closed) timer = setTimeout(connect, 1500);
      };
      ws.onerror = () => ws?.close();
    };
    connect();

    return () => {
      closed = true;
      if (timer) clearTimeout(timer);
      ws?.close();
    };
  }, [url]);

  return state;
}

/** Live alert tape, newest first, capped at `max`. */
export function useAlerts(max = 120): { alerts: Alert[]; conn: ConnState } {
  const [alerts, setAlerts] = useState<Alert[]>([]);
  const conn = useReconnectingWs(`${WS_BASE}/ws/alerts`, (data) => {
    const a = data as Alert;
    setAlerts((prev) => [a, ...prev].slice(0, max));
  });
  return { alerts, conn };
}

/** Live order book for a symbol on a venue. */
export function useBook(
  exchange: string,
  symbol: string,
  depth = 25,
): { book: Book | null; conn: ConnState } {
  const [book, setBook] = useState<Book | null>(null);
  const url = `${WS_BASE}/ws/book?exchange=${exchange}&symbol=${symbol}&depth=${depth}`;
  const conn = useReconnectingWs(url, (data) => setBook(data as Book));
  return { book, conn };
}
