# Signal architecture
## Source authority and ingestion priorities
| Source | Intended observation | v0.1 status |
| --- | --- | --- |
| Alpaca equity snapshots / market movers | quote, trade, volume, change, reported time | implemented; key and entitlement required |
| Alpaca news | headline, source, URL, publication time, ticker tags | implemented; first page, not exhaustive |
| SEC EDGAR submissions / RSS | 8-K, 10-Q, 10-K, 4, 13D/G, S-1, shelf, financing filings | implemented: manual issuer filing lookup with current CIK mapping and declared user agent; always-on RSS planned |
| SEC XBRL Company Facts | quarterly revenue, margins, cash, debt, share counts | implemented: selected latest US GAAP annual facts with source tags, fiscal dates, accessions; full point-in-time normalization planned |
| Issuer investor relations / press releases | contracts, customers, launches, earnings | next: issuer-specific official feeds / licensed wire |
| FDA / ClinicalTrials.gov | decision announcements, trial status/results | later: entity mapping by sponsor/drug |
| X / Stocktwits / Reddit | public attention, official issuer posts, rumor detection | later: authorized APIs/licensed access only; check pricing and terms before enabling |
| Earnings transcripts / consensus | guidance, change versus expectations | later: obtain licensed sources; distinguish consensus from actual |

For v2, the first always-on market connector target is Alpaca's real-time SIP
WebSocket. Its adapter contract must preserve the provider/exchange timestamp,
server receipt timestamp, sequence or message identity, reconnect/gap markers,
raw fingerprint and feed entitlement. Polling is not a substitute for the
stream. Direct Nasdaq ITCH, NYSE Pillar and Cboe PITCH feeds remain a later
low-latency tier because they require exchange-by-exchange licensing,
infrastructure and recovery logic. Connector credentials are resolved only
through projected secret references; `config/v2-connectors.conf` keeps the
connector disabled until the private deployment is ready.

The provider-neutral frame adapter and first private transport are implemented
in `crates/connectors`. The adapter accepts documented Alpaca stock `t`, `q`,
and `s` payloads and preserves feed, exchange/tape context, raw provider
timestamp, normalized UTC time, receipt time, provider identity and raw-frame
fingerprint. A supervised fixed-host WebSocket helper authenticates over a
private pipe, subscribes to 1-30 explicit symbols, and feeds the receipt-first
CDC path. Local credentials are one atomic macOS Keychain item; hosted
credentials remain projected files. Invalid frames quarantine and reconnects
create immutable gap markers. A bounded fixed-host historical helper now
retrieves trades and quotes for the explicit watchlist after reconnect, and the
Rust parent receipts each page before validation. Provider 401, 403 and 429
responses, truncation, and symbol caps remain visible recovery outcomes. A
separate human action seals accepted observations into compressed external
replay packs and a UI playhead; the fictional replay is untouched. Provider
symbols can now be resolved against the reviewed multi-source security master.
The next connector milestone is attaching those resolution fingerprints to
sealed market replay plus prospective recovery testing with the owner's
entitlement, not a broker endpoint.

The private always-on recorder is implemented around that connector. A strict,
fingerprinted config schedules the initial SPY/AAPL/MSFT IEX watchlist only for
NYSE core sessions, including reviewed 2026-2028 holidays, early closes and
America/New_York DST. It fails closed after calendar coverage rather than
guessing. At close it safely stops the observer, publishes the compressed
external replay and records an immutable session audit. Normalized provider,
receipt, computation and audit timestamps use fixed-width microsecond UTC;
original provider timestamp text remains a separate evidence field. The next
calendar step is an authenticated, receipt-first refresh from Alpaca's read-only
calendar endpoint with human review before activation.

The loopback-private operations console now evaluates those dependencies as a
single immutable preflight. Its safe `test`/`FAKEPACA` rehearsal can establish
only that the stored paper credentials, helper transport and receipt-first path
work; it cannot establish IEX entitlement, live coverage or source quality.
Real session frames, gap/recovery outcomes and quarantine counts remain the
required prospective evidence. The preflight has no broker or order path.

The first two external security-master sources are implemented. The local admin
UI can retrieve the SEC company/ticker/exchange association file from the fixed
official URL. Raw bytes and receipt are stored before parsing, malformed input
is quarantined, and the active fingerprinted snapshot survives restart. These
rows are source claims only: SEC states that it does not guarantee their
accuracy or scope, and the file is not a complete security master. Alpaca's
read-only paper asset catalog is retrieved from a second fixed destination with
the Keychain pair, then archived and receipted before parsing. Its asset ID,
class, name, symbol, venue, active status, and platform tradability remain
source claims. A private scheduler refreshes the catalog every 24 hours with a
bounded retry; there is no order or account endpoint in the helper.

