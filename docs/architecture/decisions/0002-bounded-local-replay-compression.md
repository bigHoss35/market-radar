# ADR 0002: Bounded local replay compression

- Status: accepted for the dependency-free local milestone
- Date: 2026-12-17

## Context

The UI needs a compact, immutable day-replay object before the approved
Parquet/Zstandard and browser-projection dependencies are introduced. The
repository currently requires a dependency-free Rust slice, while decompression
must remain bounded and fuzzable.

## Decision

Wrap the canonical `mrtape-v1` bytes in an internal lossless LZSS-style container
identified as `mrlzss-v1`. The container has a fixed magic value and declared
uncompressed length. Writers cap input at 64 MiB. Readers reject oversized
declarations, invalid back-references, truncation, and trailing bytes.

Replay objects are immutable and content-addressed by the SHA-256 of the
uncompressed tape. A separate sidecar verifies the stored compressed bytes. The
semantic event identity and ordering never depend on compression.

## Consequences

- The UI can exercise real archive read/decompress/replay behavior without a new
  dependency.
- This format is internal, not browser-native, columnar, or suitable as the
  long-term interchange format.
- Its decoder needs unit, corruption, decompression-bound, regression, and fuzz
  coverage.
- Replace it with reviewed Parquet/Zstandard canonical datasets and Brotli/gzip
  browser projections without changing event or replay semantics.
