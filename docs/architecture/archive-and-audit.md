# Archive and audit architecture

## Decision

Use two related but distinct structures:

1. An immutable operational archive in local or S3-compatible object storage.
2. A small, reviewable `archives/` and `audits/` structure in Git containing
   contracts, manifests, fictional fixtures, policies, and deterministic
   baselines—not bulk data.

An audit must be able to prove what entered the system, how it was transformed,
what the system knew, which versions ran, and whether a replay reproduces the
same result.

## Operational object layout

UTC receipt time is the primary raw partition because late data must not be
written backward into a supposedly closed event-time partition.

```text
s3://<bucket>/<environment>/
  raw/
    received_date=YYYY-MM-DD/hour=HH/source=<source-id>/
      <content-sha256>.<format>.<compression>
  receipts/
    received_date=YYYY-MM-DD/hour=HH/source=<source-id>/
      <retrieval-activity-id>.json.gz
  canonical/
    knowledge_date=YYYY-MM-DD/entity_type=<type>/
      part-<batch-id>.parquet
  event-tapes/
    knowledge_date=YYYY-MM-DD/tape_version=<version>/
      events.parquet
      ordering-manifest.json
  features/
    computation_date=YYYY-MM-DD/feature_set=<fingerprint>/
      part-<batch-id>.parquet
  predictions/
    computation_date=YYYY-MM-DD/model=<fingerprint>/
      part-<batch-id>.parquet
  states/
    valid_date=YYYY-MM-DD/state_machine=<fingerprint>/
      opening-checkpoint.parquet
      deltas.parquet
  projections/
    projection_version=<fingerprint>/date=YYYY-MM-DD/
      timeline.json.br
      evidence-index.json.br
  manifests/
    archive_date=YYYY-MM-DD/
      day-manifest.json
      day-manifest.sha256
  audit/
    run_date=YYYY-MM-DD/audit_run=<id>/
      report.json
      evidence/
```

Raw data is compressed according to its source format. Canonical, time-series,
feature, prediction, state, and simulation tables should use a columnar format
such as Parquet with Zstandard once the v2 dependency policy is approved. UI
projections use browser-friendly Brotli or gzip. Projection compression never
dictates canonical storage.

For the dependency-free local slice, the warm replay projection is temporarily
stored as a canonical `mrtape-v1` byte stream wrapped by the bounded internal
`mrlzss-v1` codec. The object path includes the uncompressed content fingerprint,
the compressed object has its own SHA-256 sidecar, and decompression is capped at
64 MiB. This does not replace the Parquet/Zstandard or browser-compression target.

## Required manifest fields

Every batch, partition, checkpoint, projection, model dataset, and audit bundle
has a manifest containing:

- Manifest schema and version.
- Artifact type and environment.
- UTC partition key and time coverage.
- Object URI, media type, compression, byte length, and SHA-256.
- Row or record count.
- Minimum and maximum occurrence, publication, first-seen, computation, and
  validity times when applicable.
- Canonical schema, ontology, SHACL, code, configuration, connector, parser,
  rule, feature, model, runtime, and projection fingerprints.
- Parent manifests and input artifacts.
- Creating activity and agent.
- Source licensing, retention, confidentiality, and redistribution class.
- Late-arrival, correction, deletion, and quarantine counts.
- Encryption and integrity metadata that is safe to record.
- Deterministic ordering policy.

No secret, authorization header, signed URL, session token, or raw credential may
appear in a manifest.

## Event ordering

Canonical replay order is explicit and versioned. The initial ordering key is:

```text
(first_seen_at_utc, source_sequence_or_zero, canonical_event_id)
```

`canonical_event_id` is a deterministic, content-addressed tie breaker. Source
occurrence time remains available for domain analysis but must not release an
event to a historical simulation before `first_seen_at_utc`.

Corrections, cancellations, edits, and deletion notices are new events. They do
not overwrite prior records. A corrected view is a projection over the event
history.

## Integrity model

- Hash raw bytes before decompression or parsing.
- Hash normalized canonical serialization separately.
- Build a day manifest only after all included object hashes are verified.
- Optionally link manifests as a hash chain or Merkle tree after the baseline is
  working; do not invent custom cryptography.
- Encrypt object storage and transport using managed, reviewed mechanisms.
- Enable object versioning and retention controls appropriate to source terms.
- Test restore into a clean environment, not just backup creation.

## Audit levels

| Audit level | Proves |
| --- | --- |
| Record | Source identity, exact receipt, parse, validation, canonicalization |
| Batch | Counts, hashes, schema, quarantine, late arrivals, manifest closure |
| Day replay | Opening checkpoint plus deltas reproduce closing fingerprints |
| State | Rule, guard, inputs, prior state, resulting state, config/code lineage |
| Prediction | Training cutoff, dataset/model/features, leakage checks, evaluation |
| Simulation | Scenario, clock, event tape, seed, policies, deterministic result |
| Decision/action | Evidence, state, risk policy, authorization, rationale |
| Build | Source commit, tests, SBOM, image digest, signature, vulnerabilities |
| Deployment | Git desired state, image digest, environment, approver, Argo result |

## Audit bundle

A durable audit run produces a content-addressed bundle:

```text
audit-run.json
inputs.json
results.json
findings.trig
checksums.sha256
test-results/
query-results/
logs/                 # structured and redacted
manifests/
```

The top-level report records audit code/config/runtime fingerprints and the exact
scope. Findings distinguish errors, warnings, accepted limitations, and
informational observations. A clean audit never means source data is true; it
means the declared controls passed for the declared scope.

## Repository structure

```text
archives/
  README.md
  manifests/          committed schemas and fictional examples
  fixtures/           tiny fictional replay fixtures

audits/
  README.md
  policies/           human-readable audit requirements
  baselines/          deterministic expected fingerprints/results
```

Generated data belongs under ignored `archives/generated/` and
`audits/generated/` during local work, then in CI artifacts or object storage.
Publicly safe summaries may be committed when they are deterministic and useful
for regression review.

## Work in now

- Commit the folder contract, example manifest, and ignore rules.
- Add standard-library tests for manifest required fields, SHA-256 syntax, UTC
  partitions, fictional fixture labels, and forbidden secret patterns.
- Add ontology classes for manifests, audit activities, reports, and findings.
- Make every future connector emit a receipt before parsing.
- Make the first Rust vertical slice produce and verify a local day manifest.
- Define a restore-and-replay integration test before adding S3.

## Promotion gates

- No S3 deployment until local restore reproduces identical canonical hashes.
- No public demo data until redistribution and privacy policy checks pass.
- No model promotion until its dataset manifest and leakage audit pass.
- No automated paper action until state, decision, risk, and audit bundles are
  complete and prospectively evaluated.
