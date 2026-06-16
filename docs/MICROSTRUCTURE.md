# Microstructure foundations of the detectors

This document grounds every detector in the market-microstructure literature so the
logic is defensible, not ad-hoc. Each detector is specified as: **signal → metric →
fire condition**, with the source it derives from.

## References

1. **Cont, Kukanov & Stoikov (2014), _The Price Impact of Order Book Events_** —
   order-flow imbalance (OFI) and its linear price impact. [arXiv:1011.6402](https://arxiv.org/pdf/1011.6402)
2. **Gould & Bonart (2016), _Queue Imbalance as a One-Tick-Ahead Price Predictor_** —
   best-queue imbalance predicts the next mid move. [arXiv:1512.03492](https://arxiv.org/abs/1512.03492)
3. **Stoikov (2018), _The Micro-Price_** — imbalance/spread-adjusted fair price, a
   martingale that beats the mid. [SSRN 2970694](https://papers.ssrn.com/sol3/papers.cfm?abstract_id=2970694)
4. **Do & Putniņš (2023), _Detecting Layering and Spoofing in Markets_** — empirical
   spoof/layer indicators: unbalanced quotes, high order activity, abnormal
   cancellations, cyclic depth/cancellation patterns. [SSRN 4525036](https://papers.ssrn.com/sol3/papers.cfm?abstract_id=4525036)
5. **Fabre & Challet (2025), _Learning the Spoofability of Limit Order Books_** —
   spoofability as expected manipulation profit = P(fill | predicted move) × Δp − fees;
   multi-timescale, distance-weighted order-flow imbalance. [arXiv:2504.15908](https://arxiv.org/html/2504.15908v1)
6. **Egginton, Van Ness & Van Ness (2016), _Quote Stuffing_** — episodic message
   spikes; new+cancelled orders rise while order size and duration fall; liquidity
   worsens. [Financial Management](https://onlinelibrary.wiley.com/doi/abs/10.1111/fima.12126)
7. **Cong, Li, Tang & Yang (2021), _Crypto Wash Trading_** — Benford's-law leading-digit
   tests and round-number/size clustering distinguish genuine vs fabricated volume.
   [Cowles](https://cowles.yale.edu/sites/default/files/2022-11/cryptowashtrading040521-crypto-wash-trading.pdf)

## Core metrics (the substrate)

Let best bid be `(P_b, Q_b)` and best ask `(P_a, Q_a)`; mid `M = (P_b+P_a)/2`,
spread `S = P_a − P_b`.

**Queue imbalance** (ref 2), over the top `k` levels with summed sizes `Q_b^k`, `Q_a^k`:

```
I_k = (Q_b^k − Q_a^k) / (Q_b^k + Q_a^k)        ∈ [−1, 1]
```
`I > 0` ⇒ buy pressure ⇒ upward one-tick-ahead bias.

**Microprice** (ref 3), the imbalance/spread-adjusted fair price (volume-weighted
mid, equivalent to `M + (S/2)·I_1`):

```
P_micro = (P_b·Q_a + P_a·Q_b) / (Q_a + Q_b) = M + (S/2)·I_1
```
Used instead of the mid as the reference price for spoof "intent" and cross-venue.

**Order-flow imbalance** (ref 1), per book event `n` comparing best levels at `n−1`→`n`:

```
e_n^b = Q_n^b·1{P_n^b ≥ P_{n-1}^b} − Q_{n-1}^b·1{P_n^b ≤ P_{n-1}^b}
e_n^a = Q_n^a·1{P_n^a ≤ P_{n-1}^a} − Q_{n-1}^a·1{P_n^a ≥ P_{n-1}^a}
OFI(window) = Σ (e_n^b − e_n^a)         and   ΔP ≈ OFI / (2·D)
```
OFI is the leading short-horizon driver of price; we track a rolling OFI per symbol.

## Detector specifications

### 1. Spoofing (refs 4, 5, 2, 3)
A genuine-looking limit order placed to move the price, then cancelled before it
trades. Fire when **all** hard gates hold and the soft intent score is high:

- **Hard gates**
  - size relative to prevailing **same-side depth**: `size / depth_sameside ≥ ρ` (ref 4 "unbalanced quotes"; not a raw size) — default `ρ = 0.5`
  - distance from microprice within a manipulation band: `d_min ≤ |P − P_micro|/P_micro·1e4 ≤ d_max` bps (near enough to move imbalance, not a deep resting order)
  - fleeting: `lifetime ≤ T_cancel` ms
  - never traded through during its life (cancel-without-fill, ref 4)
- **Soft intent score** (ref 5 profit signature, ref 2/3 price prediction), each ∈ [0,1], averaged:
  - `imbalance_contribution` = order size / total same-side depth (how much it skewed the book)
  - `microprice_intent` = microprice drifted **toward** the order's side while it rested **and reverted** after cancel (the abandoned price-move)
  - `size_extremity` = squashed z-score of size vs the rolling add-size distribution
- **Severity** scales with the intent score; cooldown per (symbol, type).

### 2. Layering (ref 4)
Spoofing's multi-level form: `≥ N` oversized fleeting cancels **on the same side
within a short window**, producing a one-sided imbalance that collapses. Detected as a
cluster of spoof-grade cancels on one side ⇒ upgrade to Layering, higher severity.

### 3. Quote stuffing (ref 6)
Episodic message spikes that degrade liquidity. Metric = **order-to-trade ratio**
`OTR = messages / max(1, trades)` over a rolling window, plus message-rate z-score,
**and** confirmation that mean order size / lifetime fell during the burst. Fire when
`OTR ≥ τ_otr` and rate z-score `≥ z_rate`.

### 4. Wash trading / momentum ignition (ref 7)
On a public tape (no account IDs) use **distributional** tests over a rolling trade
window:
- **round-number / size clustering**: fraction of trade sizes at "round" values far
  above baseline (bots/wash produce clustering; ref 7)
- **Benford leading-digit deviation**: chi-square of trade-size leading digits vs
  Benford `P(d)=log10(1+1/d)` (genuine flow complies; fabricated often doesn't)
- plus the structural signature: rapid alternating prints in a tight band with no net
  microprice change (wash) **or** a one-sided aggressive run that moves microprice then
  reverts (ignition).

### 5. Cross-venue dislocation (refs 1, 3)
Same asset's **microprice** diverges across venues beyond the fee+latency band for a
sustained interval: `(max_micro − min_micro)/min_micro·1e4 > β` bps persisting ≥ `T`.

## What changed from the v1 heuristics

| Detector | v1 (toy) | v2 (grounded) |
|---|---|---|
| Spoofing | raw size z-score vs **mid** | size **/ depth**, **queue-imbalance contribution**, **microprice intent** (drift+revert) |
| Stuffing | raw message count | **order-to-trade ratio** + size/duration collapse |
| Wash | alternating prints only | **Benford + round-number clustering** + structural test |
| Reference price | mid | **microprice** (ref 3) |
| Substrate | none | **OFI** + **queue imbalance** tracked per symbol |
