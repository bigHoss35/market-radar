# ADR 0001: Canonical event-tape encoding for the first Rust slice

Status: accepted for the fictional vertical slice only

## Context and decision

Replay needs deterministic, dependency-free framing that can round-trip fields
containing delimiters or newlines. The v1 tape begins with
`MARKET-RADAR-TAPE/1`, then stores each event as an unsigned 64-bit big-endian
length followed by a fixed-order length-prefixed UTF-8 record. Events are sorted
by normalized first-seen UTC time, source sequence, and canonical event ID.

The semantic event ID excludes receipt identity and knowledge time so repeated
retrievals converge, while the canonical event retains every receipt and raw
artifact ID. The tape object itself is SHA-256 addressed. This encoding is an
internal bootstrap contract, not the planned analytical format; Parquet with
Zstandard remains the target after its dependency and schema ADR.

## Verification and audit controls

Standard-vector SHA-256 tests, record round trips, tamper rejection, canonical
ordering checks, duplicate-receipt integration tests, repeated-run byte
comparison, and clean-directory replay protect the decision.

## Migration and rollback/forward plan

Readers reject unknown magic/version values. A new encoding receives a new
version and migration activity while original tapes remain immutable. Rollback
selects the earlier reader and tape manifest; no in-place rewrite is allowed.

