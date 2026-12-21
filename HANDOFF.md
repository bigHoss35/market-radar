# Market Radar handoff

## Current implementation

Market Radar 0.2 is a local, standard-library Python application for market research and Alpaca paper trading. It has:

- Config-driven scanning, scoring, SEC ingestion, fictional demo data and paper-risk thresholds in `config/*.yaml`.
- A Settings UI that writes validated local overrides under `.radar/config`.
- Immutable source observations, fetch receipts, derived claims and point-in-time replay in SQLite.
- Explicitly paper-only order routing. There is no live-trading endpoint, margin, shorting, options or autonomous execution.
- The preserved v0.2 regression suite remains runnable with
  `python3 -m unittest discover -s tests -v` from the repository root.

Read `AGENTS.md`, `README.md` and `SOURCE_PLAN.md` before changing the application.

The side-by-side v2 implementation now includes a dependency-free Rust
receipt-first intake/replay/simulation API, a supervised fictional CDC stream,
checkpoint-last crash recovery, explicit hot/warm/cold storage layouts,
OWL/SHACL change-capture contracts, and a polished React/TypeScript experience
with a showcase welcome page. A deterministic full-day source now feeds 540
fictional price, bid, ask, volume and status observations for four ontology-linked
companies into content-addressed, losslessly compressed global and per-entity
replay packs. The market UI can switch entities, play, pause, step, scrub, and
follow the live edge while exposing source and receipt times, semantic state
boundaries, config-validated transition outcomes and evidence lineage. Invalid
cross-state candidates remain visible while the prior accepted state is
retained. A simulation-only $100,000 strategy lab runs
momentum and mean-reversion proposals through volatility and cash/position risk
guards and produces a reproducible end-of-day review. The UI can also inspect automated source health and
store a reviewed observation, while raw bytes, receipts, change envelopes,
checkpoints, quality reports, semantic reports, quarantine markers, replay packs,
and canonical inbox records remain auditable. The public server is read-only. A dedicated
Rust secret boundary resolves projected files, redacts formatting and clears
memory; the committed Alpaca SIP deployment config is disabled and contains
references only. A separate loopback-only local ceremony stores one atomic
market-data pair in macOS Keychain without returning it to the API. No v2
broker or order execution capability exists.

The latest scalability pass added a central typed configuration registry for
all seven v2 policy families, immutable durable activation history, replay-pack
catalogs, fingerprint-keyed projection/dashboard/simulation caches, HTTP ETags,
a fixed worker pool with bounded backpressure, incremental CDC indexes, and a
once-per-UTC-day hot/warm/cold lifecycle that verifies cold bytes before warm
expiry. A standard-library load-audit harness writes machine-readable evidence
to `audits/generated/`. The local archive now implements an `ObjectStore` seam
for a later S3-compatible adapter. The React client polls only the data that can
actually change and surfaces live failures instead of silently replacing them
with fictional fallback data.

The real-data foundation is now operational. `crates/connectors` contains
provider-neutral security-master and market-message adapter boundaries. The local
admin UI's **Explore → Companies** task can refresh the reviewed SEC
`company_tickers_exchange.json` destination, using a transient operator contact
for the SEC User-Agent, then archive raw bytes and receipt before parsing. The
result is an immutable, fingerprinted snapshot of unverified issuer/name,
ticker and exchange claims; it is searchable and survives restart. A second
fixed-host helper retrieves Alpaca's read-only paper asset catalog with the
existing Keychain pair. The private service refreshes it automatically on a
bounded schedule; raw bytes and receipt precede parsing and every snapshot
version remains addressable in a durable history catalog. The public service
cannot refresh either source. A fingerprinted multi-source resolver maps an
immutable provider symbol to zero or one provisional Company → Security →
Listing → Symbol Assignment path. It chooses only snapshots known at the
cutoff, clusters by exact symbol and normalized venue, and arbitrates name,
type, venue, symbol, status, and tradability independently. The entity explorer
exposes agreements, conflicts, selected values, all source evidence, policy and
receipt lineage. It does not rewrite observations or declare the projection
true. The Alpaca market-data adapter decodes and validates
official trade, quote and trading-status frames with separate original
provider, normalized provider and receipt times. The private **Explore → Collection → Connection** flow
stores an atomic credential pair in macOS Keychain, launches a fixed-host
standard-library WebSocket helper over private pipes, supervises a bounded
watchlist, writes raw bytes and receipts before parsing, quarantines invalid
frames, emits nonfictional hot/warm CDC, and preserves every reconnect as a gap
marker. Reconnects now trigger capped fixed-host historical trade/quote
recovery; every page and provider denial is receipted before Rust adapter interpretation.
Once stopped, a human can explicitly publish the accepted observations to a
separate compressed external replay and inspect it with a playhead. No external
replay is canonical truth, and the public service cannot configure, start, or
publish it. No broker API or order capability exists.

