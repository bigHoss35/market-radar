# Market Radar ontology-first v2

This directory is the conceptual foundation for Market Radar v2. It is
side-by-side with the working Python v0.2 application; it does not replace or
modify the current runtime.

All example organizations, sources, observations, prices, predictions,
decisions, and order intents are fictional. Research priority and prediction
outputs are not recommendations, estimates of profit, or authorization to
trade. The current operational model contains paper execution only.

## Files

- `market-radar-core.ttl` — OWL 2 DL domain meaning and relationships.
- `market-radar-shapes.ttl` — SHACL Core operational constraints.
- `market-radar-ui.ttl` — UI forms, fields, widgets, and timeline hints that
  reference SHACL shapes without changing domain semantics.
- `market-radar-security-master.ttl` — provider-independent legal entities,
  roles, instruments, listings, time-bounded symbols, and assertion patterns.
- `market-radar-truth-surface.ttl` — provisional field and identity projections,
  candidate claims, arbitration decisions, disagreement, and immutable snapshots.
- `market-radar-intraday.ttl` — feeds, sessions, quote context, sequences,
  corrections, halts, bounded gap-recovery activities, sealed external replay
  publications, freshness, spread, liquidity, and volatility states.
- `market-radar-data-products.ttl` — rebuildable raw, canonical, UI, ML, and
  replay products with target encoding, compression, and UTC partition profiles.
- `market-radar-machine-learning.ttl` — point-in-time feature/label rows,
  chronological splits, pooled and gated model scopes, bounded walk-forward
  autotuning, sealed external replay materialization, separately partitioned
  matured labels, identity-first daily coordination, model cards, and
  prediction-to-action isolation.
- `market-radar-paper-simulation.ttl` — broker-isolated fake-cash accounts,
  automatic strategy proposals, risk decisions, modeled fills, portfolios, and
  end-of-day evaluations.
- `market-radar-regimes.ttl` — orthogonal session, trend, volatility,
  liquidity, breadth, drawdown, and data-sufficiency states with configurable
  boundaries, peer scopes, replay frames, and point-in-time-safe ML labels.
- `market-radar-objectives.ttl` — explicit minimize, maximize, and target
  objectives; constraints; simulation-only algorithm deployments; and
  auditable ensemble, cascade, Pareto, voting, and veto coordination.
- `taxonomies/*.ttl` — modular SKOS vocabularies for entity, instrument,
  relationship, event, market, uncertainty, and NAICS sector navigation.
- `docs/taxonomy-registry.md` — standards mapping, licensing, versioning, and
  taxonomy change-control policy.
- `docs/competency-questions.md` — semantic acceptance criteria.
- `docs/regime-modeling.md` — deterministic intraday modeling, replay, ML, and
  multi-algorithm coordination contract.
- `examples/fictional-demo.trig` — fictional named graphs covering intake,
  quality validation, field fusion, evidence, state, prediction, decision,
  simulation, and paper-only intent.
- `queries/*.rq` — executable SPARQL representatives of the competency
  questions.

The namespace `https://example.org/market-radar/` is deliberately provisional.
Replace it with an owned, persistent HTTPS namespace before publishing a stable
ontology release.

## Design commitments

1. Observations, claims, semantic states, decisions, and actions are different
   resources.
2. Occurrence, publication, receipt/first-seen, computation, and validity time
   remain distinct.
3. A replay at knowledge time K cannot use evidence first seen after K.
4. Raw source artifacts and every fetch receipt are immutable. Semantic
   canonicalization never deletes receipts.
5. Every derived output identifies its generating activity and the exact code,
   configuration, ontology, shape set, runtime, data, rule, and model artifacts
   used when applicable.
6. Fingerprints are lowercase SHA-256 identifiers. Secret values never enter
   graphs, logs, manifests, configuration snapshots, or examples.
7. Predictions begin as unverified derived claims. Evaluation and promotion are
   separate, provenance-bearing activities.
8. Simulation defaults to a knowledge-time clock and deterministic seed so
   historical evaluation cannot silently look ahead.
9. SHACL supplies closed-world operational validation. OWL remains an
   open-world semantic model and is not used to execute arbitrary numeric rules,
   machine learning, or state-machine code.
10. UI projections and forms are rebuildable views over the semantic contract,
    not the authoritative record.
11. Intake quality reports and findings are immutable provenance-bearing data;
    rejected records remain archived but cannot contribute canonical events.
12. Field fusion is a versioned, per-field policy activity. It preserves every
    candidate, conflict, selected observation, and unresolved outcome; a fused
    projection is a derived best-available claim, not objective truth.
13. State transitions are valid only when their evidence, declared state atom,
    entity, knowledge time, and fingerprints satisfy the state-machine and
    SHACL contracts.
14. A company, security, listing, and ticker assignment are different things.
    External asset records and classifications enter as evidence-bearing claims.
