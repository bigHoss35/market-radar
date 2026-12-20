# Market Radar web

Seeker is the public-facing name of this React/TypeScript/Vite client. Internal
Market Radar identifiers remain unchanged. Brand copy is in
`src/config/brand.json`; the HTML fallback title matches it.

The calm welcome shows Seeker and one **Open workspace** action, without a tagline.
**Change the mood** offers Smoke, Opal and Ultraviolet through
`src/config/covers.json`. Shared palettes put neon beneath a calm, misted
surface. Mouse movement (frame-bounded, no permanent loop) or keyboard focus
reveals a sharp window; reduced motion disables pointer tracking and fades.
Selecting a mood applies it throughout the app and closes the picker. The same
picker is available in the workspace footer; it preserves route and inspection
state. Only its allowlisted ID persists under `market-radar.mood`. Migration
prefers a valid previous `market-radar.cover`, then maps legacy workspace moods:
ember → smoke, sea-glass → opal, plum → ultraviolet. Old keys are left untouched.
Blocked storage is harmless, and unknown IDs fall back to configured defaults.
All surfaces, semantic status colors, controls and fonts use shared CSS tokens;
`src/machinery.css` adds static, restrained illumination to revealed instruments,
never blur to text/data or decorative live activity. `src/components/Splash.tsx`
and `src/splash.css` own the welcome compositions and picker;
`src/exploration.css` owns progressive layouts.

**Look beneath** and Companies' **Explore the data model** enter the same
allowlisted `#explore/companies/map` route. `OntologyGraph` lazy-loads the named
OWL/SKOS projection in `src/config/ontology-map.json`. A small source-derived
excerpt in `ontology-preview.json` powers the welcome. This is a schema view,
not an individual-entity/claim graph. Domain/range edges are explicitly marked;
inheritance/taxonomy edges are dashed. No reasoner runs and unsupported/outside
links are counted rather than invented. Stable IRIs, local source paths and
source SHA-256 values are available per node. Rotation/tilt/zoom/reset work via
drag or buttons; the relationship list is a complete keyboard alternative to
the displayed graph. Search covers all exported terms. Neighborhoods reveal
ten at a time, capped at 50; selection history is session-local and bounded.

The existing pinned RDF toolchain runs `scripts/export-ontology-map.py` to emit
the full JSON, or `--preview` for the welcome excerpt. `--check` verifies both;
it is included in `scripts/validate-ontology.sh`. Files are parsed locally with
no imported-IRI fetches. Standard-library tests detect source fingerprint drift.

The header has **Stocks**, **Explore**, and the **Glossary** utility. Stocks
starts with a company picker—no charts or money figures. Selection reveals one
price chart, replay is the next layer, and **Read this moment** fixes playback
and reveals semantic state, identity and source evidence. The simulation is an
explicit whole-portfolio branch and is not fetched until opened. One visible
fictional-data/no-real-trades notice replaces repeated practice badges.

Explore follows the ordered layers in `src/config/exploration.json`:
Collection, Companies, Saved data, Models and Settings. Each overview shows one
invitation and previous/next links. Tools are inline pages under a shared back
trail. Saved data owns **Trace a result** (the fictional Aster evidence chain)
and **Add test data**. Allowlisted hash routes in `src/navigation.ts` support
browser history and reload; unknown paths recover to welcome without actions.

`DialogFrame` supports inline tool composition through its context. Only
Glossary and mood selection remain native dialogs with focus containment, Escape
and opener restoration. Glossary definitions live in
`src/config/glossary.json`, with aliases, examples and reviewed references.
"New to stocks?" offers an optional short introduction. Models uses
`TopicExplorer`; Connection separates Setup / Daily schedule / Saved evidence.
Deep data and audit disclosures retain their exact semantics and timestamps.

Presentation labels, questions and state language live in
`src/config/presentation.json`, a web projection of ontology UI metadata.
SHACL and the Rust runtime remain the validation authority.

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
accessibility checks and reviewed visual baselines. All three moods are tested
through the workspace tools, including persisted/migrated choices, keyboard
navigation and compact-window layouts. Unit tests check complete palette token
sets, text/status contrast and control-boundary contrast. Visual tours freeze the
fictional preview clock so stored timestamps are repeatable. Tests do not use
credentials, start a real observer or send orders.
