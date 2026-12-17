# Market Radar web

This React/TypeScript/Vite client is the human-friendly presentation layer for
the fictional Rust vertical slice. A showcase welcome page leads into a minimal
updating four-stock dashboard. The dashboard can follow the spoofed full-day
feed's live edge or play, pause, step, and scrub the exact stored replay.
Selecting a stock reveals its company, security, listing, sector/industry,
quote, volume, session segment, semantic state, boundary explanation, evidence
window, feed coverage, and source/receipt timestamps one layer at a time. A
simulation-only strategy card starts with four calm summary numbers and reveals
algorithm roles, risk decisions, rationales and end-of-day lineage on request.
The guided
replay then provides progressive disclosure: summary, evidence, source
arbitration, and audit internals. The Data flow view explains CDC progress and
hot/warm/cold storage one layer at a time. Presentation labels,
ordering, questions, state language, and field language live in
`src/config/presentation.json`, which is a web projection of the ontology UI
metadata. SHACL and the Rust runtime remain the validation authority.

## Local walkthrough

From the repository root:

```sh
scripts/v2.sh run
scripts/v2.sh serve --allow-config-edits true
```

In another terminal:

```sh
cd web
npm ci
npm run dev
```

Vite proxies `/v1` and `/health` to the loopback Rust service. If it is not
available, the UI falls back to a clearly labeled committed fictional snapshot.
The dashboard reads `/v1/market-dashboard`, `/v1/market-replay` and
`/v1/paper-lab` when the Rust service is available. It uses a clearly labeled browser preview only as a
fallback and never labels spoofed prices as real or consolidated market coverage.

Runtime configuration editing is disabled by default on the Rust service. The
browser snapshot supports a session-only preview. The server-backed editor is
explicitly enabled above and accepts only a numeric loopback bind. Candidates
are parsed, run through replay/fusion semantic checks, compared with a base
fingerprint, impact-previewed, and written to the bounded session audit before
activation. Changes take effect without restarting, but are deliberately
memory-only: restart restores the committed configuration. The editor never
exposes credentials, connectors, risk limits, or trading controls.

## Validation

```sh
npm run typecheck
npm test
npm run build
npm run test:e2e
```
