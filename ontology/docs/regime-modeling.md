# Deterministic intraday regime modeling

Status: conceptual execution contract for ontology-first v2.

This document defines how Market Radar turns point-in-time observations into
semantic state, how simulations consume that state, and how multiple algorithms
may interact. It does not authorize an order. Every example is fictional, every
algorithm deployment is local simulation only, and every proposed action still
passes the independent cash-only, long-only paper-simulation risk gate.

## The modeling unit is a state vector

There is no single universal state such as "bull market." At each replay
position, Market Radar independently evaluates these dimensions:

1. Session segment: pre-market, opening, early session, mid-morning, midday,
   afternoon, closing hour, closing auction, after-hours, or closed.
2. Trend regime: bull trend, upward drift, range-bound, downward drift, bear
   trend, downward slide, reversal, or indeterminate.
3. Volatility regime: compressed, normal, expanded, extreme, or unknown.
4. Liquidity regime: deep, normal, thin, dislocated, or unknown.
5. Breadth regime: broadly positive, mixed, broadly negative, divergent, or
   unavailable.
6. Drawdown regime: near peak, shallow drawdown, correction, deep drawdown,
   recovery, or unavailable.
7. Data sufficiency: sufficient, insufficient, stale, gapped, or degraded.

The resulting `RegimeStateVector` is the stable input contract for the UI,
simulation, and ML products. A vector can say, for example, that a fictional
instrument is in mid-morning, a downward slide, expanded volatility, thin
liquidity, a correction, and sufficient data at the same time. Those labels
describe the evidence known at that instant; they do not predict a return.

## Boundaries are configuration, not code constants

A `BoundaryPolicy` contains ordered `BoundaryRule` resources. Each rule names
the target state and one or more `MetricBoundary` resources containing the
metric, comparison operator, threshold, unit, and entry or exit role. Policies
also declare lookback windows, consecutive qualifying windows, minimum state
duration, observation-age caps, and all/any aggregation.

Entry and exit boundaries may differ. That hysteresis, together with persistence
rules, prevents a value hovering around one threshold from generating noisy
state changes. Data-sufficiency rules run first: stale, gapped, or inadequate
input produces an explicit data state and may prevent a market-condition label
from being admitted.

Policy bindings are time-bounded and ranked. The intended precedence is:

1. approved instrument-specific policy;
2. behavioral peer-group policy;
3. taxonomy or sector policy;
4. market-wide default.

A peer assignment is itself versioned evidence with a membership score and fit
window. Similar past behavior may help choose a policy, but it does not erase
the issuer, security, listing, sector, or other authoritative identity facts.

## One simulation step

For each deterministic replay instant T, the simulation performs these stages:

1. Advance the knowledge-time clock to T.
2. Release only observations whose first-seen time is no later than T, ordered
   by the stable replay ordering contract.
3. Apply corrections, cancellations, gaps, and session context without
   overwriting earlier receipts.
4. Compute declared point-in-time metric windows from the released event tape.
5. Resolve the effective boundary policy for each entity and dimension.
6. Evaluate data sufficiency, entry/exit boundaries, hysteresis, persistence,
   and the prior state.
7. Emit provenance-bearing assessments and assemble the state vector.
8. Let eligible simulation algorithms observe the same immutable frame and
   emit proposals with objective estimates.
9. Apply the declared coordination policy, recording conflicts, votes, Pareto
   candidates, cascade order, and vetoes as applicable.
10. Send any selected proposed action to the independent simulation risk gate.
11. Model a fill or rejection, update the fictional cash/position ledger, and
    persist the complete decision lineage.

The next step repeats from the new knowledge position. Rewinding starts from a
fingerprinted checkpoint and replays the same ordered tape. With the same input,
clock, seed, code, configuration, ontology, and policies, the result must be
reproducible.

## Algorithms can optimize different targets

An algorithm definition declares an `ObjectiveSet`. An objective explicitly
names a metric, direction (`Minimize`, `Maximize`, or `Target`), priority,
weight, and horizon. Constraints are separate and may be hard or soft. Example
roles include opportunity proposer, timing, sizing, drawdown veto, and liquidity
veto.

Interaction is not left implicit. A `CoordinationPolicy` chooses an approach:

- lexicographic or risk-first cascade when safety priorities are ordered;
- hard veto when a proposal violates a non-negotiable constraint;
- Pareto selection when no proposal dominates every declared objective;
- weighted sum when metric scaling and weights have been reviewed;
- ensemble vote when independently generated proposals are comparable.

For the initial system, risk-first cascade plus explicit vetoes is the safest
default. A return-seeking algorithm may propose a simulated buy while a drawdown
or liquidity guardian vetoes it. The system records both proposals, the state
each saw, the applicable objectives, the veto rationale, and the final no-action
decision. A coordinator never gets authority to route an external order.

## ML uses the same tape without leaking the future

The current state vector is suitable as a categorical feature, alongside the
numeric metric values that produced it. Encodings are versioned feature
definitions rather than ad hoc training code. A training row records entity,
valid time, knowledge time, feature-set version, policy fingerprint, and input
lineage.

Future regime or return labels are separate artifacts with a declared horizon
and maturity time. They cannot join a training example until that horizon has
matured. Splits are chronological and point-in-time safe. Models are evaluated
against do-nothing and simple rule baselines with transaction costs, latency,
missing data, and rejected actions included.

This design supports classification, forecasting, policy learning, and
simulation without treating any model output as fact. A model output begins as
an unverified derived claim and must pass the same prospective evaluation and
promotion controls as any other strategy component.

## End-of-day evaluation

The end-of-day artifact compares algorithms and coordination policies on both
objectives and guardrails: net simulated return, drawdown, downside deviation,
turnover, modeled cost and impact, exposure, cash reserve, latency, data-quality
coverage, vetoes, rejections, and reproducibility. Evaluation keeps opportunity
and risk metrics visible separately; a single score must not hide a breached
hard constraint.

The ontology supplies the language and constraints for this loop. Executable
Rust or Python code will compute windows and run the simulator later, while OWL
defines meaning and SHACL validates each concrete record.
