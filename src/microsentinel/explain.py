"""LLM alert explainer. Turns a structured surveillance alert into a concise,
analyst-readable rationale grounded in the detector's own feature vector.

Uses Azure OpenAI when credentials are present (matching the platform's existing
AI stack); otherwise returns a deterministic template so the pipeline — and CI —
work fully offline.
"""

from __future__ import annotations

import os

from .detectors import Alert

SYSTEM = (
    "You are a market-surveillance analyst. Given a structured alert and its "
    "feature vector, explain in 2-3 sentences why the pattern is consistent with "
    "the named manipulation type, what would confirm or refute it, and the next "
    "investigative step. Be precise and avoid hype."
)


def _user_prompt(alert: Alert, context: str | None) -> str:
    feats = "\n".join(f"  {k}: {v}" for k, v in alert.features.items())
    ctx = f"\nContext:\n{context}" if context else ""
    return (
        f"Alert type: {alert.kind}\n"
        f"Severity: {alert.severity}\n"
        f"Venue/symbol: {alert.exchange} {alert.symbol}\n"
        f"Detector summary: {alert.explanation}\n"
        f"Features:\n{feats}{ctx}"
    )


def _fallback(alert: Alert) -> str:
    feats = ", ".join(f"{k}={v}" for k, v in alert.features.items())
    return (
        f"[{alert.severity.upper()}] {alert.kind} on {alert.symbol} ({alert.exchange}): "
        f"{alert.explanation}. Signals: {feats}."
    )


def explain_alert(alert: Alert, context: str | None = None, *, deployment: str | None = None) -> str:
    key = os.getenv("AZURE_OPENAI_API_KEY")
    endpoint = os.getenv("AZURE_OPENAI_ENDPOINT")
    if not key or not endpoint:
        return _fallback(alert)
    try:
        from openai import AzureOpenAI

        client = AzureOpenAI(
            api_key=key,
            azure_endpoint=endpoint,
            api_version=os.getenv("AZURE_OPENAI_API_VERSION", "2024-06-01"),
        )
        resp = client.chat.completions.create(
            model=deployment or os.getenv("AZURE_OPENAI_DEPLOYMENT", "gpt-4o-mini"),
            messages=[
                {"role": "system", "content": SYSTEM},
                {"role": "user", "content": _user_prompt(alert, context)},
            ],
            temperature=0.2,
            max_tokens=200,
        )
        return (resp.choices[0].message.content or "").strip() or _fallback(alert)
    except Exception:
        return _fallback(alert)
