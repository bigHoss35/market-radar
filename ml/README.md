# Market Radar prediction framework

This directory contains the first governed machine-learning research slice. It
is intentionally simple enough to audit end to end before more expressive
models are introduced.

## What it does

- Builds one pooled dataset across four fictional securities.
- Preserves listing identity, input event IDs, knowledge time and label-maturity
  time on every example.
- Derives seven versioned intraday features from information available at the
  row's knowledge timestamp.
- Keeps the future midpoint-return label separate until it matures.
- Splits by time, purges labels that overlap the next period and never shuffles.
- Fits normalization only on the applicable training period.
- Tunes a ridge baseline across the bounded candidates in
  `config/v2-ml-baseline.conf` with expanding walk-forward folds.
- Opens the sealed final holdout only after candidate selection and compares the
  result with a zero-change baseline.
- Writes deterministic, immutable dataset, model, model-card, prediction and
  report artifacts with lineage fingerprints.

The committed teaching run is in `baselines/fictional-intraday-v1/`. Its error
and direction metrics are pipeline diagnostics on synthetic data, not evidence
of real-market performance, expected profit or a recommendation.

## Model scope

The initial scope is pooled: one model can learn shared behavior while security
identity and semantic state remain part of the data contract. A per-security
model is not created merely because a ticker exists. The disabled gate requires
at least 20,000 mature rows, a configured walk-forward improvement, data-quality
and drift passes, and human review before a dedicated challenger can even be
considered.

## Safety boundary

The ML configuration forbids broker routing, prediction-to-action conversion,
automatic promotion and dedicated security models. Predictions are stored as
experimental, unverified derived claims. No margin, shorting, options, paper
orders or live orders exist in this subsystem.

## Reproduce and verify

From the repository root, the deterministic baseline command is:

```sh
python3 scripts/run-ml-baseline.py
```

An identical rerun is accepted; different bytes cannot overwrite the versioned
baseline. The standard test suite verifies configuration strictness,
feature/label time separation, chronological purging, deterministic tuning,
artifact immutability, schemas and safety gates:

```sh
python3 -m unittest discover -s tests -v
```

The semantic contract is in `ontology/market-radar-machine-learning.ttl`, its
operational constraints are in `ontology/market-radar-shapes.ttl`, and
`ontology/queries/ml-model-governance.rq` is the executable governance question.
