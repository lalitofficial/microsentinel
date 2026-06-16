import Link from "next/link";
import { Activity } from "lucide-react";

export default function Home() {
  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-6 p-8 text-center">
      <div className="flex items-center gap-3">
        <Activity className="h-8 w-8 text-emerald-400" />
        <h1 className="text-3xl font-semibold">MicroSentinel</h1>
      </div>
      <p className="max-w-xl text-neutral-400">
        Real-time market-manipulation surveillance over live L2 order books — detects
        spoofing, layering, wash trading, and cross-venue dislocations.
      </p>
      <Link
        href="/surveillance"
        className="rounded-md bg-emerald-500 px-4 py-2 font-medium text-neutral-900 hover:bg-emerald-400"
      >
        Open the surveillance desk
      </Link>
    </main>
  );
}
