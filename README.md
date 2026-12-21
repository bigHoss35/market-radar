# Market Radar

Market Radar is an ontology-first, replayable market-intelligence research
system. The repository contains two deliberately separate implementations:

- **v0.2 reference:** the working standard-library Python application preserved
  by the immutable `v0.2` Git tag.
- **v2 vertical slice:** a dependency-free Rust workspace that proves fictional
  automated CDC, receipt-first intake, durable source checkpoints, hot/warm/cold
  storage layouts, data-quality quarantine, semantic event deduplication,
  policy-driven field fusion, config-validated state transitions with retained
  rejected candidates, replay, simulation,
  explanations, restore, and audit bundles, with a React/TypeScript guided UI.
The current UI also includes a deterministic full-day fictional market lab for
four ontology-linked companies. Its play/pause/step/scrub playhead reads
compressed archive-backed price, quote, volume and halt observations, derives
config-driven intraday semantic states with lineage, and presents a cash-only
strategy simulation and end-of-day review through progressive drill-down.

On macOS, the reviewed local installation runs the built UI, private API and
observation-only session recorder as one user LaunchAgent at
`http://127.0.0.1:4173/`. It starts after login, restarts after a crash, remains
strictly loopback-only, and reads Alpaca market-data credentials from Keychain
only when the recorder needs them. The LaunchAgent and its logs contain no
credentials. It does not add an order or broker-execution path.

The **Explore → Companies** explorer operationalizes the security-master ontology. It
keeps legal entity, security, listing and time-bounded symbol assignment as
separate identities. A local editable service can fetch the SEC's public
company/ticker/exchange association file from one fixed destination after the
operator supplies the fair-access contact requested by SEC. The contact is used
for that request only and is not stored. Raw response bytes and a receipt are
durable before strict parsing; invalid payloads are quarantined; exact semantic
duplicates collapse into a fingerprinted snapshot. SEC explicitly does not
guarantee that file's accuracy or scope, so every row remains an unverified
provider claim rather than becoming canonical truth.

The same private service retrieves Alpaca's read-only paper asset catalog from
the fixed `/v2/assets` destination with the existing Keychain pair. It refreshes
on a bounded 24-hour schedule, retries safely, and has no account, position,
broker, or order path. Stable Alpaca asset ID, asset class, name, symbol, venue,
status, and platform tradability are archived as a second set of immutable
provider claims. Every provider version remains in a durable history catalog,
so a replay cutoff selects the newest snapshot actually received by that time
and cannot see later corrections.

A fingerprinted identity-resolution policy now projects a ticker observation
through Company → Security → Listing → time-bounded Symbol Assignment. Claims
join only on exact symbol plus normalized venue. Company name, security type,
venue, symbol, status, and tradability are arbitrated independently with
explicit provider priority. Agreement, single-source support, conflicts, and
every non-selected value remain visible with claim, receipt, snapshot, and
policy lineage. The resolver is exact, knowledge-time safe, and deliberately
fail-closed: one identity cluster is `resolved-provisional`, multiple clusters
are `ambiguous`, no match is `unresolved`, and only future snapshots yields
`not-known-at-cutoff`. The entity explorer reveals the result one layer at a time;
it never rewrites an observation or promotes the projection to objective truth.
The reviewed behavior is configured in `config/v2-identity-resolution.conf`.

All committed demonstrations are fictional. Research priority, fused fields,
semantic states, and simulations are derived research artifacts—not verified
facts, profit forecasts, recommendations, or authorization to trade. The v2
slice has no broker adapter or order execution capability.

## Run the Rust v2 fictional slice

Rust 1.100.1 is pinned in `rust-toolchain.toml`. On macOS, the repository helper
uses Cargo from the shell or the Homebrew `rustup` location:

```sh
scripts/v2.sh run
scripts/v2.sh verify
scripts/v2.sh serve
```

Generated immutable objects go under ignored `archives/generated/`; audit
bundles go under ignored `audits/generated/`. The read-only API defaults to
`http://127.0.0.1:8787` and exposes health, manifest, state, explanation,
field-fusion, market replay, dashboard, simulation-only paper lab, fingerprinted
prediction-lab report, and active-config metadata over fictional data.

