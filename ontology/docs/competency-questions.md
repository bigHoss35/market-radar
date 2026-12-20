# Market Radar ontology competency questions

Status: initial conceptual acceptance criteria for ontology-first v2.

These questions define what the semantic model must be able to answer. They are
requirements, not claims that every data source or algorithm already exists.
All examples and acceptance data are fictional. Research priority is not a
prediction, profit estimate, or recommendation.

## Interpretation rules

- **Occurred at** means the time an event or observation applies to the world.
- **Published at** means the time the source says it released the information.
- **First seen at** means the earliest receipt time recorded by Market Radar.
- **Computed at** means the time a derived artifact was produced.
- **Valid at** means the interval for which an assertion or semantic state applies.
- **Known by T** includes only evidence first seen and computations completed no
  later than T.
- An **observation** records source-reported or measured information. A **claim**
  is an assertion that can be supported, contradicted, verified, or left
  unverified. They must never be conflated.
- Semantic deduplication may identify a canonical resource, but it must preserve
  every source artifact, receipt, and resolution decision.
- A complete explanation names the evidence, activities, agents, code,
  configuration, ontology, shape set, data, and model versions involved.

## Identity and point-in-time reference

- **CQ-ID-010:** At a knowledge-time cutoff, which provider snapshots were eligible, which identity cluster was selected, and which later corrections were excluded?
- **CQ-ID-011:** For each projected identity field, which source claim won by policy, did the sources agree or conflict, and which receipts preserve the non-selected values?

- **CQ-ID-001:** Which issuer issued a security at a specified time?
- **CQ-ID-002:** Which listing represented a security on a market venue at a
  specified time?
- **CQ-ID-003:** Which identifiers were valid for an issuer, security, or listing
  at a specified time?
- **CQ-ID-004:** Which ticker changes, delistings, splits, mergers, or other
  corporate actions affected a listing during an interval?
- **CQ-ID-005:** Which observations mention an ambiguous symbol, and which entity
  resolution decision connected each mention to a canonical entity?
- **CQ-ID-006:** Which identity assertions remain unresolved or disputed?
- **CQ-ID-007:** Which source-specific records were judged to describe the same
  domain entity without asserting unrestricted `owl:sameAs` identity?
- **CQ-ID-008:** Which time-bounded symbol assignment connected a ticker, listing,
  venue, and security at a specified knowledge time?
- **CQ-ID-009:** Which versioned taxonomy and source evidence supplied each
  entity, instrument, relationship, event, industry, or market classification?

## Source registry and intake

- **CQ-IN-001:** Which connector, connector version, and configuration retrieved
  a source artifact?
- **CQ-IN-002:** What request was made, when was it made, when was the response
  received, and what safe response metadata was retained?
- **CQ-IN-003:** What exact content hash, media type, byte length, and storage URI
  identify the archived payload?
- **CQ-IN-004:** Which ingestion attempts succeeded, failed, partially completed,
  retried, or entered quarantine?
- **CQ-IN-005:** What pagination cursor or stream checkpoint was committed after
  a retrieval?
- **CQ-IN-006:** Which records arrived late or out of event-time order?
- **CQ-IN-007:** Which parser and normalization activities converted a raw
  artifact into observations?
- **CQ-IN-008:** Which SHACL validation results prevented a candidate record from
  being published?
- **CQ-IN-009:** Which source records were edited, corrected, cancelled, deleted,
  or superseded, and when did Market Radar learn that?
- **CQ-IN-010:** Which licensing, retention, and redistribution policies apply to
  a stored source artifact?

## Ingestion data quality

- **CQ-DQ-001:** Which quality report was created for each receipt before its
  observations were admitted to the canonical event tape?
- **CQ-DQ-002:** Which byte, record-count, encoding, schema, timestamp,
  destination, completeness, and semantic checks passed or failed?
- **CQ-DQ-003:** Which failed control caused a receipt to be quarantined, and
  where are the retained raw bytes and immutable receipt?
- **CQ-DQ-004:** Which validator, SHACL shape set, code, configuration, runtime,
  and policy versions produced a quality result?
- **CQ-DQ-005:** Which quality thresholds are hard safety caps, and which may be
  tightened by configuration?

## Documents, filings, news, social, and audio

