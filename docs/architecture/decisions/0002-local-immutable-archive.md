# ADR 0002: Immutable local archive before S3

Status: accepted for the fictional vertical slice

## Context and decision

The first object-store implementation uses a caller-selected local directory and
the documented UTC partition layout. Writes create a uniquely named temporary
file, flush it, and publish it without replacing an existing path. An identical
retry succeeds; different bytes at the same path fail. Manifests, event tapes,
and closing state receive SHA-256 sidecars, and audit bundles enumerate every
file in `checksums.sha256`.

Local `file://./` manifest URIs are root-relative so identical runs in different
clean directories produce identical artifacts. Generated archives and audit
bundles are ignored by Git.

The local implementation now exposes a small `ObjectStore` interface for
immutable put, get and checksum verification. Replay packs publish an atomic
catalog pointer so latest-pack reads do not scan and decompress every historical
object. CDC lifecycle policy may remove rebuildable hot projections, but warm
canonical changes are copied and byte-verified in cold storage before removal;
each run writes an immutable audit report.

## Verification and audit controls

Tests cover identical retry, changed-content refusal, concurrent duplicate raw
writes, traversal rejection, checksum tampering, deterministic directory trees,
and restore/replay fingerprint equivalence.

## Migration and rollback/forward plan

The S3 adapter must preserve object identity, atomic publication behavior,
relative logical keys, checksums, and restore results. Local and S3 manifests
must be semantically equivalent before promotion. Rollback keeps the local
adapter and immutable source objects; serving projections may be rebuilt.

