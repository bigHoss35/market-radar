# Market Radar web

This React/TypeScript/Vite client is the human-friendly presentation layer for
the fictional Rust vertical slice. The slate-and-chalk welcome has one
**Open workspace** action. Its styles are isolated in `src/splash.css`, with
capped heading size and a decorative lineage trace kept below the text.
Shared workspace colors are centralized in `src/styles.css`. The desktop
watchlist sits beside the chart and becomes a compact grid on narrow screens.
The header's **Glossary** opens config-driven definitions from
`src/config/glossary.json`: four categories, everyday search aliases, one
definition at a time, examples and reviewed reading links. "New to stocks?"
provides a short optional introduction without cluttering the initial view.
The workspace has three top-level choices: **Trading**, **Why?**, and
**System**. System is the doorway to Companies, Collection, Saved data,
Add test data, Models, and Settings. Collection owns session readiness and
market-data connection (Setup / Daily schedule / Saved evidence). Models uses
`TopicExplorer` for single-branch exploration. All tools use native
`DialogFrame` modality, Escape dismissal and opener focus restoration.
The minimal four-stock dashboard
can follow the spoofed full-day
feed's live edge or play, pause, step, and scrub the exact stored replay.
Selecting a stock reveals its company, security, listing, sector/industry,
quote, volume, session segment, semantic state, boundary explanation, evidence
window, feed coverage, and source/receipt timestamps one layer at a time. A
simulation-only strategy section starts closed and reveals summary numbers,
algorithm roles, risk decisions, rationales and end-of-day lineage on request.
The guided
replay then provides progressive disclosure: summary, evidence, source
arbitration, and audit internals. System's Saved data task explains CDC
progress and hot/warm/cold storage one layer at a time. Presentation labels,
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
`/v1/paper-lab` when the Rust service is available. Once connected, refresh
errors are shown as stale/error state and are not silently replaced with demo
values. The dashboard polls only the summary; replay and simulation refetch
only when their data version changes, and stale requests are cancelled. It
never labels spoofed prices as real or consolidated market coverage.

Runtime configuration editing is disabled by default on the Rust service. The
browser snapshot supports a session-only preview. The server-backed editor is
explicitly enabled above and accepts only a numeric loopback bind. Candidates
are parsed, run through replay/fusion semantic checks, compared with a base
fingerprint, impact-previewed, and written as immutable snapshots with a durable
audit before activation. Six policy families hot reload; ingestion/storage is
saved with a visible controlled-restart requirement. The advanced library
reveals only one family at a time. The editor never exposes credentials or
enables broker routing; hard cash-only, long-only and paper-only invariants are
not configurable.

## Validation

```sh
npm run typecheck
npm test
npm run build
npm run test:e2e
```

The browser suite includes desktop/mobile tool tours, overflow checks, keyboard
focus restoration, glossary search/back navigation, deep replay/model/connection
accessibility checks and reviewed visual baselines. Visual tours freeze the
fictional preview clock so stored timestamps are repeatable. Tests do not use
credentials, start a real observer or send orders.
