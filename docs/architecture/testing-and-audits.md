# Testing and audit strategy

## Goal

Tests establish behavioral evidence; audits package that evidence with scope,
versions and limitations. Neither proves that a source statement is true or a
strategy will be profitable.

## Test portfolio

| Layer | Required tests |
| --- | --- |
| Python v0.2 | Existing unit/regression suite; config and evidence safety |
| Ontology | Turtle/TriG parse, OWL profile, SHACL conformance, competency-query goldens, forbidden-term checks |
| Rust core | Unit, property, boundary, error-path, concurrency and deterministic serialization tests |
| Connectors | Contract fixtures, rate limits, retries, pagination, resume, duplicates, corrections and quarantine |
| Storage | Hash verification, atomic manifests, local/S3 equivalence, partial writes, restore and retention behavior |
| Replay/state | Ordering, late data, checkpoint/delta identity, rewind/forward, rule guards and reproducibility |
| Simulation | Seed determinism, no-look-ahead, clock behavior, latency/slippage/failure models and baseline comparisons |
| ML | Point-in-time joins, leakage, split integrity, missingness, drift, calibration, subgroup/error analysis and reproducibility |
| Explanation | Intent routing, read-only plans, evidence completeness, time scoping, ambiguity and adversarial source text |
| Frontend | Component, accessibility, browser E2E, playback, visual regression and degraded-network behavior |
| Security | Secret scanning, dependency/SBOM, image/signature, authorization, parser fuzzing and input limits |
| Operations | Deployment smoke, rollback, backup/restore, disaster recovery, load, alert and runbook drills |

## Determinism contract

Tests pin canonical serialization, event ordering, state fingerprints, query
results and simulation results. Deterministic test IDs, clocks and random seeds
are injected. Wall clock, network and filesystem enumeration are never implicit
inputs. A changed baseline requires a reviewed explanation and updated lineage,
not a blind snapshot refresh.

## Test data policy

- Small committed fixtures are fictional and labeled in the record and UI.
- Licensed or personal data never enters Git or public CI logs.
- Generated fixtures retain their generator fingerprint and seed.
- Production-derived fixtures require an approved de-identification and
  redistribution review.
- Corrupt, oversized and adversarial fixtures are kept for parser/security tests
  with clear harmless provenance.

## CI tiers

1. **Pull request, fast:** Python tests, ontology parse/SHACL/query goldens, Rust
   format/lint/unit tests, frontend lint/type/unit tests, secret and license scan.
2. **Merge, integration:** connector contracts, local object archive, full-day
   replay, browser E2E, container/SBOM/signature checks.
3. **Scheduled, deep:** property/fuzz/soak tests, S3-compatible integration,
   restore drill, drift checks, dependency audit and performance regression.
4. **Release candidate:** clean-environment rebuild, deterministic audit bundle,
   staging deployment, rollback test and manual evidence review.

Flaky tests are defects. Quarantine requires an owner, issue, expiration date and
visible non-blocking status; it must not silently disappear from reports.

## Audit evidence

Every CI and operational audit records:

- scope and control identifiers;
- source commit, dirty-state flag and build identity;
- test code, config, ontology, shapes, runtime and dependency fingerprints;
- input manifests and result hashes;
- start/end UTC times and executing agent;
- pass, fail, warning, accepted limitation or not-applicable status;
- redacted logs and links to immutable artifacts;
- reviewer and approval when a promotion gate is involved.

Audit reports are append-only. A superseding report links to the report it
replaces. Failures remain visible after remediation.

## Initial control families

- `MR-DATA`: receipt, integrity, deduplication, time and retention.
- `MR-SEM`: ontology, SHACL, claim status and evidence lineage.
- `MR-REP`: deterministic ordering, replay, checkpoint and restore.
- `MR-ML`: dataset cutoff, leakage, evaluation, drift and model promotion.
- `MR-DEC`: decision/risk separation, paper-only controls and authorization.
- `MR-SEC`: secrets, identity, authorization, supply chain and input safety.
- `MR-OPS`: deployment, SLO, incident, backup and disaster recovery.
- `MR-DEMO`: fictional labels, licensing, privacy and public-demo isolation.

## Work in now

- Keep the v0.2 suite intact as a permanent regression baseline.
- Add standard-library repository safety and manifest tests immediately.
- Add RDF parser, SHACL and SPARQL golden checks to CI using pinned tooling.
- Define the first fictional-day expected event, state and simulation hashes.
- Make every vertical slice finish with an audit bundle and restore/replay check.
- Add test evidence fields to every future implementation issue and pull request.

## Promotion gates

No connector, state rule, model, deployment or paper automation advances when a
required control fails. Exceptions are time-bounded, documented, reviewed and
never permitted for secrets, look-ahead, missing provenance or execution-mode
separation.

