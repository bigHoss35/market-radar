# ADR 0004: provider claims before canonical identity

## Status

Accepted for the v2 security-master and live-market connector boundary.

## Context

Market Radar needs broad ticker coverage without collapsing a company, a
security, a venue listing and a ticker into one unstable identifier. It also
needs to accept market messages from different providers without allowing a
provider schema to become the domain model. Both paths must preserve what the
source actually asserted, when the source said it happened, when Market Radar
received it, and which raw bytes produced the normalized record.

The SEC public company/ticker/exchange association file is useful issuer
evidence, but SEC does not guarantee its accuracy or scope. Alpaca's stock
stream is useful market evidence, but its message keys, entitlements and
exchange codes are provider-specific. Neither source is canonical truth.

## Decision

Use a two-stage boundary:

1. A provider adapter validates a bounded payload and produces immutable
   provider claims or observations.
2. A separate projection layer may assign internal issuer, security, listing
   and symbol-assignment identifiers. Projection identifiers are explicitly
   labeled provider projections until later identity arbitration promotes them.

The SEC adapter accepts only the configured official HTTPS destination. The
local helper uses the operator's transient fair-access contact in the request
header, writes response bytes to the Rust process, and does not persist the
contact. Rust stores raw bytes and an immutable receipt before parsing. It then
validates row shape and identifiers, semantically deduplicates exact claims,
and publishes a fingerprinted immutable snapshot plus a small atomic index to
the current snapshot. The public service is read-only.

The market adapter contract is transport-neutral. The Alpaca implementation
decodes documented trade, quote and trading-status frames and preserves both
the raw provider timestamp and normalized UTC timestamp, server receipt time,
feed, message identity, venue/tape context, conditions and raw-frame hash. It
does not connect, authenticate, backfill, arbitrate, predict or route orders.

## Consequences

- The UI can search a useful universe while honestly showing that its rows are
  provider claims.
- A ticker change cannot silently rewrite company or security identity.
- Later SEC, Alpaca asset, exchange and licensed reference claims can coexist
  and be arbitrated field by field under versioned policy.
- Transport can be load-tested and replaced without changing normalization or
  domain semantics.
- The initial SEC projection creates provisional security/listing identifiers
  because the association file does not identify a legal share class. Those
  identifiers must not be used as proof that two listings are the same
  instrument.

## Migration and rollback/forward plan

The active snapshot index points to immutable content. Rolling back means
repointing the index to a previously verified snapshot; provider receipts and
raw bytes remain untouched. A future S3 store must implement the same immutable
put, verified read and atomic index semantics. Additional adapters must produce
the same provider-neutral claim/observation contracts instead of adding source
fields directly to UI models.

## Verification and audit controls

- Unit tests cover strict JSON parsing, malformed-row quarantine, semantic
  deduplication, snapshot fingerprint verification and restart restoration.
- Contract tests cover Alpaca trade, quote and status examples, nanosecond
  timestamp preservation and fail-closed incomplete quotes.
- API integration tests prove the fictional seed, read-only refresh guard,
  connector no-order flag, query filtering and durable provider snapshot.
- UI tests prove progressive identity disclosure and the provider-claim label.
- No connector test sends an order or requires a credential.
