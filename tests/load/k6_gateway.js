// k6 load test for the surveillance gateway.
//   k6 run -e GW=http://localhost:8090 -e WS=ws://localhost:8090 tests/load/k6_gateway.js
//
// Exercises the two hot read paths (book snapshot REST + alert-tape WS) under
// concurrency and asserts p95 latency / error-rate SLOs.
import http from "k6/http";
import ws from "k6/ws";
import { check, sleep } from "k6";
import { Trend, Rate } from "k6/metrics";

const GW = __ENV.GW || "http://localhost:8090";
const WS = __ENV.WS || "ws://localhost:8090";

const bookLatency = new Trend("book_latency_ms", true);
const wsConnectRate = new Rate("ws_connect_success");

export const options = {
  scenarios: {
    book_rest: {
      executor: "ramping-vus",
      exec: "bookRest",
      startVUs: 0,
      stages: [
        { duration: "20s", target: 50 },
        { duration: "40s", target: 200 },
        { duration: "20s", target: 0 },
      ],
    },
    alert_ws: {
      executor: "constant-vus",
      exec: "alertWs",
      vus: 25,
      duration: "80s",
    },
  },
  thresholds: {
    book_latency_ms: ["p(95)<150"],
    http_req_failed: ["rate<0.01"],
    ws_connect_success: ["rate>0.95"],
  },
};

export function bookRest() {
  const res = http.get(`${GW}/api/book?exchange=binance&symbol=BTC-USDT&depth=25`);
  bookLatency.add(res.timings.duration);
  check(res, { "book 200": (r) => r.status === 200 });
  sleep(0.2);
}

export function alertWs() {
  const res = ws.connect(`${WS}/ws/alerts`, {}, (socket) => {
    socket.on("open", () => wsConnectRate.add(true));
    socket.on("message", () => {});
    socket.setTimeout(() => socket.close(), 5000);
  });
  check(res, { "ws 101": (r) => r && r.status === 101 });
}