The private service now also has a persisted always-on session recorder. The
strict policy in `config/v2-market-recorder.conf` begins with IEX and
SPY/AAPL/MSFT, observes reviewed NYSE core-session hours, holiday closures,
early closes and New York DST, and fails closed outside its calendar coverage.
It loads credentials only from Keychain at the session boundary, owns only the
observer it started, stops safely at close, seals the compressed external
replay, and writes an immutable end-of-day audit summary. The UI exposes a
pause/resume control and progressive schedule/audit details. Domain and server
timestamps now normalize to fixed-width microsecond UTC while raw provider
timestamp text is preserved. No order path was added.

Daily coordination is now explicit and restart-safe. The strict
`config/v2-daily-ingestion.conf` policy blocks automatic observation until the
durable Alpaca paper asset history contains a fresh, complete identity snapshot
for every watchlist symbol. The recorder checkpoints the exact snapshot ID and
microsecond receipt time for the session. Only after the end-of-day replay and
summary are sealed does the coordinator invoke the external ML data factory.
The handoff, materialization result, counts, immutable audit, and bounded retry
state survive restarts. The private `/v1/daily-ingestion` health projection and
the **Explore → Collection** UI exposes the three stages without exposing secrets. Automatic
model training, prediction-to-action conversion, broker routing, and orders
remain absent.

The private **Collection** console now turns that workflow into one quiet
session preflight. `config/v2-session-operations.conf` fixes zero unresolved-gap
and quarantine tolerances, a bounded Alpaca `test`/`FAKEPACA` rehearsal, and
all execution gates to false. The console distinguishes configured readiness
from observed stream proof, shows heartbeat/recovery, hot/warm/cold counts and
the seal-to-training-data handoff, and saves content-addressed microsecond UTC
preflight evidence under `audits/session-preflight/`. The fictional rehearsal
tests the Keychain/transport/receipt path only; it explicitly does not prove IEX
entitlement or live-market data quality. The route is loopback-private and no
credential value enters its response or audit.

The Collection entry is now a state-aware **Get ready** flow. Its initial view
contains one computed action only: open the paper-data connection, review
the first critical blocker, run the bounded fictional connection rehearsal,
return to an active observer, or save current readiness. Check rows, recovery,
storage, session handoff and preflight lineage remain hidden until **See
checks** is chosen. The UI never runs a connection test merely by opening the
panel.

The owner selected **Seeker** as the product name. The public-facing wordmarks
and browser title use it; repository, service, storage and ontology identifiers
remain Market Radar to preserve compatibility. The name is a working brand,
not a claim of trademark or domain availability. Brand copy lives in
`web/src/config/brand.json`.

