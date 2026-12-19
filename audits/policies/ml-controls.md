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