- **CQ-SRC-001:** Which filing, accession, exhibit, XBRL fact, or source document
  supports an observation?
- **CQ-SRC-002:** Which news articles are republications or syndicated versions of
  another article while remaining distinct source documents?
- **CQ-SRC-003:** Which social posts are originals, replies, quotes, reposts, or
  edits, and what platform-scoped identities were used?
- **CQ-SRC-004:** Which social statements are still unverified, and what
  corroborating or contradicting evidence exists?
- **CQ-SRC-005:** Which transcript segment was derived from which audio segment,
  stream session, and speech-recognition activity?
- **CQ-SRC-006:** What speech-recognition model, vocabulary, timing offsets,
  speaker attribution, and quality measurements apply to a transcript?
- **CQ-SRC-007:** What was the received time of a broadcast segment, what was its
  estimated aired time, and what uncertainty applies to that estimate?
- **CQ-SRC-008:** Which repeated broadcasts, advertisements, or summaries were
  clustered without losing their separate receipts?

## Observations, claims, and evidence

- **CQ-EV-001:** Which actual observations were available about an entity at a
  knowledge cutoff?
- **CQ-EV-002:** Which source artifact and retrieval receipt support each
  observation?
- **CQ-EV-003:** Which claims were reported by a source and which were derived by
  Market Radar?
- **CQ-EV-004:** Which evidence supports a claim, which evidence contradicts it,
  and which evidence is merely related?
- **CQ-EV-005:** What verification status and source-authority classification
  applies to a claim?
- **CQ-EV-006:** Which apparently duplicate observations were canonicalized, and
  which distinct receipts remain attached to them?
- **CQ-EV-007:** Which claims changed status because later evidence arrived?
- **CQ-EV-008:** Which information was missing or unknown rather than measured as
  zero?
- **CQ-EV-009:** Which classification or research-priority claims were computed
  from a specified set of observations?
- **CQ-EV-010:** Why does Market Radar currently believe a specified claim?

## Entity-field fusion and arbitration

- **CQ-FUSE-001:** Which observations from different sources supplied candidate
  values for the same entity field at knowledge time K?
- **CQ-FUSE-002:** Which versioned field policy ranked those source kinds, and
  which deterministic tie-break selected the projected value?
- **CQ-FUSE-003:** Which candidate observation was selected, which alternatives
  were retained, and did their values conflict?
- **CQ-FUSE-004:** Which projected fields remained unresolved because policy
  could not safely arbitrate a tie or because required evidence was absent?
- **CQ-FUSE-005:** Can the fused field be reproduced from the exact candidates,
  knowledge-time cutoff, policy, code, ontology, and configuration fingerprints?
- **CQ-FUSE-006:** Can a later correction or policy version produce a new
  projection without overwriting the earlier arbitration decision?

## Time, replay, and correction

- **CQ-TIME-001:** What did Market Radar know by time T, independent of facts that
  were published or discovered later?
- **CQ-TIME-002:** What state did every tracked entity have at valid time T using
  only information known by knowledge time K?
- **CQ-TIME-003:** Which observations occurred during a UTC day but were first
  seen on a later day?
- **CQ-TIME-004:** Which claims were recomputed after a configuration, code,
  ontology, shape, dataset, or model change?
- **CQ-TIME-005:** Can the opening snapshot plus ordered state deltas reconstruct
  the closing state for a UTC day?
- **CQ-TIME-006:** Which checkpoint was used to accelerate replay, and can it be
  independently rebuilt from prior events?
- **CQ-TIME-007:** What stable ordering rule resolves equal or uncertain source
  timestamps?
- **CQ-TIME-008:** Which source timestamp was preserved verbatim, and which
  normalization activity created the canonical UTC value?

## Semantic states and state machines

- **CQ-ST-001:** Which state-machine definition governs an entity type?
- **CQ-ST-002:** Which semantic state applied to an entity at valid time T and was
  known by knowledge time K?
- **CQ-ST-003:** Which transition rule and guard moved an entity from one state to
  another?
- **CQ-ST-004:** Which observations, claims, features, and prior state were used by
  a transition activity?
- **CQ-ST-005:** Which proposed transitions failed validation or were rejected by
  a guard?
