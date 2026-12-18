# Data contracts and storage

## Decision

Treat every accepted input, transformation, state change, prediction, and
decision as an immutable, versioned event. Store bytes and analytical tables in
object storage, semantic facts and lineage in an RDF-compatible index, and only
rebuildable projections in serving stores. SQLite remains the v0.2 local store;
the v2 interfaces must work first against the local filesystem and later against
S3-compatible storage without changing domain behavior.

## Universal envelope

Every connector emits a receipt before parsing. Every canonical event carries:

```text
event_id                 deterministic identity of this event version
event_type               ontology IRI
schema_version           data contract version
subject_ids              canonical and source identifiers
source_artifact_id       immutable raw object identity
receipt_id               retrieval/receipt identity
occurred_at_utc          when the source says it happened, if known
published_at_utc         when the source published it, if known
first_seen_at_utc        first instant Market Radar could have known it
received_at_utc          local receipt time
computed_at_utc          transformation time, for derived events
valid_from/to_utc        domain validity interval, when applicable
source_sequence          source ordering value, when supplied
payload                  typed versioned body
lineage                  input, activity, code, config, schema and ontology IDs
fingerprints             raw, canonical and applicable dependency SHA-256 values
policy                   license, retention, confidentiality, redistribution
```

All timestamps are timezone-aware RFC 3339 UTC values. Missing source time is
null with an explicit reason; receipt time must never be substituted for it.
`first_seen_at_utc` is the release clock for replay and training.

## Identity and fingerprints

- Raw artifact identity hashes the exact received bytes.
- Canonical artifact identity hashes a documented canonical serialization.
- Event identity includes event kind, canonical subject, source identity and the
  canonical payload version; the exact algorithm is an architectural decision
  record and a golden test.
- Semantic duplicates converge on one canonical artifact while every receipt,
  retrieval activity and source assertion remains independently traceable.
- Similarity is not identity. Probabilistic entity resolution creates an
  assertion with evidence and status; it does not silently merge records.

## Corrections, deletion and lateness

Nothing is overwritten. Correction, cancellation, retraction, source deletion,
consent change and legal deletion are explicit events. A policy-controlled
projection decides what can still be displayed or retained. Late arrivals are
written to the current receipt partition and may affect an earlier occurrence
time. Rebuilding a historical knowledge-time view must exclude information that
had not yet arrived.

## Schema evolution

- Contracts use semantic versions. Additive nullable fields are minor changes;
  changed meaning, required fields or removals are major changes.
- Readers declare the versions they accept. Writers emit one version.
- Migrations are pure, fingerprinted transformations that preserve the original
  object and produce a new artifact plus lineage.
- Each major version has canonical examples, backward/forward compatibility
  tests and an end-of-support date.
- Ontology term deprecation uses replacement metadata and a migration query;
  released IRIs are never reused with a different meaning.

## Simulation-ready analytical layout

Canonical tables are narrow enough to scan and stable enough to replay:

| Table | Required ordering/partition concern |
| --- | --- |
| `events` | knowledge time, sequence, event ID |
| `observations` | entity, measure, occurrence and knowledge time |
| `claims` | subject, predicate, object, status, evidence and knowledge time |
| `state_deltas` | machine, entity, prior/result state and transition |
| `features` | entity, feature definition, as-of, availability and value |
| `predictions` | target, horizon, as-of, model, distribution and status |
| `decisions` | policy, evidence set, outcome and rationale |

The event tape is a manifest plus immutable ordered parts, not a database query
whose results can drift. Opening checkpoint + ordered deltas must reproduce the
closing state fingerprint. Training sets are materialized point-in-time datasets
with their own manifests rather than ad hoc joins over mutable tables.

## Formats and compression

- Preserve source-native bytes, compressed losslessly when source terms permit.
- Use Parquet with Zstandard for versioned columnar v2 datasets after the
  dependency decision is approved.
- Use N-Quads or TriG for portable semantic exports and an RDF store/index for
  interactive SPARQL.
- Use JSON for small manifests and control messages.
- Publish Brotli/gzip JSON projections for browser playback when that is faster
  than API pagination.

Compression is a physical choice recorded in a manifest. It is never part of
the semantic identity of the decompressed content.

The dependency-free local milestone writes warm `mrtape-v1` UI replay packs with
the internal `mrlzss-v1` lossless codec. Packs are content addressed by the
uncompressed tape hash, have a SHA-256 sidecar, and reject decompression beyond
64 MiB. This is a bounded local bridge—not a browser wire format or the approved
columnar archive. Parquet/Zstandard and Brotli/gzip remain the target formats
after their dependencies and compatibility contracts are reviewed.

The intraday lab writes a global pack for deterministic whole-day restore and
selective packs under
`warm/replay/entity=<entity>/data_type=market-observation/knowledge_date=YYYY-MM-DD/`.
Both forms are immutable and content addressed. Entity packs are rebuildable
read projections for UI and later ML extraction; they never replace raw bytes,
receipts, change envelopes or the global replay contract.

Accepted Alpaca observations use a separate external namespace:
`warm/replay-external/provider=alpaca-market-data/`. Publication is an explicit
local-admin action after observation stops. Global and per-listing packs are
partitioned by first-seen UTC date and use the same bounded lossless codec and
catalog integrity checks. Semantic identity merges equivalent live and
historical deliveries while unioning their receipts and raw artifact hashes.
The result remains a sealed projection of external claims, not canonical truth,
and never replaces `warm/replay`.

## Access boundaries

- Object storage is the durable system of record for bulk artifacts.
- The semantic index contains identifiers, claims, lineage and resolvable object
  references, not licensed bulk payloads unless policy explicitly permits it.
- Serving databases and search indexes are disposable projections.
- The browser receives only authorized projection fields and short-lived object
  access; never storage credentials or internal bucket paths.

## Work in now

1. Freeze the envelope, timestamp meanings, ordering key and manifest schema as
   golden fixtures.
2. Extend the implemented local `ObjectStore` seam with `ManifestStore`,
   `EventLog` and `ProjectionStore` interfaces before adding a cloud adapter.
3. Make the first fictional connector write raw bytes and a receipt, then parse,
   validate and append one canonical event.
4. Build a one-day tape and require byte-identical replay before adding S3.
5. Add S3 behind the same traits; test multipart failure, retry, versioning,
   checksum verification and restore into a clean environment.

## Promotion gates

- No cloud archive until local restore/replay equivalence passes.
- No training dataset without point-in-time availability fields and a manifest.
- No projection may become the only copy of information.
- No schema migration without golden compatibility and lineage tests.