The owner wants a calm, curious beginner surface with serious data engineering
underneath, not a finance terminal. The welcome shows **Seeker** and one
**Open workspace** action, without a tagline. **Change the mood** previews
three misted-glass palettes: Smoke (default), Opal and Ultraviolet. The
config-driven choice in `web/src/config/covers.json` applies immediately and
closes the picker. Neon light sits beneath a quiet surface; mouse exploration
or keyboard focus reveals a sharp window into the source-projection illustration.
There is no perpetual animation, fake telemetry or live-data implication.
**Look beneath** opens the same ontology map owned by **Explore → Companies →
Explore the data model**. The same palette now follows throughout Stocks,
replay, simulation, exploration, collection/connection, companies, storage,
models, settings, trace, glossary and the ontology inspector. The former two
appearance pickers are one shared mood picker, also in the workspace footer.
Only an allowlisted ID is written to `market-radar.mood`; no data or credentials.
Migration prefers a valid previous cover, then maps the legacy workspace mood.
Old preference keys remain untouched; unknown IDs and blocked storage fall back
safely. `web/src/config/covers.json` owns all palettes, semantic colors and fonts.
Welcome composition lives in `web/src/splash.css`, progressive layout in
`web/src/exploration.css`, and the shared quiet-surface/revealed-instrument
treatment in `web/src/machinery.css`. Subtle static color, hairlines and serif
headings connect the pages; text/data are never blurred. No perpetual workspace
animation or invented machine activity. Units and warning meanings are unchanged.

The next design-only pass lives in `web/src/workspace-design.css`: Explore
thresholds reuse the actual schema excerpt as a faint static aperture, and tool
headers/path menus share serif typography, numbered rows and warm/cool hairline
accents. This workspace pass left the then-approved welcome and interactive
ontology behavior unchanged.
`TopicExplorer` now supports nested unique heading IDs, optional hints and
explicit links to existing tool owners, retaining focus on return. Companies
uses `CompanyResults` instead of a long accordion list: six returned claims
initially, one open record, and a bounded Show more action. The batch is in
`web/src/config/workspace-design.json`; it does not fetch or imply full catalog
pagination. New result identities reset the visual window. Saved data keeps
its fictional source/status visible and reveals storage layers, collection
progress and checkpoint/format evidence separately. Trace/Add test data remain
owned there, including a fallback when health fails. No backend, data, policy,
secret, recorder or v0.2 changes. Validation: 98 Python, 44 frontend unit and
41 browser tests, plus production build; desktop/mobile snapshots cover the
new paths, keyboard restoration, accessibility and absence of write requests.

The welcome subsequently gained a separate fictional source-to-projection
teaching scene (`ClaimFlowSculpture`, `claim-illustration.css` and
`web/src/config/claim-illustration.json`). Neutral hollow vessels represent
stable entity identity; three colored, shape-coded sources submit different
company-name claims. Explicit steps reveal the configured source priority,
then carry the selected value into the node while retaining all source claims.
The graph is the system's source of truth as a policy-governed projection—not
a claim that an external statement is objectively verified. This illustration
is not a runtime graph, SHACL run, or second resolver; it performs no API writes.
It is labeled fictional/not live. No automatic motion: only finite paths on
an explicit step, disabled by reduced motion. The existing mist reveal and
Look beneath link remain, leading to the real OWL/SKOS schema map. Source
colors/priority, provenance retention, stable vessel identity, keyboard focus,
finite motion and three-palette desktop/mobile views have regression coverage.
Validation: 98 Python, 46 frontend unit, 48 browser tests and production build.
No backend, trading, recorder, credential, ontology-source or v0.2 changes.

The ontology explorer is a read-only, true perspective-projected 3D view of
477 named OWL classes/SKOS concepts and 623 links exported from 16 local source
files. It starts at Company, reveals ten neighbors at a time (hard cap 50),
supports drag rotation, keyboard rotation/tilt/zoom/reset, concept search, a
back trail, and progressive stable-IRI/source-fingerprint inspection. It is
explicitly a **schema map**, not a runtime entity/claim graph. Domain/range
links do not assert relationships between individual companies. No reasoner
runs; anonymous expressions and outside terms remain in source (90 omitted
links). `scripts/export-ontology-map.py` uses the existing pinned RDF toolchain;
`scripts/validate-ontology.sh` now also checks exact regeneration. Standard-library
tests detect source drift. The full map is lazy-loaded; exploration thresholds
use a bounded excerpt from that same projection. The splash uses the separate,
labeled source-projection illustration. No new dependency or backend route.