15. A truth-surface snapshot is a policy-governed projection of supportable
    belief, never an assertion of objective truth. Conflicting claims remain.
    Identity resolution retains the provider subject and must select no entry
    when evidence is ambiguous, missing, or unavailable at the knowledge cutoff.
16. The UI and ML tables are disposable projections over the same immutable
    event tape. Both preserve knowledge time and rebuild lineage.
17. Automated strategy actions are allowed only inside a broker-isolated local
    simulator until separate prospective paper-trading gates are satisfied.
    The simulator is cash-only, long-only, and options-free.
18. Intraday condition is a vector of orthogonal semantic dimensions, not one
    overloaded bull/bear label. Every component is independently explainable.
19. State boundaries are versioned configuration with entry, exit, persistence,
    and data-sufficiency rules. A label is descriptive evidence at knowledge
    time K, not a forecast, recommendation, or claim of profit.
20. Policy precedence is explicit: an approved instrument override may refine a
    behavioral peer policy, which may refine a taxonomy or market default.
    Earlier policies and assessments remain reproducible after a change.
21. ML features and future labels are separate artifacts. Feature rows preserve
    knowledge time; a future label is available only after its declared horizon
    matures, preventing silent look-ahead leakage.
22. Algorithms expose objectives, constraints, applicable states, estimates,
    proposals, and realized evaluations. Coordination is a separate policy;
    safety and liquidity vetoes outrank opportunity proposals.
23. Every algorithm deployment in this conceptual release is local simulation
    only and requires external routing to be false. Coordination cannot weaken
    the independent cash-only, long-only simulation risk gate.
24. The first prediction model is pooled across eligible securities. Dedicated
    security models remain disabled until minimum history, quality, drift,
    out-of-sample improvement, and human-review gates all pass.
25. Autotuning explores only a bounded reviewed search space, cannot inspect the
    sealed holdout, and can register only an experimental challenger. It cannot
    promote a model or turn a prediction into an action.
26. Automatic daily observation requires a fresh identity snapshot covering the
    full watchlist. The session preserves that exact snapshot lineage, and
    training-data materialization begins only after replay and audit sealing.
    Coordination cannot start model training, action conversion, broker
    routing, or orders.

## Why OWL and SHACL are separate

OWL says what a `StateAssessment`, `Observation`, or `Listing` means and which
relationships are logically valid. OWL follows the open-world assumption: the
absence of a value does not prove that the value does not exist.

SHACL validates concrete records under operational expectations. For example,
the OWL model says a state assessment relates an entity and a semantic state;
the SHACL shape requires exactly one of each, a generating activity, valid time,
and lineage. UI forms read the same shapes for cardinality, datatype, range, and
constraint information, then add presentation hints from `market-radar-ui.ttl`.

The security-master model treats each SEC or Alpaca snapshot as a distinct
`ProviderSecurityMasterSnapshot`. `AlpacaAssetRecord` is an immutable source
artifact, not a security or company. `IdentityResolutionDecision` groups
eligible records only at a knowledge-time cutoff; its
`FieldArbitrationDecision` children retain every source value and explicitly
label agreement, single-source support, conflict, or unknown. Run
`queries/identity-field-arbitration.rq` to inspect that lineage.

## Guided Protégé walkthrough

1. Install a current Protégé Desktop release from the official Protégé project.
2. Open `ontology/market-radar-core.ttl`.
3. In **Active Ontology**, inspect the ontology IRI, version IRI, and imports for
   PROV-O, SKOS, and OWL-Time. If imports cannot be downloaded, configure a local
   catalog or work offline; do not remove the imports from the source model.
4. Open **Entities → Classes** and expand these branches:
   - `DomainEntity` for issuers, securities, listings, venues, and events.
   - `InformationArtifact` for sources, observations, claims, configurations,
     models, simulations, tests, audits, and manifests.
   - `prov:Activity` for ingestion, computation, state transition, inference,
     decision, execution, testing, and audit activities.
5. Select `Observation` and `Claim`. Confirm that they are disjoint and that
   `ResearchPriorityClaim`, `PredictionClaim`, and `StateAssessment` are derived
   claims rather than observations.
6. Select `Listing`. In the description pane, inspect its qualified cardinality
   restrictions: one `listingOf` security and one `listedOn` market venue.
7. Select `StateAssessment`. Confirm its restrictions for one `stateOf` entity,
   one `assertsState`, and one generating `StateAssessmentActivity`.
8. Select `PaperOrderIntent`. Confirm the OWL `hasValue` restriction requiring
   `PaperExecutionMode`. There is no live execution individual or endpoint in
   this conceptual release.
9. Select `PredictionClaim`. Read its definition: a time-bounded model output is
   not automatically a fact, recommendation, or authorization.
10. Select `SimulationScenario` and the `KnowledgeTimeClock` individual. Confirm
    that simulation time is explicitly modeled rather than inferred from event
    timestamps.
11. Run **Reasoner → HermiT → Start reasoner**. Inspect inferred hierarchies and
    confirm that the ontology remains consistent. HermiT checks OWL semantics;
    it does not run SHACL constraints.
