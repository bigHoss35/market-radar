# Governance, GitHub and public hosting

## Public portfolio goal

The repository should demonstrate engineering judgment, reproducibility and
honest limitations. The hosted demo is a separate, read-only trust zone using
fictional or redistribution-safe data. Public presentation must never imply
investment advice, expected profit or access to a live trading system.

## GitHub baseline

- `main` is protected; changes arrive through reviewed pull requests with
  required status checks.
- Use conventional, scoped commits and an issue/PR template that asks for data,
  ontology, security, test, audit and migration impact.
- Keep architecture decisions, model cards, dataset cards and release notes
  versioned beside code.
- Enable secret scanning, dependency updates, code scanning and branch rules
  available to the selected GitHub plan.
- Tag the untouched working application as the v0.2 reference before v2 runtime
  code changes. Keep a documented way to launch and test it.
- Choose an explicit software license and source/data attribution policy before
  making the repository public.

Bulk data, credentials, licensed excerpts, user voice and generated audit logs
do not belong in Git. Commit small fictional fixtures, schemas, manifests and
redacted deterministic baselines only.

## Change governance

Every material change identifies affected contracts, ontology terms, configs,
migrations, tests and audit controls. Higher-risk changes require an ADR and an
explicit rollback/forward strategy. State rules, thresholds and caps are human
reviewed and displayed as config diffs before promotion.

Required review areas are semantic model, data/license, security/privacy,
simulation/ML methodology, UI explanation and operations. One person may fill
several roles during the portfolio stage, but the checklist remains visible.

## Data and model governance

- Dataset cards declare origin, licensing, time coverage, exclusions, known
  gaps, transformations and allowed uses.
- Model cards declare target, training cutoff, evaluation, limitations, status
  and prohibited uses.
- Retention and deletion policies apply by source artifact and propagate to
  projections without destroying required audit metadata beyond what law/terms
  permit.
- Conflict and correction are represented, not smoothed away.
- Research priority and predictions remain clearly labeled derived outputs.

## Hosting shape

Start with a static frontend CDN plus a small read-only Rust API and public-safe
object projections. Place authentication in front of any private environment.
Use managed TLS, restrictive CORS/content-security policy, rate limits, request
budgets and abuse monitoring. Keep the demo account/bucket/namespace separate
from paper evaluation and private archives.

The demo ships a deterministic fictional market day, guided walkthrough and
architecture/audit links. Static public assets remain continuously available;
the read API reloads from immutable projections and may use redundant small
instances. The private intake service does not scale to zero while a supported
market session or paper evaluation is active. Never expose a generic SPARQL/SQL
console publicly.

## Portfolio evidence

A strong release includes:

- one-command local v0.2 reference launch and v2 fictional-day demo;
- architecture diagram, ADRs and explicit tradeoffs;
- OWL/SHACL model plus competency queries;
- replay and simulation reproducibility report;
- test/audit summary with known limitations;
- threat model, model/dataset cards and public-data statement;
- short recorded or guided scenario: question → evidence → state → simulation.

## Work in now

1. Initialize Git locally without modifying the working v0.2 behavior.
2. Decide repository visibility and license, authenticate GitHub, then publish a
   clean baseline with no secrets or generated data.
3. Capture the v0.2 reference tag and create the v2 architecture milestone.
4. Add GitHub templates/rules after the repository exists.
5. Host only after the fictional vertical slice passes security and demo audits.

