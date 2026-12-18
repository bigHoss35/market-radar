# Data quality, field fusion, and bounded concurrency

## Intake quality gates

Every retrieval has an immutable receipt and raw-object reference before parsing
begins. Quality evaluation then records named checks for non-empty input, byte
and record caps, UTF-8 and fixture syntax, explicit fictional labeling, allowed
destination, publication/receipt time consistency, observation-only source
records, required provenance, and the typed semantic shape contract.

A failing receipt is quarantined. Its receipt, captured bytes, report, control
messages, and fingerprints remain available for audit, but it contributes no
canonical event or state. Quality reports are data: they are content addressed,
stored under the UTC receipt partition, included in the audit bundle, and modeled
as `mr:DataQualityReport` and `mr:DataQualityFinding` in OWL/SHACL.

## Policy-driven entity-field fusion

Source observations remain immutable and independent. Fusion groups candidates
by canonical entity and field at an explicit knowledge-time cutoff. A versioned
`mr:FusionPolicy` supplies a priority list for each field. The first slice uses
authority rank, then latest available knowledge time, then event identity as a
stable tie-break. An equal-rank/equal-time conflict is unresolved rather than
guessed.

Each `mr:FusedFieldProjection` retains:

- entity, field, projected value, and cutoff;
- selected observation when policy resolves the candidates;
- every candidate event, source URL, value, and policy priority;
- conflict and unresolved flags;
- fusion-policy and activity lineage.

The phrase “best available” is intentional. A fused value is a derived claim,
not proof of objective truth. Corrections or new policy versions create new
projections rather than overwriting old decisions.

## Semantic state-transition checks

State mappings are config driven but not semantically unconstrained. The
ontology gate verifies that an event kind may assert the configured state atom.
Each transition must reference the same entity and exact evidence event, occur
at knowledge time, add exactly one declared atom without removing prior state,
match its content fingerprint, and preserve code/config/ontology/shape/state
machine lineage. A failed transition stops replay publication and is auditable.

## Concurrency model

Rust uses bounded threads only where work is independent:

- retrieval requests and intake checks;
- entity/field fusion groups;
- entity partitions during replay;
- independent simulation scenarios;
- read-only HTTP connections in a fixed worker pool.

Events for one entity remain sequential because state transitions are causally
ordered. Every parallel stage returns to a canonical sort before hashing,
manifesting, or exposing output. Worker counts are configured and capped at 32
for compute stages and 128 for HTTP workers. The server uses a bounded queue
rather than spawning per connection; backpressure rejects excess work with 503
rather than allowing unbounded thread growth.

## Load evidence

The ordinary Rust suite compares one-worker and eight-worker results across
128 concurrent intake receipts, 4,000 fusion candidates, 750 events across 24
simulation scenarios, 6,000 replay events, and 24 concurrent read-handler
clients. The deep test processes 120,000 events across 40,000 entity partitions,
runs both one-worker and eight-worker paths, and requires identical transitions
and closing fingerprints. On the pre-publication Apple Silicon development
machine it passed in 27.25 seconds in an unoptimized test build. That number is
evidence for this machine and source state, not a production SLO or
cross-platform benchmark.

Run the deep case explicitly:

```sh
scripts/test-v2-deep.sh
```

For an auditable mixed dashboard/replay/paper HTTP burst, run
`python3 scripts/load-audit.py` while the local fictional API is available. It
writes status counts, throughput, latency percentiles, failures, bounds and
limitations as JSON under `audits/generated/`.

Future load audits must record commit, dirty flag, hardware, OS, compiler,
profile, event cardinality, entity/field distribution, worker count, elapsed
time, memory high-water mark, errors, and result fingerprints. Production
budgets will be set only after representative connector, RDF, Parquet, and S3
implementations exist.

## Work in now

- Add memory and CPU measurements to a machine-readable load audit.
- Add ingestion saturation, quarantine-storm, slow-client, and restore load tests.
- Add property tests for arbitrary scheduling and equal-time ordering.
- Model source freshness, corroboration, jurisdiction, and field-specific
  confidence as explicit arbitration inputs after their policies are reviewed.

