# Integrated implementation plan

This plan works the large pieces into the product in dependency order. A phase
is complete only when its acceptance evidence exists; dates and velocity are not
substitutes for passing gates.

Current status: the public v0.2 tag is preserved, the semantic baseline is
published, and the first dependency-free Rust Phase 2 slice is implemented with
Jenkins CI, bounded concurrency, field fusion, quality quarantine, replay,
simulation, restore, and audit tests. Phase 1 remains open for a permanent
namespace and pinned full RDF/OWL toolchain. Argo, S3, production connectors,
ML training, and the portfolio frontend have not been promoted or implemented.

## Phase 0 — preserve and publish the baseline

Deliverables:

- local Git repository with an identifiable v0.2 reference commit/tag;
- v0.2 launch/test instructions and its existing 22-test baseline;
- v2 architecture/ontology change in a separate commit;
- GitHub visibility, license, security policy and protected-main decision;
- no credentials, generated data or licensed content in history.

Exit evidence: clean secret scan, 50-test suite, semantic audit baseline, remote
URL and immutable v0.2 tag. Publishing waits only on owner GitHub authentication,
repository visibility and license choices.

## Phase 1 — semantic and contract kernel

Deliverables:

- accepted persistent ontology namespace and ADR;
- pinned RDF/SHACL/SPARQL validation toolchain in CI;
- canonical envelope, manifest and fingerprint specifications;
- fictional-day dataset/query goldens and negative fixtures;
- control matrix, threat model and schema-evolution policy.

Exit evidence: ontology parses, SHACL conforms, every competency query has a
golden result, malformed/unsafe fixtures fail for the expected reason, and all
artifacts have reviewed hashes.

## Phase 2 — Rust intake/replay vertical slice

Create one Rust workspace with small crates rather than early microservices:

```text
crates/domain       typed IDs, time, envelopes, errors, fingerprints
crates/ontology     term bindings and validation interfaces
crates/archive      local object store, receipts, manifests, verification
crates/intake       connector/parser lifecycle, quarantine and checkpoints
crates/fusion       per-field source arbitration and conflict lineage
crates/replay       event tape, state reducers, checkpoints and time travel
crates/secrets      projected secret references, redaction and memory clearing
crates/simulation   clock, scenario, policy, execution model and recorder
crates/api          orchestration and read-only HTTP boundary
```

The first connector reads a fictional local/API fixture and proves the complete
path: receipt → raw archive → parse → canonical event → SHACL/control checks →
event tape → semantic state → explanation → simulation → audit bundle.

The guided UI now sends fictional observations through the same path into a
UTC-partitioned intake inbox. Accepted inbox records do not mutate the sealed
event tape; review-and-publish remains a separate phase. The next connector is
an Alpaca SIP WebSocket adapter using the same envelope and projected-secret
boundary, with no broker/order capability.

Exit evidence: repeated runs produce identical manifests/state/results; restore
into a clean directory reproduces the same closing fingerprint; hostile input
tests enforce destination/resource/quarantine controls.

## Phase 3 — portfolio frontend

Deliverables:

- React/TypeScript/Vite application using static fictional contracts first;
- timeline player, evidence/state inspector and manifest/audit view;
- structured question bar for state-at-time and why-state intents;
- generated API types, accessibility and Playwright golden flows.

Then replace static fixtures with the Rust read-only API without changing the UI
domain contract. No config mutations or paper controls appear in the public UI.

Exit evidence: a reviewer can replay the day, inspect why a state changed, trace
to source/config/code fingerprints, compare a deterministic scenario and verify
the audit—all from a shareable URL.

## Phase 4 — object storage and operations

Deliverables:

- S3-compatible adapter behind the proven local storage traits;
- UTC receipt partitions, Parquet/Zstandard analytical parts and browser
  projections;
- checksum/versioning/retention/restore behavior;
- structured telemetry, SLO candidates, alerts and runbooks;
- container/SBOM/signature pipeline and dev GitOps deployment.

Exit evidence: local and S3 restores are semantically identical, failure
injection leaves no published partial manifest, rollback works, and a timed clean
restore is recorded.

## Phase 5 — prediction baseline and simulation lab

Deliverables:

- Python point-in-time dataset builder and dataset/model-card schemas;
- naive and simple statistical/tree baselines before heavy models;
- walk-forward/holdout evaluation, leakage tests and drift/skew checks;
- richer Rust latency, missing-data and paper-fill simulation assumptions;
- UI scenario comparison and model-card views.

Exit evidence: training is reproducible from an immutable manifest, features are
available by knowledge time, simple baselines are reported, limitations are
visible, and no prediction path can directly reach an action identity.

## Phase 6 — isolated hosted demo

Deliverables:

- static frontend plus scale-to-zero/small read-only API;
- fictional or redistribution-safe data only;
- separate account/namespace/bucket/identity from private and paper systems;
- TLS, CSP/CORS, rate/request limits, abuse monitoring and cost budget;
- guided public walkthrough and portfolio release notes.

Exit evidence: public-data review, security scan, demo-to-paper reachability denial,
load test, restore/rollback drill and a release audit bundle.

## Phase 7 — prospective paper evaluation

This begins only by separate approval. Add an isolated Alpaca paper adapter,
account attestation, hard caps, health/freshness/spread/session checks,
idempotency/reconciliation and kill switch. Observe a prospective period before
any automation. No margin, shorting, options or live orders.

Exit evidence: approved exact rules/caps, paper-only network/identity proof,
failure-injection tests, prospective evaluation and owner sign-off. Live trading
is not an extension of this phase; it would require a new security/governance
program.

## Cross-cutting definition of done

Every change includes:

- ontology/data/API/config and migration impact;
- actual observations separated from derived claims;
- occurrence, publication, receipt/knowledge and computation times;
- code/config/ontology/shapes/runtime/data/model fingerprints as applicable;
- unit, regression, integration, security and audit evidence proportional to risk;
- public-data/license/privacy and secret review;
- rollback/forward and restore implications;
- documentation and a fictional acceptance fixture.

## Work in now: immediate backlog

1. Decide the permanent ontology namespace, software license, branch-protection
   policy, and pinned RDF/OWL/SHACL/SPARQL CI image.
2. Add negative correction, late-arrival, crash-injection, quarantine-storm,
   saturation, slow-client, and restore-load fixtures.
3. Write the RDF-engine, Parquet/Zstandard, and S3 adapter ADRs; retain the
   immutable local adapter as the reference oracle.
4. Build the read-only React/TypeScript portfolio UI against the current API and
   fictional contracts, including timeline, evidence, fusion, and audit views.
5. Add signed container/SBOM delivery in Jenkins. Add Argo only after an
   isolated development cluster and immutable image promotion exist.
6. Start the point-in-time dataset builder only after the canonical event tape
   and correction semantics pass the Phase 1 promotion gate.