- **CQ-ST-006:** Which state assessments are reported and which are derived?
- **CQ-ST-007:** Which configuration thresholds were effective for a transition?
- **CQ-ST-008:** Can a state history be reproduced with the same event ordering,
  code, configuration, and state-machine fingerprint?
- **CQ-ST-009:** Which state definition, rule, or guard version introduced a
  change in state behavior?

## Semantic regimes and intraday state vectors

- **CQ-REG-001:** Which session, trend, volatility, liquidity, breadth,
  drawdown, and data-sufficiency states composed an entity's state vector at
  valid time T and knowledge time K?
- **CQ-REG-002:** Which metric values, windows, normalizations, operators, and
  thresholds caused each component state to be selected?
- **CQ-REG-003:** Which entry, exit, hysteresis, persistence, and minimum-duration
  rules governed a state transition?
- **CQ-REG-004:** Did stale, gapped, or insufficient data prevent a market-state
  assessment from being admitted?
- **CQ-REG-005:** Which market, taxonomy, behavioral peer-group, or
  instrument-specific boundary policy was effective, and why did it win policy
  precedence?
- **CQ-REG-006:** Which evidence, fit interval, method, and membership score
  assigned an instrument to a behavioral peer group?
- **CQ-REG-007:** Can an earlier state vector be reconstructed after a boundary
  policy, peer membership, metric definition, or code version changes?
- **CQ-REG-008:** Which categorical encoding projects each semantic state into
  an ML feature, and which future label definition and maturity time prevent
  look-ahead leakage?
- **CQ-REG-009:** Which state dimensions were unknown or unavailable rather than
  silently imputed?
- **CQ-REG-010:** Which replay frame supplied the exact prior state, metrics,
  policies, code, configuration, and event-tape position used by a simulation
  step?

## Multi-objective algorithm coordination

- **CQ-OBJ-001:** Which algorithms were eligible in the current state vector,
  and which applicable or excluded states controlled eligibility?
- **CQ-OBJ-002:** Which metrics did each algorithm minimize, maximize, or target,
  with what horizon, priority, and weight?
- **CQ-OBJ-003:** Which hard and soft constraints bounded each objective set?
- **CQ-OBJ-004:** Which proposal and objective estimates did each algorithm emit
  at knowledge time K?
- **CQ-OBJ-005:** Which weighted, lexicographic, Pareto, voting, veto, or cascade
  coordination policy resolved competing proposals?
- **CQ-OBJ-006:** Which proposal was selected, rejected, or vetoed, and what
  explicit rationale and state evidence supported the decision?
- **CQ-OBJ-007:** Did an independent simulation risk or liquidity guardian veto
  an opportunity proposal before a simulated action was created?
- **CQ-OBJ-008:** Can every deployed algorithm prove that it ran in local
  simulation mode with external routing disabled?
- **CQ-OBJ-009:** How did realized objective values compare with pre-decision
  estimates and with the do-nothing baseline at end of day?
- **CQ-OBJ-010:** Can the interaction be reproduced from the exact event tape,
  state vector, code, configuration, objective set, coordination policy, clock,
  and seed fingerprints?

## Time series, features, and machine learning

- **CQ-ML-001:** Which entity and observed property does a time series describe?
- **CQ-ML-002:** Which source observations contributed to a time-series sample or
  window?
- **CQ-ML-003:** Which feature definition, window boundaries, missing-data policy,
  units, and normalization produced a feature value?
- **CQ-ML-004:** Which immutable dataset snapshot and split were used for a
  training or evaluation run?
- **CQ-ML-005:** Which code, runtime, dependencies, random seed, configuration,
  and input fingerprints produced a model artifact?
- **CQ-ML-006:** Which model artifact and feature values produced an inference?
- **CQ-ML-007:** Which model evaluations were prospective, holdout, paper-trading,
  or retrospective?
- **CQ-ML-008:** Which baseline, metrics, thresholds, costs, delays, and rejected
  orders were included in an evaluation?
- **CQ-ML-009:** Which model outputs remain candidate or unverified claims?
- **CQ-ML-010:** Which drift observations or validation failures prevent a model
  from being promoted?
- **CQ-ML-011:** Is the selected model pooled, peer-group, or security-specific,
  and which minimum-history, quality, drift, improvement, and human-review gates
  govern a narrower scope?
