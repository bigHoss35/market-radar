# ADR 0003: deterministic fictional intraday laboratory

- Status: accepted for the local dependency-free milestone
- Date: 2026-12-17

## Decision

Use a small, reviewed scenario config to generate a complete fictional regular
session before private market-data credentials exist. The scenario fixes its
UTC date, session bounds, interval, seed, fictional identity/taxonomy metadata,
price behavior, spread, volume and optional halt windows. Generated records go
through the same receipt-first intake, quality, semantic validation, CDC,
checkpoint and replay-pack path as later connectors.

Semantic states are derived from a separately fingerprinted boundary config.
That config also contains a directed cross-state transition graph. An unlisted
candidate cannot become the accepted state; replay retains the prior state and
records the rejected candidate and its evidence instead. Every replay point
names its measured values, explanation, evidence-event window and policy
fingerprint. The strategy lab consumes the archived quotes and can affect only
a local cash-only account. It has no broker type, credential, network route,
margin, shorting, options or live-order mode.

## Consequences

- UI, replay, state transitions, risk decisions and end-of-day review can be
  exercised without presenting generated values as exchange observations.
- A seed/config change changes the resulting event and report fingerprints.
- Global replay remains the restore source; per-entity/data-type packs make UI
  and later point-in-time dataset reads selective.
- The generator is a development and testing instrument, not a market model and
  not evidence that a strategy may be profitable.

## Promotion boundary

Replacing the generator with a private data adapter requires entitlement,
secret projection, reconnect/gap/backfill tests and source-specific timestamps.
It does not authorize broker routing or automated paper actions.