The identity projection is now multi-source. A versioned, fingerprinted policy
selects the newest SEC and Alpaca snapshots known by the requested cutoff,
groups claims by exact ticker and normalized venue, and arbitrates company name,
security type, venue, symbol, status, and tradability separately. It returns
`resolved-provisional`, `ambiguous`, `unresolved`, or `not-known-at-cutoff`,
retains all candidates and field conflicts, and never rewrites the provider
subject on a market observation. Receipt time is explicitly the known-from
basis because neither source supplies authoritative issuer/security effective
dates. Historical snapshot selection prevents later corrections from leaking
into earlier replay.

The always-on control path is now exercised end to end with a generated,
non-resolving fictional stream. The Rust CDC supervisor uses a durable source
cursor, rejects gaps, retries safely after a pre-checkpoint crash, preserves
every delivery receipt, and separates stable semantic change identity from
delivery identity. It writes UTC receipt-time partitions to hot and warm layouts
and supports an explicit cold-archive threshold. This is the test harness for a
future Alpaca SIP adapter, not a substitute for provider sequence and recovery
semantics.

Official references:
- https://docs.alpaca.markets/us/docs/paper-trading
- https://docs.alpaca.markets/us/reference/stocktradesingle-1
- https://docs.alpaca.markets/us/reference/stockquotesingle-1
- https://docs.alpaca.markets/us/docs/market-data-faq
- https://docs.alpaca.markets/us/docs/streaming-market-data
- https://docs.alpaca.markets/us/docs/real-time-stock-pricing-data
- https://docs.alpaca.markets/us/reference/legacycalendar
- https://docs.alpaca.markets/us/v1.1/reference/get-v2-assets-1
- https://docs.alpaca.markets/us/docs/authentication
- https://www.nyse.com/trade/hours-calendars
- https://docs.alpaca.markets/us/reference/stocksnapshots-1
- https://docs.alpaca.markets/us/reference/news-3
- https://www.sec.gov/search-filings/edgar-application-programming-interfaces
- https://www.sec.gov/about/webmaster-frequently-asked-questions
- https://docs.x.com/
- https://redditinc.com/policies/data-api-terms

## Pipeline design
1. Ingest immutable source observations; distinguish event occurrence, source publication, first seen and fetch time. **Foundation implemented:** live Alpaca scans and manual SEC lookups populate v0.2 observations and receipts; v2 adds receipt-first fictional automated intake, semantic change envelopes, durable checkpoints and tiered UTC storage.
2. Map stable issuer ID (CIK) and point-in-time security/ticker identity. Do not assume an ambiguous cashtag is a company. **Foundation implemented:** exact symbol claims project through separate company, security, listing and symbol-assignment identifiers under a fingerprinted, knowledge-time-safe policy; ambiguity and missing effective dates remain explicit.
3. Normalize distinct facts; deduplicate syndicated headlines without suppressing unique events.
4. Classify catalyst, severity, direction uncertainty, source authority and dilution/financing risk.
5. Join market activity as corroboration, not proof that a headline caused the move. Preserve reported quote/trade timestamps and feed.
6. Score investigation priority, separately from estimated alpha. Missing data remains unknown, not zero. **Implemented:** claims are stored separately with scoring-config fingerprints and supporting observation IDs.
7. Replay by first-seen time. **Foundation implemented:** the local API and Decision journal enforce an as-of cutoff for first-seen observations, fetch receipts and computed claims. The first fictional ML baseline now builds knowledge-time feature rows, separately matured future labels, purged chronological splits, bounded walk-forward tuning and a sealed holdout comparison with zero change. Never label later press coverage as information that was knowable earlier.
   **External materialization implemented:** the private Rust factory reads only
   verified sealed replay, resolves identity from snapshots known at each row's
   cutoff, excludes failed quality/identity candidates, and writes compressed
   feature and later-maturing label partitions separately. The next ML step is
   prospective evaluation across enough real sessions, including corporate
   actions, costs, liquidity, delays, and no-trade baselines—not order routing.
   **Daily coordination implemented:** automatic collection requires a fresh,
   complete asset-identity snapshot for the entire watchlist, checkpoints that
   exact snapshot into the session, seals replay and audit evidence first, and
   only then materializes training data. Durable handoff and bounded retry state
   survive restarts; no model training or action path is triggered.
8. Enable paper automation only after explicit prospective rules, holdout evaluation, and review. Compare results to no-trade and benchmark baselines.
9. Social signal: monitor authorized sources, cashtag bursts versus baseline, unique posters, verified issuer posts, repeated promotion, suspicious duplication. Treat rumors as unverified claims; never trade solely because a post trended.
