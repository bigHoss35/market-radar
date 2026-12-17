# Simulation and prediction

## Separation of concerns

Simulation answers “what would this explicit policy have done under these
assumptions?” Prediction estimates a defined future target distribution.
Research priority ranks what to inspect. A decision applies a policy. An action
changes an external system. These are distinct ontology classes, records, user
interface treatments and promotion gates.

## Rust simulation kernel

The simulator consumes a versioned event tape and opening snapshot through two
explicit clocks:

- **Knowledge clock:** releases information only at `first_seen_at_utc`.
- **Event clock:** exposes source occurrence time for domain logic after release.

A scenario fixes the tape, state-machine set, policy, config, ontology/shapes,
runtime, random seed, latency model, market-data assumptions, execution model and
requested outputs. The engine is a deterministic discrete-event loop:

```text
load and verify manifest → restore snapshot → release next known event
→ reduce semantic state → evaluate policy → model paper effect
→ record delta/evidence → checkpoint → verify result manifest
```

The kernel supports pause, single-step, rewind to a verified checkpoint,
fast-forward, counterfactual branches and side-by-side scenario comparison.
Branches share immutable inputs and create new manifests; they never rewrite a
baseline.

The current executable kernel includes a config-driven price-threshold teaching
strategy and a coordinated intraday lab. The lab combines momentum and
mean-reversion proposal roles, a volatility-avoidance veto and a do-nothing
baseline. All proposals still pass through the same risk coordinator. The
kernel uses integer-micro currency accounting, quote-touch modeled fills, explicit
risk acceptance/rejection, transaction costs, end-of-day liquidation, drawdown,
profit/loss, return, and a do-nothing benchmark. It requires schema, ontology,
shape, configuration, code, and event-tape fingerprints. Its types contain no
broker, credential, socket, or external-order capability.

`config/v2-paper-simulation.conf` fixes the fictional cash pool, symbol,
thresholds, order and position caps, transaction cost, action cap, and closeout
behavior. Margin, shorting, options, and broker routing must all be exactly
false; parsing fails if any is enabled. This is retrospective/local simulation,
not prospective broker paper trading and not evidence of expected profit.

`config/v2-strategy-lab.conf` contains the reviewed lookback, entry, exit,
volatility and quantity boundaries. `/v1/paper-lab` returns every proposed
action, risk decision, modeled fill, source-event ID and strategy/policy/config/
code/event-tape/result fingerprint. End-of-day liquidation is explicit; an open
position cannot silently cross a session boundary.

## Market and system realism

Assumptions are plugins/configuration, never hidden constants:

- data and decision latency;
- missing, stale, corrected and out-of-order inputs;
- session calendars and halts;
- spread, slippage, partial fills, rejection and cancellation;
- fees where applicable;
- connector outage, retry and throttling;
- compute delay and queue backpressure.

The initial simulator is paper-only, long-only, cash-only, with no margin,
shorting or options. A perfect-fill mode may exist only as an obviously labeled
diagnostic baseline.

## Prediction plane

Python owns training and research because its ML ecosystem is stronger. Rust
owns replay and may serve exported models only when parity tests prove identical
preprocessing and numerically acceptable outputs. A prediction record includes:

- target definition, horizon and as-of time;
- training cutoff and point-in-time dataset manifest;
- feature definitions and availability times;
- model, code, config, runtime and dependency fingerprints;
- output distribution or score with calibration context;
- evaluation protocol and comparison baseline;
- status, limitations and intended use.

The first model should be deliberately simple. A naive/time-series baseline and
a linear or tree baseline expose data defects more clearly than a large neural
network. Heavy models are justified only after they beat baselines out of sample
and survive prospective paper evaluation.

## Dataset and evaluation controls

- Split chronologically; never randomly mix future market regimes into training.
- Fit scalers, encoders, feature selection and imputers on training data only.
- Join every feature using availability/knowledge time, not corrected hindsight.
- Include delisted entities and unavailable observations to address survivorship
  and missingness bias.
- Separate tuning, final holdout and prospective paper periods.
- Report calibration, error distributions, turnover/cost sensitivity and regime
  breakdowns—not only one aggregate metric.
- Record rejected, abstained and missing predictions.
- Detect training/serving skew and drift before promotion.

## Model registry and cards

The durable registry is metadata plus immutable artifacts in object storage.
Each candidate has a model card describing purpose, target, data, evaluation,
limitations, ethical/licensing issues, owners, status and allowed environments.
Statuses progress through `experimental`, `validated`, `paper-candidate`,
`paper-observed`, `retired`; none imply expected profit or recommendation.

## Learning sequence

1. Replay a fictional day with a hand-written state reducer.
2. Compare one explicit policy against a do-nothing baseline.
3. Build a point-in-time feature and naive prediction baseline.
4. Learn walk-forward evaluation and diagnose leakage with deliberate bad cases.
5. Add latency, missing data and execution realism.
6. Add calibrated tree/time-series models, then consider deep sequence models.
7. Run a prospective paper observation period before discussing automation.

## Work in now

- Freeze the scenario, event-tape, clock and result contracts in ontology/SHACL.
- Create one fictional deterministic tape with known state/result fingerprints.
- Define Rust traits for clock, reducer, policy, execution model and recorder.
- Define the Python dataset manifest and model-card schema before training code.
- Put baseline comparisons and leakage controls in the required audit policy.

## Promotion gates

- No historical score without a no-look-ahead audit.
- No complex model without simple baselines and reproducible training.
- No prediction automatically becomes a decision or action.
- No automated paper action until prospective evaluation, explicit caps/rules and
  owner approval. Live trading remains outside this program.