12. Open `market-radar-shapes.ttl` separately to inspect operational constraints.
    Protégé can display the RDF resources, but use a SHACL engine for validation.
13. Inspect `examples/fictional-demo.trig` in an RDF dataset tool that preserves
    named graphs. TriG separates configuration, identity, sources, ingestion,
    derived knowledge, and simulation/audit evidence.
14. Inspect `DataQualityReport`, `FieldArbitrationRule`,
    `FusedFieldProjection`, and `StateTransitionActivity`, then run the quality,
    fusion-lineage, and transition-history competency queries.
15. Open `market-radar-security-master.ttl` and inspect `LegalEntity`,
    `ShareClass`, `SymbolAssignment`, and `ClassificationAssertion`.
16. Open `market-radar-truth-surface.ttl` and follow `IdentityResolutionDecision`
    to its provider snapshots and `FieldArbitrationDecision` children. Compare
    the retained provider records, agreement status, selected provider, policy,
    and knowledge cutoff.
17. Open `market-radar-paper-simulation.ttl`. Confirm that
    `brokerRoutingPermitted` is constrained to false in SHACL and that the
    end-of-day result retains accepted and rejected action counts.
18. Open `market-radar-regimes.ttl`. Inspect `RegimeStateVector`, the seven
    state dimensions, `BoundaryPolicy`, `PolicyBinding`, and
    `BehavioralPeerGroup`. Confirm that states, thresholds, and metric values
    are different resources.
19. Follow `RegimeAssessment` through `appliedBoundaryRule`, `usedMetricValue`,
    configuration, code, and activity provenance. Confirm that
    `DataSufficiencyState` is represented beside market-condition dimensions.
20. Open `market-radar-objectives.ttl`. Inspect `OptimizationObjective`,
    `ObjectiveConstraint`, `AlgorithmProposal`, `CoordinationPolicy`, and
    `ProposalConflict`. Confirm that proposal generation, coordination, vetoes,
    independent
    risk validation, and realized evaluation are separate stages.
21. Run `regime-state-vector.rq` and `algorithm-coordination.rq` over the
    fictional TriG dataset to see the exact boundaries behind a state vector
    and the risk-first resolution of competing simulated proposals.
22. Open `market-radar-machine-learning.ttl`. Follow a `TrainingExample` from
    feature knowledge time to future label maturity, then inspect
    `ChronologicalSplit`, `AutotuningPolicy`, `ModelCard`, and
    `SecuritySpecificModelGate`. Confirm that automatic promotion and
    prediction-to-action authority are false.

## Acceptance workflow

The repository's standard-library tests check that required ontology artifacts
exist, contain the expected safety boundaries, expose all query files, and keep
the v0.2 test suite passing. A full ontology CI job should additionally:

1. Parse every Turtle, TriG, and SPARQL file.
2. Run an OWL 2 DL profile and consistency check.
3. Validate the fictional dataset against `market-radar-shapes.ttl` with RDFS
   subclass inference enabled.
4. Execute every query and compare selected results with committed golden
   expectations.
5. Verify canonical RDF fingerprints and namespace/version invariants.
6. Reject credentials, secret-like values, non-fictional demo endpoints, and
   non-paper execution concepts.

No RDF library is added to the Python v0.2 application. CI validation tools are
build-time tooling and should run in pinned containers with recorded digests.

## Storage and replay boundary

The ontology governs storage without requiring all high-volume samples to be RDF.
Raw bytes remain content-addressed in object storage. Canonical event tapes,
features, and time series may use columnar files. Every partition and file has an
RDF-described manifest, schema, fingerprint, time coverage, source lineage, and
configuration. RDF/SPARQL provides the semantic and explanatory index; manifests
connect that index to immutable physical artifacts.

A day replay starts from a fingerprinted checkpoint and applies ordered deltas.
The same canonical event tape is the input contract for Rust simulation and
Python model training, with knowledge-time release fields preserved to prevent
look-ahead leakage.

The data-product ontology declares Gzip for raw archives and Zstandard with
JSON Lines or Parquet for canonical/UI/ML targets according to read pattern.
Those are target contracts, not a claim that the current dependency-free Rust
slice already compresses data. Its committed `mrcdc-v1` artifacts remain
uncompressed until a codec dependency, compatibility plan, decompression limits,
and migration tests pass review.

## Next review gates

Before implementation commits to a graph database, object-store vendor, Rust RDF
library, ML framework, or frontend form library, review:

- Competency-question coverage and missing domain concepts.
- Cardinalities and constraints that may be too strict or too weak.
- Point-in-time identity and correction semantics.
- Prediction targets, horizons, evaluation protocols, and leakage controls.
- Simulation clock, event ordering, and deterministic replay semantics.
- Archive retention, licensing, audit, and public-demo policy.
- SHACL-to-UI mapping and natural-language explanation boundaries.
