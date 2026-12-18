# ADR-0005: Read-only live market observer

- Status: accepted
- Date: 2026-12-18
- Owners: Market Radar
- Supersedes / superseded by: gap handling extended by ADR-0006
- Affected fingerprints: connector source, transport helper, live configuration, raw frame, receipt, quality report, CDC envelope

## Context and forces

Market Radar needs actual intraday observations for replay and later prospective
simulation. The application must not gain a broker route merely because the
same provider issues trading credentials. Credentials cannot appear in Git,
process arguments, logs, SQLite, archives, API responses, or browser storage.
Provider frames must be durable before parsing, and a reconnect cannot imply
continuous coverage when the provider stream supplies no replay cursor.

The v2 workspace currently uses Rust and Python standard libraries only. Rust's
standard library does not include TLS or WebSocket support, while Python's does
include verified TLS sockets and the primitives needed for a small bounded
RFC6455 client.

## Options considered

1. Add a third-party Rust TLS/WebSocket stack immediately.
2. Use an Alpaca SDK and accept its larger dependency and behavior surface.
3. Keep the adapter in Rust and use a narrow standard-library Python transport
   subprocess with a private binary bootstrap protocol.
4. Continue with fictional data only.

## Decision

Use option 3 for this milestone.

The private loopback admin API can store one atomic Alpaca market-data
credential pair in macOS Keychain. The `security` command receives the value on
standard input with `-w` last; the value is never a command argument. The UI
clears both fields before awaiting the response and does not use local or
session storage. Production continues to use projected secret references.

The fixed-destination Python helper connects only to
`stream.data.alpaca.markets`, validates the TLS/WebSocket handshake, authenticates,
and subscribes to 1-30 validated symbols on `iex`, `sip`, `delayed_sip`, or the
`FAKEPACA` test stream. It emits length-prefixed provider text frames only. It
has no HTTP client for broker, account, position, or order endpoints.

Rust stores the raw frame and immutable receipt before adapter parsing. Valid
trade, quote, and status messages become external, nonfictional observations
and CDC envelopes in UTC-partitioned hot and warm storage. Invalid frames get a
quality report and quarantine marker. A bounded supervisor reconnects up to the
reviewed limit and writes an immutable gap marker on every lost connection.
The gap remains `not-yet-available` until a separately reviewed historical
backfill reconciles it.

Every activation publishes a credential-free configuration snapshot and
fingerprint. The API and UI expose only Keychain configured/not-configured
state, operational counts, timestamps, hashes, and sanitized errors.

## Evidence

- `crates/secrets` validates, redacts, clears, stores, loads, and removes the
  atomic credential pair.
- `scripts/stream-alpaca-market-data.py` implements the bounded fixed-host
  WebSocket transport.
- `crates/connectors` validates configuration, stores raw/receipt first,
  quarantines invalid frames, writes nonfictional CDC, and supervises reconnects.
- `/v1/live-market` reports health and recent source observations.
- The **Live data** dialog provides progressive setup and inspection without a
  trading action.
- Rust, Python, UI, and browser tests cover the boundaries without using real
  credentials or opening an external connection.

## Consequences and risks

- Python remains a transport process, not a domain or truth engine.
- A local delivery cursor is not represented as a provider sequence number.
  Reconnect continuity is therefore unknown and explicitly marked as a gap.
- The observer does not yet perform historical gap backfill or publish sealed
  end-of-day replay packs from external observations.
- macOS Keychain is the local developer vault; hosted deployments must use the
  existing projected-secret boundary.
- Provider entitlement and connection-limit errors can only be exercised with
  the owner's account and are shown as sanitized degraded health.

## Migration and rollback/forward plan

Rollback stops the observer, removes the credential from Keychain if requested,
and reverts this commit. Immutable frames, receipts, quality reports, CDC, and
gap markers remain evidence and are not deleted.

Forward work adds entitlement-aware historical backfill, symbol-to-listing
arbitration against the security master, periodic compressed external replay
packs, and private-deployment projected-secret activation. Replacing the helper
with a reviewed Rust TLS/WebSocket stack does not change the adapter, receipt,
or CDC contracts.

## Verification and audit controls

- Public routes reject credential mutation and observer activation.
- Editable routes require a numeric loopback bind.
- No credential value appears in source arguments, responses, storage, or logs.
- Feed, symbol count, timeout, reconnect count, frame bytes, JSON depth, and
  provider message count are bounded.
- Raw bytes and receipt precede validation and projection.
- Invalid prices, sizes, symbols, timestamps, and crossed quotes fail closed.
- Provider time, original timestamp text, receipt time, and computation/commit
  time remain distinguishable.
- Every reconnect writes a gap marker; the system never silently fills a gap.
- `orders_permitted` remains false and repository contract tests reject broker
  or order capability in v2.