- **CQ-ML-012:** Which bounded candidates and walk-forward folds were evaluated,
  which candidate was selected, and do automatic promotion and
  prediction-to-action authority remain false?
- **CQ-ML-013:** Which sealed external replay packs, as-of identity resolutions,
  quality exclusions, configuration, and code fingerprints produced a private
  feature partition?
- **CQ-ML-014:** Which feature rows have labels that matured later, where are
  those labels stored separately, and which rows remain pending?
- **CQ-ML-015:** Which symbols were excluded because identity was unresolved,
  ambiguous, or not yet known at the observation's knowledge-time cutoff?
- **CQ-ML-016:** Which committed identity snapshot covered every configured
  symbol before a market observer was allowed to start?
- **CQ-ML-017:** Which session summary, sealed replay, and identity snapshot
  triggered each automatic private materialization?
- **CQ-ML-018:** Did the daily coordinator preserve false values for automatic
  model training, prediction-to-action, broker routing, and orders?

## Truth-surface projections and data products

- **CQ-TS-001:** Which candidate claims competed for a projected entity field at
  a specified knowledge-time cutoff?
- **CQ-TS-002:** Which policy selected the projected value, and which conflicting
  alternatives and uncertainty annotations were retained?
- **CQ-TS-003:** Can a prior truth-surface snapshot be reopened after later
  evidence or a policy change creates a new projection?
- **CQ-TS-004:** Which compact UI product projects a truth-surface snapshot, and
  from which canonical artifacts can it be rebuilt?
- **CQ-TS-005:** Which ML feature product is point-in-time safe, knowledge-time
  preserving, and bound to a feature-set version?
- **CQ-TS-006:** Which storage encoding, compression codec, and UTC partition
  dimensions govern each raw, canonical, UI, ML, and replay product?

## Intraday market context

- **CQ-MKT-001:** Which feed, listing, venue, session, exchange timestamp,
  provider timestamp, receipt time, and source sequence describe a quote?
- **CQ-MKT-002:** Which sequence gap, correction, cancellation, halt, auction, or
  stale-data condition affected an intraday observation?
- **CQ-MKT-003:** Which entitlement and coverage policy says whether a feed is
  single-venue, consolidated, delayed, or otherwise incomplete?

## Local fake-cash strategy simulation

- **CQ-SIM-001:** Which fictional starting cash, strategy, risk policy, fill
  model, event tape, and knowledge-time clock governed a simulation?
- **CQ-SIM-002:** Which automatic actions were proposed, accepted, rejected, or
  filled, and what evidence and rule version caused each outcome?
- **CQ-SIM-003:** Can the simulator prove that margin, shorting, options, and all
  broker routing were disabled?
- **CQ-SIM-004:** What cash, positions, liquidation value, transaction costs,
  profit/loss, return, and drawdown existed at end of day?
- **CQ-SIM-005:** How did the strategy compare with a do-nothing baseline under
  the same tape, cutoff, fill assumptions, and costs?
- **CQ-SIM-006:** Can the complete result be reproduced from fingerprints without
  consulting a mutable external source?

## Investigations, explanations, and decisions

- **CQ-DEC-001:** Which observations and claims caused an investigation to be
  opened or reprioritized?
- **CQ-DEC-002:** Which hypotheses were supported, contradicted, rejected, or left
  unresolved?
- **CQ-DEC-003:** Which research notes and source links were available when a
  decision was recorded?
- **CQ-DEC-004:** What explicit rationale and policy evaluation explain a
  decision?
- **CQ-DEC-005:** Which later evidence was unavailable and therefore excluded from
  the original decision replay?
- **CQ-DEC-006:** Why did Market Radar produce a specified action intent?
- **CQ-DEC-007:** Which human or software agent approved, rejected, or generated a
  decision?

## Natural-language retrieval

- **CQ-NL-001:** What typed intent, entity, time scope, and viewpoint were
  resolved from a user's question?
- **CQ-NL-002:** Was the interpretation unambiguous, unsupported, or in need of
  clarification, and which alternatives were considered?
- **CQ-NL-003:** Which allowlisted read-only template and bound parameters formed
  the executed query plan?
