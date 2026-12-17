# Deterministic intraday laboratory controls

Status: required for the fictional full-day milestone. Passing these controls
does not establish market realism, predictive value, or expected profit.

| Control | Requirement | Evidence |
| --- | --- | --- |
| MR-LAB-001 | Scenario is explicitly fictional, uses only a non-resolving source, and has a fixed seed and bounded dimensions | config contract test and scenario fingerprint |
| MR-LAB-002 | One complete scenario deterministically yields 540 observations: 27 intervals × 4 entities × 5 measures | CDC unit and integration counts |
| MR-LAB-003 | Price, bid, ask, volume and source trading status retain source occurrence and server receipt time separately | replay API integration test |
| MR-LAB-004 | A configured halt yields zero interval volume, `halted` source status and a `Trading halted` semantic projection | generator and replay integration tests |
| MR-LAB-005 | State projection exposes metrics, explanation, evidence-event IDs, the exact boundary-policy fingerprint, and candidate/accepted transition status | replay API contract test |
| MR-LAB-006 | Global restore pack and entity/data-type packs are independently checksum-verified and lossless | archive isolation and compression tests |
| MR-LAB-007 | Strategy roles may only propose, veto or benchmark; the independent risk policy records accept/reject and modeled fill outcomes | paper-lab endpoint and simulation tests |
| MR-LAB-008 | Simulation remains cash-only, long-only and broker-isolated, closes accepted positions under policy, and emits config/code/event-tape/report lineage | safety source scan and end-of-day integration test |
| MR-LAB-009 | UI labels all values fictional, provides progressive disclosure, and has no automated accessibility violations | component contract and Playwright/axe suite |
| MR-LAB-010 | Scenario, semantic policy, strategy policy, ontology, shapes and code participate in reproducibility fingerprints | fingerprint construction and restart tests |
| MR-LAB-011 | Cross-state changes must appear in the config transition graph; unlisted candidates are rejected, the prior state is retained, and both are exposed for audit | semantic transition parser and replay integration tests |

Promotion is blocked if any control fails. Replacing the generator with a
private market-data connector requires a separate source/entitlement/gap audit;
it does not waive any simulation or broker-isolation control.