The runtime uses a fixed HTTP worker pool with a bounded queue. Fingerprinted
entity projections, dashboard responses and paper reports are cached, and JSON
responses carry ETags so unchanged browser polls can be revalidated without
retransmitting the body.

## Open the guided v2 UI

Node.js 24+ is required for the frontend toolchain. Run the fictional slice and
its API, then start the web client in a second terminal:

```sh
scripts/v2.sh run
scripts/v2.sh serve
```

```sh
scripts/web.sh dev
```

Open [Seeker](http://127.0.0.1:4173). Seeker is the product name; the
repository, runtime and storage identifiers remain Market Radar for compatibility.
The welcome shows **Seeker** and one **Open workspace** action, without a tagline.
**Change the mood** previews Smoke, Opal and Ultraviolet: quiet glass with
restrained neon beneath it. One choice follows through the welcome, stocks,
replay, exploration, tools and glossary. Selecting one applies it immediately.
Palettes, semantic colors, fonts and reveal radius are configured in
`web/src/config/covers.json`. The browser stores only the selected mood ID;
previous cover choices migrate without losing the approved welcome palette.
The workspace remains sparse, with sharp data and a restrained glow around
revealed instruments. There is no decorative moving telemetry.

The welcome now illustrates the graph as the system's policy-projected source
of truth. Hollow vessels represent stable entity containers; three fictional
sources have distinct colors and shapes. **Follow a claim** reveals a field
priority, and **See the projection** carries the selected value into the node
while retaining the other claims as evidence. This is a labeled teaching scene,
not live ingestion, an actual instance graph, a SHACL execution or a browser
resolver. Its source examples and priority live in
`web/src/config/claim-illustration.json`; theme colors remain in `covers.json`.
Motion is finite and user-triggered, with immediate static steps for reduced
motion. **Look beneath** still opens the actual OWL/SKOS schema map.

Explore's quiet threshold now carries a faint, static excerpt of the actual
ontology beneath the surface. Deeper tools share numbered serif paths and
warm/cool hairline accents. Companies reveals one claim record at a time;
`web/src/config/workspace-design.json` sets the initial six-row reveal batch.
**Show more companies** reveals more of the already returned results, not the
whole provider catalog; search narrows that catalog. Saved data opens storage,
progress or checkpoint evidence separately, with keyboard focus restored when
returning. This is presentation only: ingestion and resolution remain unchanged.

**Look beneath** opens a rotatable 3D ontology map, also available from
**Explore → Companies → Explore the data model**. Start with one concept,
follow its connections, search, rotate/zoom, and reveal its stable IRI and
source fingerprint. It shows actual named OWL classes and SKOS concepts—not
live company records. Domain/range links describe the schema, not factual
relationships between individual entities. This bounded projection omits
anonymous expressions and outside terms; it does not run a reasoner. The
export is checked against the local Turtle files during ontology validation.

**Follow the evidence** adds an optional six-step path inside that same map:
shared identity → source claims → checks → projected values → preserved changes
→ model inputs. Each step selects an existing OWL definition; the sequence is
presentation guidance, not an invented RDF edge or an asserted runtime lineage.
Technical explanations and the definition inspector stay opt-in. The steps,
copy and concept IRIs live in `web/src/config/evidence-path.json`. Inspection
links open the existing Companies, Collection, fictional trace or Models owner;
they do not collect, train, change policy or execute trades. SHACL conformance is
explicitly distinct from truth, and CDC requires point-in-time feature/label
materialization before it can serve model training.

Within Companies, an exact-symbol search reveals **Our current view**. Choose
one projected field, compare its retained source claims, then inspect a receipt
or that field's selection rule. This is a read-only view of the server's
resolution—not a second browser resolver. Exact timestamps, complete claim,
receipt, snapshot, resolution and policy identifiers remain available. Source
URLs are joined only on matching provenance identifiers; missing information is
labeled, never filled from a different claim. Unresolved and ambiguous
identities do not receive a fabricated field projection. Field labels and
policy mappings live in `web/src/config/identity-fields.json`.

**Stocks** starts with company names, not a dashboard of numbers. Choose a
company for its price chart, **Replay this day** for the playhead, then
**Read this moment** for semantic state and source evidence. Simulation is a
separate, explicitly whole-portfolio branch. Fictional data is labeled once
on the trading surface; no real orders are possible.

**Explore** follows Collection, Companies, Saved data, Models and Settings,
one layer at a time. Tools open as pages with a clear way back. Saved data owns
the fictional **Trace a result** example and **Add test data**. Allowlisted hash
routes preserve browser Back/Forward and reload; no navigation runs an external
action. If the Rust API is unavailable, the UI uses a labeled fictional preview.

**Glossary** offers 30 searchable plain-English definitions, examples and
selected Investor.gov references. Models reveals one topic at a time;
Connection separates setup, scheduling and saved evidence. Glossary and
mood selection are keyboard-contained native dialogs. Technical evidence,
microsecond timestamps, source distinctions and configuration lineage remain
available underneath; this presentation pass changes no trading permissions.

For a durable local installation, `scripts/macos-service.sh install` builds a
release binary and production web bundle, installs a per-user LaunchAgent, and
verifies the health endpoint. The Rust service serves the production UI and API
from the same loopback origin, so Node/Vite is not part of the always-on runtime.
Use `scripts/macos-service.sh status` to inspect it and
`scripts/macos-service.sh uninstall` to stop and remove the LaunchAgent without
deleting archives, audits, configuration history, Keychain credentials or any
other local data.

The **Explore → Saved data → Add test data** flow exercises the actual receipt-first Rust intake path
without terminal work. It currently accepts only clearly labeled fictional
observations from non-resolving sources. The server timestamps the receipt,
stores raw bytes before parsing, runs bounded data-quality and semantic checks,
quarantines failures, records semantic duplicates, and writes accepted records
to a UTC-partitioned intake inbox. The sealed replay remains unchanged until a
future explicit review-and-publish step.

The public-safe server is read-only. For a local, fictional development session
only, configuration editing can be enabled explicitly:

```sh
scripts/v2.sh serve --allow-config-edits true
```

Editable mode is restricted to a numeric loopback bind. Every candidate is
parsed and exercised against the full fictional event tape, activation requires
the reviewed base fingerprint, and the UI exposes one configuration family at a
time. Source arbitration, runtime capacity, evidence states, market states,
strategy rules and paper-simulation limits hot reload. Ingestion/storage policy
is saved with an explicit controlled-restart marker. Every activation creates an
immutable, fingerprinted snapshot and durable audit entry under the ignored
local archive. Public deployments remain read-only; authenticated GitOps
promotion is still required before remote administration.

The always-on target separates a public read-only showcase from a private
ingestion/admin plane. Connector configuration stores only projected-file
secret references; secret values stay in the deployment secret manager and are
never returned by the API, committed, logged, or stored in the archive. See
[the secret boundary](docs/architecture/always-on-secrets.md). The private local
admin UI can also keep one atomic Alpaca market-data key pair in macOS Keychain;
the values are cleared from the form immediately and passed to a fixed-host
transport over private pipes. Public services cannot configure or start it.
This does not add broker or order-execution capability.

`crates/connectors` also defines the provider-neutral live-market adapter
boundary. Its Alpaca implementation validates documented stock trade, quote and
trading-status WebSocket messages, preserving the original nanosecond provider
timestamp, normalized microsecond UTC time, microsecond server receipt time, feed,
exchange/tape context, provider message identity and raw-frame fingerprint. A
bounded, supervised private transport is now available from the UI's **Live
data** dialog. It supports 1-30 explicit symbols on IEX, SIP, delayed SIP, or
Alpaca's FAKEPACA test stream. Raw frames and receipts are durable before
validation; accepted observations enter nonfictional hot/warm CDC, failures are
quarantined, and reconnects emit visible gap markers. The adapter cannot submit
orders. After a disconnect, a second fixed-host helper performs bounded
historical trade-and-quote recovery for at most five configured symbols and
records every response page before adapter parsing. Authentication, entitlement
and rate-limit responses remain quality evidence and leave the gap visibly
unresolved; page or symbol caps produce a partial status. After the observer is
stopped, the UI can explicitly seal accepted external observations into a
separate `warm/replay-external` namespace and open a compressed replay
playhead. Live and historical deliveries are semantically deduplicated while
retaining every receipt. They never replace the fictional teaching replay or
become canonical truth. External replay publication and reading remain private
until a redistribution policy is approved. Actual provider behavior still
requires the owner's credentials and entitlement and was not exercised by the
committed test suite.

The private service also runs a restart-safe, observation-only market-session
recorder from `config/v2-market-recorder.conf`. Its initial IEX universe is
SPY, AAPL and MSFT. It starts and stops the existing observer at reviewed NYSE
core-session boundaries, accounts for configured holidays, early closes and
New York daylight time, and fails closed beyond its explicit calendar coverage.
At close it seals the accepted observations into the existing compressed
external replay and writes an immutable end-of-day session summary under
`audits/market-sessions`. Runtime edits are fingerprinted and persisted in the
private archive; the UI offers a simple pause/resume control with schedule and
audit details behind a drill-down. All normalized timestamps use a fixed six
fractional digits. Higher-precision provider text remains preserved separately,
so the system never invents source precision. The recorder cannot place orders.

Reference-data automation runs beside, not inside, the market observer. The
Alpaca asset helper accepts credentials only through a private length-prefixed
pipe and can reach only the paper Trading API asset path. Rust stores the exact
bytes and receipt before parsing and publishes a snapshot only after bounded
structural and semantic checks pass. The current projection is UI-friendly;
immutable snapshots remain training/replay evidence and are never overwritten.

The first automated connector is intentionally a local, non-resolving fictional
stream. `archives/fixtures/fictional-stream/intraday-session.mrscenario` defines
a seeded 09:30–16:00 ET winter session in UTC for four fictional instruments.
The generator emits 540 price, bid, ask, interval-volume and source-status
observations, including a configured two-window halt. It polls under a bounded
supervisor, rejects cursor gaps, stores raw
bytes and receipts before parsing, emits stable semantic change envelopes, and
commits its durable source checkpoint last. Warm objects are the canonical
replay source, hot objects are current read projections, and cold is an
immutable archive target governed by explicit age thresholds in
`config/v2-ingestion.conf`. Change envelopes use `mrcdc-v1`; the warm UI replay
projection is a content-addressed event tape compressed with the bounded,
dependency-free `mrlzss-v1` milestone codec and verified by SHA-256 sidecars.
Replay projections are additionally partitioned by UTC knowledge date, entity
and data type, while a global pack remains available for whole-session restore.
The supervisor keeps an incremental change/event index instead of rescanning the
archive every poll, slows its polling cadence after it catches up, and runs the
storage lifecycle once per UTC day. Hot data can expire independently; warm data
is copied and byte-verified in cold storage before it can be removed, and each
lifecycle run emits an immutable JSON audit. A catalog beside every replay
projection makes the latest pack an indexed lookup rather than a directory scan.
This internal pack format does not claim Parquet, Zstandard, browser-native
compression, S3, or a real market connection. The dashboard labels the source
as a spoofed fictional feed until an Alpaca paper market-data adapter is enabled.

The Rust simulation crate now has a separate deterministic fake-cash engine for
config-driven automatic strategy evaluation. `config/v2-strategy-lab.conf`
coordinates transparent momentum and mean-reversion proposals, a volatility
veto and a do-nothing baseline. It uses integer money, explicit
order/position/action caps, modeled quote-touch fills and transaction costs,
records accepted and rejected proposals, closes positions under policy, and
produces end-of-day profit/loss, return, drawdown, and do-nothing comparison.
`config/v2-paper-simulation.conf` cannot enable margin, shorting, options, or
broker routing. The engine is local simulation only and has no broker adapter.

`config/v2-market-states.conf` defines the lookback and boundaries for rising,
falling, downward-slide, volatile-range, range-bound and halt states, plus
abnormal-volume and thin-liquidity conditions. Its directed transition graph is
also config data: self-transitions are implicit, listed cross-state changes are
accepted, and an unlisted candidate is retained for audit while the last valid
state remains active. Every replay point returns the previous, candidate and
accepted state, transition outcome, input event IDs, measured basis points,
explanation and policy fingerprint. These labels describe the fictional
evidence window; they are not market truth, a forecast or a recommendation.

The first machine-learning framework is a deliberately small, standard-library
Python research baseline under `ml/`. It creates point-in-time feature rows and
future labels from four fictional securities, preserves microsecond knowledge
and label-maturity timestamps, and applies a purged chronological
train/validation/holdout split with random shuffling disabled. A pooled ridge
model is tuned only across a bounded configuration list using expanding
walk-forward folds and a capped worker pool. The selected challenger is then
evaluated once against the sealed holdout and a zero-change baseline. Dataset,
input, code, configuration, model, report and prediction lineage are
fingerprinted in immutable artifacts under
`ml/baselines/fictional-intraday-v1/`.

The UI's **Models** workspace explains the pooled-model choice, anti-leakage
controls, bounded autotuning, baseline comparison and one traceable prediction
through progressive drill-down. Every result is labeled fictional and
experimental. Security-specific models are disabled until a reviewed gate has
enough mature rows, measured walk-forward improvement, quality and drift
passes, and human approval. Prediction-to-action, automatic promotion and
broker routing are explicitly false; this framework cannot submit either paper
or live orders. See [the ML framework guide](ml/README.md) and
`audits/policies/ml-controls.md`.

The same panel now has a private **sealed external observations** drill-down.
Its Rust training-data factory reads verified external replay packs only after
they are sealed, reconstructs points in knowledge-time order, and resolves each
symbol against only the security-master snapshots already known at that point.
Unresolved, ambiguous, future-known, incomplete, crossed, and over-wide records
remain counted but excluded. Once a listing has enough complete history, the
factory writes losslessly compressed feature partitions by UTC knowledge date,
security, feature-set version and label-definition version; labels are written
separately by maturity date. Every product carries input, dataset, config,
identity-policy, content and storage fingerprints. The artifacts remain ignored
private-local data. Building them does not train, promote or execute anything.

The automatic daily workflow is now identity-first. The strict
`config/v2-daily-ingestion.conf` coordinator requires a fresh, complete Alpaca
paper asset snapshot for every configured symbol before the session recorder
can observe data. Each active session checkpoints the exact snapshot ID and
microsecond receipt time it used. At close, the recorder seals the replay and
audit summary before the coordinator creates the point-in-time training-data
product. Session handoff, completion, exclusions, fingerprints and bounded
retry state survive restarts under the private archive. **Explore → Collection → Connection**
reveals these three stages one at a time. This workflow cannot train or promote
a model, convert a prediction into an action, route to a broker, or place an
order.

The private **Collection** panel provides a one-click, immutable session
preflight for that workflow. It checks Keychain configuration without reading
secret values into the response, identity freshness, scheduler/calendar
coverage, bounded gap recovery, archive tiers, observed heartbeat evidence and
the seal-to-training-data handoff. A separate safe rehearsal uses Alpaca's
fictional `test`/`FAKEPACA` stream to exercise authentication, WebSocket and
receipt storage; it does not prove IEX entitlement or real-market data quality.
Each saved preflight is content addressed under `audits/session-preflight/`
with microsecond UTC evaluation time and config/identity lineage. The public
service cannot read or run it, and every model/action/broker/order gate remains
false.

Collection opens on **Get ready** with one state-aware action. It
routes to paper-market setup, the first critical blocker, the bounded fictional
connection rehearsal, the active observer, or an immutable readiness record as
appropriate. Detailed checks and audit evidence appear only after **See
checks**; opening the panel never starts the observer or transmits a credential.

Validation:

```sh
python3 -m unittest discover -s tests -v
scripts/validate-ontology.sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets
cargo test --locked --workspace
scripts/web.sh check
scripts/web.sh e2e
scripts/test-v2-deep.sh
python3 scripts/load-audit.py
```

See [the v2 architecture program](docs/architecture/README.md) and
[vertical-slice guide](docs/architecture/rust-vertical-slice.md).

## Start the Python v0.2 reference (Mac)
1. Unzip this folder into `~/Projects/market_radar`.
2. Double-click **Launch Market Radar.command**. If macOS blocks the downloaded script, open Terminal, type `cd ~/Projects/market_radar` then `python3 -m market_radar`. Python 3.10+ is required; no pip packages.
3. Your browser opens http://127.0.0.1:8765. The terminal must remain open. Ctrl-C stops the server.
If the location is different, open the folder in Terminal and run `python3 -m market_radar`. For another port: `python3 -m market_radar --port 8766`.
## First launch
- Demo mode is explicitly fictional, not historical or live data. No credentials required.
- Create a separate Alpaca **paper account** at https://app.alpaca.markets/ and generate its paper API keys. In the app click Connect Alpaca paper, enter only paper keys locally, then choose IEX (limited free coverage) or a feed to which you subscribe. Do not paste credentials into ChatGPT or store them in Git.
- Connect validates against the fixed paper account URL before activating. Keys are kept in process memory, cleared on disconnect, not persisted to SQLite, and must be entered again after restart. Optional environment variables APCA_API_KEY_ID, APCA_API_SECRET_KEY and RADAR_FEED are also supported.
- Scan the watchlist (up to 50 symbols). Optional top gainers may require feed entitlements. The scanner warns if market movers or news are unavailable and does not silently substitute demo data for failed real scans.
- Select a ticker for observed price/quote timestamps, volume, flags and headline source links. Add notes and review persisted evidence in the journal.
- Automatic refresh is opt-in and works while the browser tab is open; its interval defaults to 60 seconds and is configurable. Background browser throttling can slow it. No external daemon or always-on service.
## Paper desk
This is an explicitly approved **paper-order** interface, not an autonomous strategy and not real trading. Only regular-session, whole-share, US-equity limit orders are supported. Default buy safeguards are $100 ticket, $150 per symbol, $500 account exposure, no buys against delayed/stale quotes, $2 minimum reported trade and 1% maximum observed spread. Settings may tighten these values but validation prevents exceeding those reviewed ceilings. Sell only shares held. No short positions, margin, options or real-money endpoint. Open orders block further orders; cancel them directly in Alpaca if necessary. Broker limits and entitlement errors may reject requests. Paper fills do not model all realistic execution effects.
Submitting an order requires typing PAPER and approving a separate confirmation. If an order request is not confirmed, check Alpaca's paper dashboard before trying again. The program records intent before submitting and does not automatically retry. Risk caps cannot control orders placed elsewhere in Alpaca. Use a dedicated paper account.
## Data
SQLite file: `.radar/radar.sqlite3` (local, ignored by Git). Live-provider scans, notes and order attempts/results are saved. Demo scans are never stored as market observations. Research priority is a simple transparent heuristic, not a calibrated predictor or a recommendation. Day price change may reflect splits or stale data; headline tagging is keyword-based, not factual verification. The volume metric compares cumulative daily volume with prior full-session volume, not time-adjusted RVOL. Initial scanner is watchlist plus provider's top gainers, not a comprehensive real-time premarket detection system.

Source observations are stored separately from derived investigation-priority claims. Observations retain occurrence/publication time when available, first-seen time, every fetch receipt, source and link. Their rows and the derived claims are immutable at the SQLite layer. The Decision journal has a point-in-time replay that returns only evidence first seen and claims computed by the selected cutoff. Market observations currently use ticker identity; SEC observations use stable CIK identity. Point-in-time ticker/CIK history remains future work.

## Configuration
Versioned defaults live in `config/*.yaml`. They cover the watchlist, scanning, scoring, keyword classification, paper-risk thresholds, provider request behavior, SEC forms/facts, UI behavior and fictional demo rows. The files use the JSON-compatible subset of YAML 1.2 so the app remains standard-library-only and the UI can safely round-trip structured values.

The Settings tab validates and writes complete per-section overrides to `.radar/config/*.yaml`; credentials are rejected. Most changes apply immediately. Changing the configured server port requires a restart. Fixed provider domains, credential handling, paper-only routing, order restrictions and the maximum reviewed risk ceilings are intentionally not configurable.
Market data and news API endpoints were checked against Alpaca documentation; authenticated API behavior requires the user's own paper credentials, which were not available in the build environment. 
The SEC filings tab supports manual issuer lookup, recent selected filing types, and a limited set of latest annual US GAAP facts. A declared contact email is sent to SEC only for fair access, and is not persisted; use your own contact. Requests default to spacing greater than one second and the ticker mapping defaults to a one-day cache; validation prevents a request interval below the reviewed minimum. These data are not a complete financial statement or point-in-time backtest series. Full report analysis, automatic SEC RSS, and social integration are not implemented. See SOURCE_PLAN.md for the remaining source roadmap.
## Python v0.2 testing
`python3 -m unittest discover -s tests -v`
No external dependencies are needed. Tests use mock provider data and do not send orders.
