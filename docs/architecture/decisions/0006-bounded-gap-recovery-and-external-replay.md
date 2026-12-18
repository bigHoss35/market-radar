# ADR-0006: Bounded gap recovery and external replay publication

- Status: accepted
- Date: 2026-12-18
- Owners: Market Radar
- Supersedes / superseded by: extends ADR-0005 gap handling
- Affected fingerprints: live configuration, gap interval, historical response, receipt, quality report, canonical event, replay content, publication manifest

## Context and forces

A disconnected market stream cannot prove continuity. The provider offers
historical trades and quotes, but access depends on feed entitlement and can
return authentication, permission, or rate-limit errors. Recovery must not
silently turn a denied or truncated response into a complete interval. The UI
also needs a rewindable view of accepted external observations without mixing
them into the fictional teaching tape or projecting them as canonical truth.

## Options considered

1. Leave every gap permanently unresolved.
2. Query historical data in the browser and display the response without
   durable evidence.
3. Run a fixed-host, bounded historical helper after reconnect, receipt every
   page in Rust, and publish replay only through a separate explicit action.
4. Append external events directly to the fictional replay.

## Decision

Use option 3. The standard-library helper can connect only to
`data.alpaca.markets` and only to the single-symbol stock trade and quote paths.
The Rust supervisor supplies an explicit UTC interval and configured feed, with
caps of one to five symbols, one to 10,000 rows per page, one to 20 pages per
kind, four MiB per response, and five to 60 seconds per request. Normal UI
defaults are five symbols, 1,000 rows, four pages, and 15 seconds.

Every response body, including 401, 403, 429, and provider errors, is stored and
receipted before Rust adapter parsing. The helper performs only bounded JSON
decoding needed to obtain the provider pagination token. Valid rows pass the
same semantic price, size, symbol,
and timestamp checks as live rows. A resolution record classifies the gap as
recovered, partial, denied, rate-limited, provider error, disabled, unsupported,
or transport/validation failure. Only `recovered` is complete.

Replay publication requires the observer to be stopped and a local-admin POST.
It semantically deduplicates matching live and historical observations while
unioning all receipt and raw-artifact references. It writes content-addressed
global and per-listing packs under `warm/replay-external/provider=alpaca-market-data`
and an immutable publication manifest. The external playhead exposes source,
event, receipt, and knowledge times and labels market semantic state as
unclassified until a separately reviewed policy is applied.

## Evidence

- `scripts/fetch-alpaca-market-history.py` enforces the fixed host and bounded
  pagination protocol.
- `crates/connectors` receipts pages, validates observations, records gap
  resolutions, deduplicates semantic events, and publishes external packs.
- `crates/archive` keeps external packs in a namespace separate from the
  fictional restore replay.
- `/v1/live-market/replay/publish` and its external read endpoint are
  local-admin only; the private UI exposes the sealed external playhead.
- Rust, Python, API, and UI tests exercise bounds, denials, deduplication,
  namespace separation, and the absence of order capability.

## Consequences and risks

- Recovery begins after bounded reconnect backoff and ends immediately before a
  new stream attempt; it reduces but cannot prove exchange-complete continuity.
- Historical SIP entitlement can differ from the live feed. A 403 remains
  evidence and an unresolved classification.
- Row and page caps deliberately prefer bounded failure over unbounded memory,
  network, or storage use. `partial-cap-reached` requires review.
- A replay pack is a read projection of external claims. It is not a security
  master, consolidated truth surface, recommendation, or training release.
- Actual provider behavior remains unverified until exercised with the owner's
  market-data account and preserved as a prospective audit.

## Migration and rollback/forward plan

Rollback disables `gap_backfill_enabled` and stops publishing new external
packs. Existing raw pages, receipts, gap markers, resolutions, and replay packs
remain immutable evidence. The fictional replay remains unaffected.

Forward work maps provider symbols to reviewed listing identities, adds a
scheduled review/publish policy, exports point-in-time ML datasets, and tests
recovery under real entitlement and rate-limit conditions. A future Rust TLS
client may replace the helper without changing receipt or replay contracts.

## Verification and audit controls

- The history host and path are not configurable.
- Credentials travel only through private length-prefixed pipes and are never
  stored in response evidence or process arguments.
- Response bytes are durable before Rust domain syntax or semantic validation.
- Provider denial, truncation, symbol caps, and transport failure cannot report
  `recovered`.
- Live and historical semantic duplicates retain every receipt.
- External packs cannot replace or catalog into `warm/replay`.
- Publication is rejected while observation is running and on public service.
- External replay reads are rejected on the public service until a source
  redistribution policy is reviewed and approved.
- Every API response retains `orders_permitted: false` and no broker endpoint
  exists in the v2 runtime.