The map now has an optional **Follow the evidence** path, without changing
navigation or the approved appearance. Six config-driven steps select real
OWL terms for identity, claims, quality checks, field projections, CDC and
point-in-time feature rows. They reveal one explanation at a time, with the
technical definition behind an extra click. Links use existing tool owners;
the observation/disagreement/audit examples are explicitly fictional. The path
is not an asserted entity graph or a lineage join across the separate demo and
external datasets. SHACL checks conformance, the field policy projects a view,
and predictions remain derived claims. No reasoner, new backend endpoint,
training or execution behavior was added.

Companies now provides a read-only **Our current view** field inspector after
an exact-symbol resolution. A field opens its selected value, then all returned
claims, then exact receipt/source lineage or the field-specific priority rule.
Disagreement and missing values remain explicit. Only matching claim/receipt/
snapshot IDs join source provenance, and the UI does not re-arbitrate results.
Starting a new search clears the old resolution. The presentation contracts
are `web/src/config/evidence-path.json` and `identity-fields.json`; bounded
browser checks cover all steps, existing destinations, keyboard focus, three
palettes, desktop/mobile widths and no write requests. Unit checks include
unknown/ambiguous identities, retained conflicting claims and exact
microsecond timestamp display. The v0.2 reference remains untouched.

The workspace has **Stocks** and **Explore**, with a separate Glossary utility.
Stocks starts with company names only. Choosing a company opens one price
chart; **Replay this day** reveals the playhead; **Read this moment** reveals
semantic state, identity and source evidence without the chart. Inspection
stops playback and fixes the selected moment. **Explore a simulation** is a
deliberate whole-portfolio branch, explicitly not a single-company result.
A single fictional-data/no-real-trades notice replaces repeated practice badges.

The System dropdown and standalone Why? page are gone. Explore follows five
config-driven layers (Collection, Companies, Saved data, Models, Settings),
one overview at a time, with an explicit open action and previous/next links.
Tools render as ordinary pages with a back trail, not stacked modals. Saved
data owns **Trace a result** and **Add test data**. The trace is explicitly a
fictional Aster example; its timeline and technical fingerprints remain opt-in.
Allowlisted hash routes support browser Back/Forward and reload. The skip link
focuses main content without changing the route.

Glossary retains 30 config-driven plain-English definitions, search aliases,
examples and reviewed reading links. Models uses one-topic exploration;
Connection separates Setup, Daily schedule and Saved evidence. Only Glossary
and mood selection use native modal focus containment, Escape and opener
restoration. Desktop/mobile browser tours cover navigation, themes, keyboard
access, contrast, overflow, nested tools and visual baselines. No recorder,
broker, credential, model-training or v0.2 reference behavior changed.

The private local stack is also packaged as a macOS user LaunchAgent. A release
Rust binary serves the built React UI and API on the single loopback origin
`127.0.0.1:4173`, starts after login, and is restarted by launchd after an
unexpected exit. Installation performs a live health check. Runtime logs are
kept under ignored, owner-only `.radar/logs`; the plist, process arguments and
logs contain no secret values. Browser mutations require a loopback Host and
Origin, while security headers constrain the static UI. The service preserves
archives, audits and Keychain data when uninstalled and still has no order path.

The first prediction framework is now implemented under `ml/`. It builds a
point-in-time-safe pooled dataset for four fictional securities, separates
future labels by their maturity timestamps, purges label overlap at
chronological boundaries, runs a bounded expanding walk-forward ridge search,
and evaluates the chosen challenger once on a sealed holdout against a
zero-change baseline. Immutable dataset/model/report artifacts carry code,
configuration, input and model fingerprints. The OWL/SHACL model now covers
feature and label definitions, training examples, split membership, model
scope, autotuning runs, model cards and experimental predictions. The Rust API
serves the committed report read-only at `/v1/ml-lab`; the UI exposes it through
a progressive **Models** workspace. It is fictional, has no automatic promotion,
recommendation or prediction-to-action path, and cannot route orders.

