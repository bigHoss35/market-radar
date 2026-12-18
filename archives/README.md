# Archive contract

This Git folder contains archive schemas, tiny fictional fixtures, and example
manifests. It must never contain production raw data, credentials, licensed
audio, private social data, generated time-series partitions, or model datasets.

Operational archives live in local or S3-compatible object storage and are
described by immutable manifests. See
`docs/architecture/archive-and-audit.md`.

- `manifests/` contains committed schemas and fictional examples.
- `fixtures/` contains only small, explicitly fictional replay fixtures and
  deterministic scenario definitions. The full-day intraday scenario is a
  compact config; generated observations remain under ignored `generated/`.
- `generated/` is ignored and may be used for disposable local output.

The local security-master path writes raw provider bytes under receipt-time
partitions, immutable receipts and quality reports, fingerprinted snapshots
under `security-master/`, and only a small replaceable current-snapshot index
under `runtime/security-master/`. Provider data remains ignored operational
state and is never committed as a demonstration fixture.

The private live market observer writes original Alpaca WebSocket text frames
under `raw/received_date=...`, immutable receipts and quality reports beside
them, accepted canonical fields under `intake-inbox/`, and external
`mrcdc-v1` envelopes under UTC-partitioned `hot/cdc/` and `warm/cdc/` paths.
Reconnect uncertainty is an immutable object under `warm/gaps/`; it is not
silently imputed. Runtime configuration snapshots contain feed, symbols,
limits, and fingerprints only—never credentials. Generated provider data stays
ignored and is not a committed fixture.
