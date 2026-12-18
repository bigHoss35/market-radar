# Architectural decision records

Create one numbered Markdown file per material decision, for example
`0001-persistent-ontology-namespace.md`. Accepted records are immutable except
for status and links to superseding records.

## Template

```markdown
# ADR-NNNN: Title

- Status: proposed | accepted | superseded | rejected
- Date: YYYY-MM-DD
- Owners:
- Supersedes / superseded by:
- Affected fingerprints:

## Context and forces

## Options considered

## Decision

## Evidence

## Consequences and risks

## Migration and rollback/forward plan

## Verification and audit controls
```

Early ADRs must cover ontology namespace, canonical serialization, object-store
layout, RDF engine, Parquet schemas, Rust runtime/API, frontend libraries,
Python/Rust model interface, public hosting and authentication boundaries.

Current accepted milestone decisions:

- `0001-canonical-event-tape.md`
- `0002-local-immutable-archive.md`
- `0002-bounded-local-replay-compression.md`
- `0003-deterministic-intraday-lab.md`
- `0004-provider-claim-adapters.md`
- `0005-read-only-market-observer.md`
- `0006-bounded-gap-recovery-and-external-replay.md`
