# Rust v2 fictional vertical slice

## Outcome

The first Rust slice is an executable proof of the architecture, not a broker
or production source integration. It reads only committed fictional files whose
hosts use `.example.invalid`, and it creates no orders. The workspace contains
small crates for domain contracts, ontology checks, archive behavior, intake,
fusion, replay, simulation, and the read-only API.

The end-to-end path is:

```text
configured fictional request
  → bounded byte read
  → content-addressed raw object
  → immutable receipt (before parsing)
  → syntax, destination, resource, temporal, and semantic quality checks
  → quarantine or canonical observation
  → semantic deduplication with every receipt retained
  → canonically ordered event tape
  → policy-driven entity-field fusion
  → semantically validated state transitions
  → knowledge-time replay and structured explanation
  → deterministic simulation with zero orders
  → day manifest and checksummed audit bundle
  → clean-directory restore and closing-fingerprint comparison
```

## Workspace boundaries

| Crate | Responsibility |
| --- | --- |
| `market-radar-domain` | timestamps, event identities, SHA-256, tape records, quality and transition types |
| `market-radar-ontology` | executable typed subset of the relevant SHACL constraints |
| `market-radar-archive` | immutable local objects, receipts, tapes, manifests, checksums, restore copy |
| `market-radar-intake` | fictional connector, receipt-first parsing, quality gates, quarantine, deduplication |
| `market-radar-fusion` | per-field source arbitration with conflicts and candidates preserved |
| `market-radar-replay` | config-driven state machine, transition checks, state fingerprints, explanations |
| `market-radar-simulation` | deterministic knowledge-time scenarios; no action or broker interface |
| `market-radar-api` | orchestration, verification, CLI, bounded public reads, and guarded local runtime config |

The workspace intentionally has no third-party runtime crates. `Cargo.lock`
contains only workspace packages, Rust is pinned, unsafe code is forbidden, and
Clippy's standard lint family is denied. This is a narrow dependency decision
for the first slice; it is not a claim that production RDF, HTTP, Parquet, or S3
support should be reimplemented instead of adopting reviewed libraries.

## Run and inspect

```sh
scripts/v2.sh run
scripts/v2.sh verify
scripts/v2.sh serve
```

`run` is idempotent only when an existing object has identical bytes. It refuses
to overwrite a path with changed content. A later code/config version should use
a new generated run directory or archive partition. `verify` validates event and
manifest sidecars, reconstructs state from the tape, compares the closing state
fingerprint, and verifies every audit-bundle checksum.

The default/public API accepts only `GET`. State, explanation, and fusion queries
require an explicit entity and UTC knowledge time. Example:

```text
/v1/explanation?entity=issuer%3AASTER&at=2026-12-16T16%3A00%3A00Z
```

For local development only, `serve --allow-config-edits true` enables the config
validation and activation routes. Editable mode refuses non-loopback binds,
limits request bodies to 16 KiB, validates policies and state rules by executing
the fictional replay/fusion path, constrains workers to 1–32, rejects stale base
fingerprints, and records a bounded in-memory audit. Activation is immediate for
subsequent requests; restart restores committed config. The public deployment
must not enable this flag.

## Semantic validation boundary

Rust enforces the concrete constraints required by this slice: observation
identity and lineage, timestamp ordering, source allowlists, state mapping,
single-atom monotonic transitions, evidence identity, knowledge-time release,
transition fingerprint integrity, and required code/config/ontology/shape/state
machine fingerprints. Each check has a stable control identifier and report.

This validator is honestly labeled a typed SHACL subset. The complete fictional
TriG graph is still validated against the full SHACL Core shapes with the pinned
RDFLib/pySHACL toolchain and the committed semantic baseline. A later production
RDF engine must replace the subset at graph boundaries without weakening these
runtime checks.

## Work in now

- Add negative canonical-envelope fixtures for corrections and late arrivals.
- Add a reviewed RDF-engine ADR and pin the full validator in Jenkins images.
- Add source-specific connector traits without enabling network access yet.
- Add atomic batch closure and crash-injection tests before S3.
- Preserve the current no-broker boundary until a separately approved paper
  evaluation phase.