A private external training-data factory now bridges sealed Alpaca market-data
replay to that research contract. The strict
`config/v2-ml-data-factory.conf` policy permits only sealed replay, as-of
identity resolution and private-local redistribution. The Rust materializer
deduplicates global replay partitions, reconstructs knowledge-time points,
retains counts for every quality/identity exclusion, and writes compressed
feature and label artifacts into separate UTC-date/security/version
partitions. Manifests fingerprint source packs, rows, config, identity policy
and stored bytes. The Prediction Lab exposes readiness and a single build
button; it cannot start model training or route an order.

## Agreed next direction

The owner requested an expanded audit suite for data quality, semantic
transitions, metadata-based cohort selection and rapid reproducible model reruns,
then explicitly deferred that work to finish the UI first. No new audit or
cohort engine was added in the presentation pass.

Preserve version 0.2 as a working reference and continue version 2 side by side.
The initial ontology, guided interface, full fictional market session, semantic
intraday state projection, local strategy lab, identity-first daily recording,
and post-seal training-data materialization are now implemented. Keep the next
work focused on prospective operation across enough real paper-market sessions,
exercising entitlement-aware recovery with the owner's account, receipt-first
calendar refresh, authenticated GitOps config promotion, an
S3-compatible `ObjectStore` adapter, remaining
manifest/event/projection store interfaces, real-data point-in-time dataset
evaluation over sufficiently deep materializations, drift monitoring and model
registry promotion workflow;
do not add GraphRAG before the
validated graph and natural-language query allowlist are ready.

Use these layers deliberately:

1. OWL 2 DL for domain meaning, class relationships and safe inference.
2. SHACL Core for operational data constraints and later form/UI generation.
3. PROV-O for source, activity, agent and derivation lineage.
4. SKOS for controlled concepts such as catalyst and risk categories.
5. SPARQL competency queries as executable acceptance criteria.
6. GraphRAG only after the validated graph exists. LLM extractions begin as candidate or unverified claims and never become trusted facts automatically.

Initial domain areas:

- Issuer, Security, Listing, MarketVenue and Identifier.
- Source, SourceDocument, Filing, NewsArticle and DocumentChunk.
- Trade, Quote, Volume and FinancialFact observations.
- Corporate, Filing, Financing, Earnings and Regulatory events.
- Reported, Derived, Classification, ResearchPriority and Unverified claims.
- Investigation, Hypothesis, ResearchNote and Decision.
- PaperOrderIntent, PaperOrder, PaperFill and PaperPosition.
- IngestionActivity, ComputationActivity, Agent and ConfigurationSnapshot.

Important relationships include `issues`, `hasListing`, `observes`, `obtainedFrom`, `supportedBy`, `contradictedBy`, `affects`, `mentions`, `investigates`, `basedOn` and `wasGeneratedBy`.

Every observation and claim must preserve occurrence time, publication time, first-seen time, retrieval activity, source links and computation/configuration lineage. Actual observations must remain distinct from derived claims.

## First ontology deliverable

Create these side-by-side with the existing application:

- `ontology/docs/competency-questions.md`
- `ontology/market-radar-core.ttl`
- `ontology/market-radar-shapes.ttl`
- `ontology/market-radar-ui.ttl`
- `ontology/examples/fictional-demo.trig`
- `ontology/queries/*.rq`
- `ontology/README.md` with a guided Protégé walkthrough

Begin with competency questions, then review the conceptual model before committing to storage technology or GraphRAG libraries. Use only fictional example data.

## Suggested opening message on the new computer

> Read AGENTS.md, HANDOFF.md, README.md and SOURCE_PLAN.md. Preserve the existing v0.2 application. Start the ontology-first v2 design by drafting competency questions and an OWL/SHACL conceptual model using fictional examples. Explain OWL, SHACL, PROV-O, SKOS and SPARQL as we use them. Do not add GraphRAG or migrate the UI until the model is reviewed. Run the existing tests before and after any changes.
