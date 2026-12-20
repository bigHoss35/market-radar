# Machine-learning research controls

These controls govern the experimental ML plane. Passing them demonstrates
reproducibility and isolation; it does not establish predictive value,
profitability, or suitability for trading.

| Control | Requirement | Evidence |
| --- | --- | --- |
| MR-ML-001 | Feature rows preserve entity, security, listing, knowledge time, feature definition, and input-event lineage | dataset manifest and JSONL rows |
| MR-ML-002 | Future labels are separate and record their maturity time and source event | dataset builder tests |
| MR-ML-003 | Splits are chronological; labels overlapping the next period are purged and random shuffle is forbidden | split manifest and leakage tests |
| MR-ML-004 | Normalization is fit only on the applicable training/development period | model artifact and tests |
| MR-ML-005 | Autotuning uses a bounded reviewed candidate list and expanding walk-forward validation | configuration and tuning report |
| MR-ML-006 | Final holdout rows do not select hyperparameters | dataset manifest and pipeline tests |
| MR-ML-007 | Every candidate is compared with a simple zero-change baseline | model card evaluation |
| MR-ML-008 | Pooled scope is the default; security-specific models require minimum history, measured improvement, quality/drift passes, and human review | configuration and model card gate |
| MR-ML-009 | Predictions remain experimental unverified derived claims and cannot become actions | prediction records and safety tests |
| MR-ML-010 | Model, dataset, code, configuration, feature, and label definitions are fingerprinted | manifests and model card |
| MR-ML-011 | Fictional baselines are visibly labeled and cannot be presented as expected performance | UI and browser tests |
| MR-ML-012 | Broker routing, margin, shorting, options, and live execution remain outside the ML plane | configuration and repository contracts |
| MR-ML-013 | External training inputs come only from verified sealed replay packs and remain private-local under redistribution controls | materialization manifest and archive tests |
| MR-ML-014 | Symbol identity is resolved using only security-master snapshots known at each feature cutoff; unresolved, ambiguous, and future-known identities are excluded | factory status, identity lineage, and anti-leakage tests |
| MR-ML-015 | External feature rows and later-maturing labels are compressed into separate UTC-date/security/version partitions | feature/label artifact paths and materialization tests |
| MR-ML-016 | Materialization is reproducible and cannot automatically train, promote, recommend, or route an order | deterministic manifest fingerprint, config, API, and UI tests |
| MR-ML-017 | Automatic market observation fails closed until a fresh committed Alpaca asset snapshot covers every configured symbol | coordinator policy, readiness gate, and Rust tests |
| MR-ML-018 | The exact identity snapshot and receipt time admitted at session start survive restart and appear in the sealed session lineage | active-session checkpoint and end-of-day audit |
| MR-ML-019 | Session close seals replay before automatic materialization; failures remain visible and use bounded retries | daily coordinator checkpoint, audit, and UI status |
| MR-ML-020 | Daily coordination can collect, seal, and materialize but cannot train a model, promote a prediction, route to a broker, or place an order | config invariants, SHACL, API contracts, and browser tests |