- **CQ-NL-004:** Which structured answer, evidence entities, source times and
  transformation activities support the rendered explanation?
- **CQ-NL-005:** Which parser/model, configuration, code, ontology, shapes and
  runtime versions produced the interpretation, plan and answer?
- **CQ-NL-006:** Can the answer be reopened at the exact knowledge-time replay
  position it describes?
- **CQ-NL-007:** Did an answer abstain when evidence, authorization or a supported
  intent was missing?
- **CQ-NL-008:** For voice input, which transcript segment and speech-recognition
  artifact produced the question text?

## Paper execution and future-safe extension points

- **CQ-EX-001:** Which paper-order intent was based on which decision, state,
  evidence, risk assessment, and market observation?
- **CQ-EX-002:** Which explicit paper authorization and confirmation applied to an
  intent?
- **CQ-EX-003:** Which configuration caps, quote freshness rules, spread limits,
  exposure limits, and ownership checks were evaluated?
- **CQ-EX-004:** Which paper order, fill, or rejection resulted from an intent?
- **CQ-EX-005:** Which uncertain submission outcomes were intentionally not
  retried?
- **CQ-EX-006:** Which positions and exposure values were known at the time of a
  paper-risk evaluation?
- **CQ-EX-007:** Can the active operational profile prove that only the paper
  execution environment is permitted?

The model uses generic execution concepts so a separately reviewed future module
can extend them. The current ontology examples, shapes, and application contain
only paper execution.

## Configuration, code, and reproducibility

- **CQ-PROV-001:** What configuration snapshot governed an ingestion,
  computation, decision, or action activity?
- **CQ-PROV-002:** What code artifact, commit, build, and runtime environment were
  used?
- **CQ-PROV-003:** What ontology release and SHACL shape-set release defined the
  semantics and constraints?
- **CQ-PROV-004:** What parser, connector, rule, feature, dataset, model, and UI
  projection fingerprints were used?
- **CQ-PROV-005:** Can every fingerprint be resolved to an immutable artifact or
  manifest?
- **CQ-PROV-006:** Which outputs were affected by a specified configuration or
  code version?
- **CQ-PROV-007:** Can a computation be reproduced without retrieving a mutable
  external source again?
- **CQ-PROV-008:** Which non-deterministic inputs, clock uncertainty, or external
  dependencies limit reproducibility?

## Storage, serving, and UI

- **CQ-UI-001:** Which SHACL shape defines the editable fields for an entity or
  configuration?
- **CQ-UI-002:** Which fields are required, read-only, secret references,
  enumerations, units, or bounded numeric values?
- **CQ-UI-003:** Which projection definition and version produced a UI artifact?
- **CQ-UI-004:** Which UTC partition and manifest contain a specified receipt,
  observation, state delta, or checkpoint?
- **CQ-UI-005:** Which UI timeline can display occurrence, publication, receipt,
  computation, and validity times without collapsing them?
- **CQ-UI-006:** Can the UI navigate from a state or decision to evidence, source
  receipts, activities, configuration, code, and model artifacts?
- **CQ-UI-007:** Can a projection be deleted and rebuilt from canonical events
  without losing authoritative information?

## Change capture and tiered retention

- **CQ-CDC-001:** Which stable semantic change was delivered by a source cursor,
  even if the delivery receipt was retried?
- **CQ-CDC-002:** Through which contiguous change has a source checkpoint been
  durably committed?
- **CQ-CDC-003:** Which configuration fingerprint governed the change envelope
  and checkpoint?
- **CQ-CDC-004:** Which hot, warm, and cold artifacts store a change, and which
  retention policy governs each artifact?
- **CQ-CDC-005:** Can a replay trace a stored change to its receipt, source
  observation, checkpoint, configuration, and UTC storage partition?

## Governance and portfolio safety

- **CQ-GOV-001:** Which data is fictional, licensed, redistribution-safe,
  confidential, or subject to deletion requirements?
- **CQ-GOV-002:** Which artifacts may appear in a public GitHub repository or
  hosted demonstration?
- **CQ-GOV-003:** Which validation or review gate is required before a rule,
  model, state machine, or execution policy is promoted?
