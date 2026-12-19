# Audit evidence contract

This Git folder contains audit policies and deterministic regression baselines.
Generated audit bundles belong in ignored `audits/generated/`, CI artifact
storage, or the operational object archive.

Audit evidence must be structured, redacted, content-addressed, and traceable to
the code, configuration, ontology, shapes, runtime, data, rule, and model
versions used. A passing audit establishes control conformance for its declared
scope; it does not prove that a source statement or prediction is true.

- `policies/` defines required controls and promotion gates.
- `baselines/` contains small deterministic expected results.
- `scripts/load-audit.py` writes a bounded, machine-readable fictional HTTP
  concurrency report to ignored `audits/generated/`.

The full-day fictional simulator is governed by
`policies/intraday-lab-controls.md`; its controls cover deterministic generation,
time semantics, halt transitions, partitioned replay, state lineage, strategy
arbitration, broker isolation and browser accessibility.

The experimental prediction plane is governed by `policies/ml-controls.md`.
Its committed baseline includes point-in-time rows, separately matured labels,
purged chronological splits, bounded walk-forward tuning, sealed holdout
evaluation, a zero-change comparison, model-card limitations and complete
fingerprint lineage. Passing these controls does not establish profitability or
authorize a prediction to become an action.
