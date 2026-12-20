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

## Private external training-data factory

The installed local UI can now inspect and materialize sealed Alpaca
market-data replay without reading the live socket. The Rust factory is governed
by `config/v2-ml-data-factory.conf` and:

- scans every verified provider-level external replay partition while excluding
  duplicate per-entity copies;
- reconstructs market points in server knowledge-time order;
- resolves Company → Security → Listing identity only from security-master
  snapshots known at that exact cutoff;
- excludes unresolved, ambiguous, future-known, incomplete, crossed, and
  over-wide evidence rather than filling it with invented values;
- creates point-in-time features after a listing reaches the configured history
  floor;
- stores features by UTC knowledge date/security/feature-set/label version and
  stores later-maturing labels in separate maturity-date partitions;
- losslessly compresses both products with `mrlzss-v1` and fingerprints inputs,
  rows, configuration, identity policy, artifacts, and the manifest.

These external artifacts stay under ignored local archives with
`private-local-only` redistribution scope. A successful materialization does
not start training, promote a model, recommend an action, or route an order.
The Prediction Lab exposes readiness and exclusions behind its fifth drill-down
and provides the only launch step needed by the owner.

The private daily ingestion coordinator automates only the governed handoff
into this factory. Before recording, it requires a fresh Alpaca paper asset
snapshot that covers the full watchlist and stores the exact identity snapshot
lineage with the session. After the session replay and summary are sealed, it
materializes the point-in-time products and records an immutable result audit.
Checkpointed handoff and bounded retries survive service restarts. This does
not train a model, promote a challenger, create an action, or place an order.

## Model scope

The initial scope is pooled: one model can learn shared behavior while security
identity and semantic state remain part of the data contract. A per-security
model is not created merely because a ticker exists. The disabled gate requires
at least 20,000 mature rows, a configured walk-forward improvement, data-quality
and drift passes, and human review before a dedicated challenger can even be
considered.

## Safety boundary

The ML configurations forbid broker routing, prediction-to-action conversion,
automatic training or promotion, and dedicated security models. Predictions
are stored as experimental, unverified derived claims. No margin, shorting,
options, paper orders or live orders exist in this subsystem.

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