- **CQ-GOV-004:** Which credentials or secret values are referenced indirectly
  and provably absent from artifacts, logs, graphs, and configuration snapshots?
- **CQ-GOV-005:** Which source or model limitation must be displayed with a
  derived result?

## Security and guardrails

- **CQ-SEC-001:** Which security control or guardrail applies to an artifact,
  activity, environment or promotion?
- **CQ-SEC-002:** Which invariant does a guardrail enforce, and can configuration
  tighten but not disable it?
- **CQ-SEC-003:** Which evidence, code, config and runtime produced the latest
  control evaluation?
- **CQ-SEC-004:** Which failed or missing control currently blocks promotion?
- **CQ-SEC-005:** Can the public demo prove it has no identity or network path to
  private archives or an Alpaca paper account?
- **CQ-SEC-006:** Can the current source prove that no live broker mode, adapter,
  endpoint or credential scope exists?
- **CQ-SEC-007:** Which intake artifacts were quarantined for destination,
  content, parser or resource-limit violations?
- **CQ-SEC-008:** Which natural-language requests were denied because a plan was
  mutating, unbounded, unauthorized or not allowlisted?

## Initial executable acceptance queries

The files in `ontology/queries/` provide executable representatives of these
questions against `ontology/examples/fictional-demo.trig`:

| Query | Primary competency questions |
| --- | --- |
| `state-at-time.rq` | CQ-TIME-002, CQ-ST-002 |
| `state-transition-history.rq` | CQ-ST-003, CQ-ST-004, CQ-ST-008 |
| `why-believed.rq` | CQ-EV-004, CQ-EV-010 |
| `why-action.rq` | CQ-DEC-004, CQ-DEC-006, CQ-EX-001 |
| `reproduce-computation.rq` | CQ-PROV-001 through CQ-PROV-007 |
| `day-replay.rq` | CQ-TIME-001, CQ-TIME-005 |
| `semantic-duplicates.rq` | CQ-ID-007, CQ-EV-006 |
| `config-impact.rq` | CQ-TIME-004, CQ-PROV-006 |
| `unverified-claims.rq` | CQ-SRC-004, CQ-ML-009 |
| `explanation-lineage.rq` | CQ-NL-001, CQ-NL-003 through CQ-NL-005 |
| `ingestion-lineage.rq` | CQ-IN-001 through CQ-IN-008 |
| `ingestion-quality.rq` | CQ-DQ-001 through CQ-DQ-004 |
| `field-fusion-lineage.rq` | CQ-FUSE-001 through CQ-FUSE-005 |
| `prediction-lineage.rq` | CQ-ML-004 through CQ-ML-009 |
| `ml-model-governance.rq` | CQ-ML-010 through CQ-ML-012 |
| `external-training-data-governance.rq` | CQ-ML-013 through CQ-ML-015 |
| `daily-ingestion-coordination.rq` | CQ-ML-016 through CQ-ML-018 |
| `simulation-reproducibility.rq` | CQ-TIME-001, CQ-TIME-005, CQ-ST-008 |
| `change-capture-lineage.rq` | CQ-CDC-001 through CQ-CDC-005 |
| `security-master-identity.rq` | CQ-ID-001 through CQ-ID-003, CQ-ID-008 |
| `identity-resolution.rq` | CQ-ID-005, CQ-ID-006, CQ-ID-008 |
| `identity-field-arbitration.rq` | CQ-ID-010, CQ-ID-011 |
| `taxonomy-classifications.rq` | CQ-ID-009, CQ-EV-003, CQ-EV-009 |
| `truth-surface-projection.rq` | CQ-FUSE-001 through CQ-FUSE-006, CQ-TS-001 through CQ-TS-003 |
| `intraday-observation-context.rq` | CQ-MKT-001 through CQ-MKT-003 |
| `data-product-lineage.rq` | CQ-ML-003 through CQ-ML-005, CQ-TS-004 through CQ-TS-006 |
| `paper-simulation-eod.rq` | CQ-SIM-001 through CQ-SIM-006 |
| `regime-state-vector.rq` | CQ-REG-001 through CQ-REG-005, CQ-REG-007, CQ-REG-010 |
| `algorithm-coordination.rq` | CQ-OBJ-001 through CQ-OBJ-008, CQ-OBJ-010 |
