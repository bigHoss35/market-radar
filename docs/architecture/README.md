# Market Radar v2 architecture program

Status: semantic baseline plus the first Rust vertical slice. The working Python
v0.2 application remains preserved by the `v0.2` tag.

Market Radar v2 is an ontology-governed, replayable market-intelligence system.
Its first public demonstration must be fictional or redistribution-safe,
read-only, reproducible, and able to explain every state, prediction, decision,
and paper-only action intent.

## Target system

```text
Authorized sources
  APIs | filings | news | social | licensed audio | bulk files
                         │
                         ▼
Rust intake and provenance plane
  fetch → receipt → raw archive → parse → normalize → validate → canonicalize
                         │
              ┌──────────┴──────────┐
              ▼                     ▼
Immutable object archive      Semantic metadata/index
raw + columnar + manifests    OWL/SHACL/PROV-O/SKOS/SPARQL
              │                     │
              └──────────┬──────────┘
                         ▼
Rust replay, state-machine, and simulation kernel
  knowledge-time event tape → checkpoints → deltas → semantic states
                         │
            ┌────────────┴────────────┐
            ▼                         ▼
Python ML plane                 Rust serving API
training/evaluation             replay, queries, explanations
            │                         │
            └──── versioned outputs ──┤
                                      ▼
                           React/TypeScript UI
                    timeline | evidence | simulation | NL query
```

## Non-negotiable contracts

- Source bytes and receipts are immutable.
- Canonicalization is reversible and preserves all source lineage.
- Occurrence time and knowledge time are distinct.
- Every derived artifact has code, configuration, ontology, shape, runtime,
  data, rule, and model fingerprints where applicable.
- Prediction is distinct from observation, recommendation, decision, and action.
- Historical evaluation releases inputs on knowledge time, preventing silent
  look-ahead.
- UI projections are disposable and rebuildable.
- Credentials remain in an external secret store and are never placed in Git,
  RDF, logs, manifests, SQLite, object names, or chat.
- The public demonstration contains no live-trading capability or non-public
  licensed data.

## Major workstreams

| Workstream | Design now | First implementation | Promotion gate |
| --- | --- | --- | --- |
| Ontology | Competency questions, OWL, SHACL, UI metadata | Validate fictional TriG and queries | OWL consistency and query goldens |
| Intake | Universal envelope and connector lifecycle | Fictional file/API connector in Rust | Contract, retry, quarantine, and replay tests |
| Archive | UTC partitions, manifests, retention classes | Local object-store adapter | S3 integration, restore drill, cost review |
| State/replay | Ordering and knowledge-time semantics | Deterministic Rust reducer | Byte-identical replay across runs |
| Simulation | Scenario, clock, seed, event tape, result | Rust single-day simulator | No-look-ahead and baseline comparison audits |
| Prediction | Target, horizon, dataset, model, evaluation | Python baseline model | Holdout and prospective paper evaluation |
| Explanation | Query interpretation and provenance answer | Read-only template-based queries | Citation completeness and adversarial tests |
| Frontend | React/TypeScript component and API contracts | Read-only replay portfolio demo | Accessibility, browser, performance, E2E tests |
| CI/CD | Jenkins CI and Argo CD GitOps split | CI on every pull request | Signed immutable image and staged approval |
| Operations | SLOs, telemetry, backup, restore, incident plan | Local structured telemetry | Staging load test and disaster-recovery drill |
| Security | Threat model, secrets, RBAC, supply chain | Secret scanning and least-privilege demo | External review before any sensitive source |
| Governance | Licensing, retention, model cards, audit evidence | Fictional/public-safe policy | Explicit promotion approval |

## Detailed specifications

- [Integrated implementation plan](implementation-plan.md)
- [Data contracts and storage](data-contracts-and-storage.md)
- [Archive and audit](archive-and-audit.md)
- [Testing and audits](testing-and-audits.md)
- [Simulation and prediction](simulation-and-prediction.md)
- [Natural-language explanations](natural-language-explanations.md)
- [Frontend](frontend.md)
- [CI/CD and operations](cicd-and-operations.md)
- [Security and guardrails](security-and-guardrails.md)
- [Governance, GitHub and hosting](governance-and-hosting.md)
- [Rust vertical slice](rust-vertical-slice.md)
- [Data quality, fusion, and concurrency](data-quality-fusion-and-concurrency.md)

## Repository boundaries

```text
market_radar/          Python v0.2 reference application
config/                Versioned v0.2 defaults and fictional v2 policies
crates/                 Dependency-free Rust v2 vertical-slice workspace
ontology/              OWL, SHACL, UI metadata, examples, SPARQL
docs/architecture/     Reviewed v2 specifications and decisions
archives/              Archive contract, manifests, tiny fictional fixtures
audits/                Policies and committed deterministic baselines
tests/                 Standard-library regression and safety tests

# Added in later phases
ml/                     Python training and evaluation package
web/                    React/TypeScript frontend
deploy/                 Container and Kubernetes/GitOps definitions
```

Large raw, canonical, derived, and projection data never belongs in Git. The
repository contains schemas, manifests, fingerprints, generators, and tiny
fictional fixtures only.

## Delivery sequence

1. **Semantic baseline:** approve competency questions, OWL, SHACL, examples,
   queries, archive contract, and safety constraints.
2. **Repository baseline:** initialize Git, connect GitHub, add pull-request
   checks, protect `main`, and publish a documented v0.2 tag.
3. **Rust kernel:** define strongly typed envelopes, fingerprints, event order,
   storage traits, state reducers, and deterministic simulation interfaces.
4. **Local vertical slice:** ingest a fictional day, validate it, replay it,
   explain one state transition, and run one deterministic simulation.
5. **Cloud-compatible storage:** implement S3-compatible objects and manifests,
   then prove local-to-object-store restore and replay equivalence.
6. **ML baseline:** build point-in-time datasets and a deliberately simple
   baseline before complex models. Audit leakage, missingness, splits,
   delistings, latency, and rejected actions.
7. **Portfolio UI:** ship timeline playback, evidence graph, prediction/model
   cards, simulation comparison, audit explorer, and constrained natural-language
   explanations.
8. **Hosted demo:** deploy only fictional or redistribution-safe read-only data.
9. **Prospective paper evaluation:** require explicit rules and review before any
   automation. Live execution remains a separate future security and governance
   program.

## Architectural decision records

Material choices should be recorded in `docs/architecture/decisions/` before
implementation. Required early decisions include:

- Persistent public ontology namespace.
- RDF/SPARQL engine and OWL/SHACL validation toolchain.
- Canonical event serialization and fingerprint canonicalization.
- Local and S3 object-store layout.
- Columnar schema and compression.
- Rust web/runtime stack.
- Python/Rust model artifact interface.
- Frontend graph, timeline, and form libraries.
- Kubernetes hosting and GitOps repository layout.
- Authentication and public-demo isolation.

Each decision records context, alternatives, evidence, decision, consequences,
rollback path, owner, date, and affected artifact fingerprints.
