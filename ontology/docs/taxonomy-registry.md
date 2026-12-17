# Market Radar taxonomy registry

Status: conceptual registry for the v2 security master and truth surface.

Market Radar separates canonical entities from claims about those entities. A
provider record, filing, social post, broadcast segment, or model output can
assert a classification; it does not silently change the canonical entity. Each
classification assertion names its subject, concept, scheme, scheme version,
evidence, first-seen time, and source. A truth-surface policy may project one
claim as the best currently supportable value while retaining every alternative.

## Local controlled vocabularies

| File | Purpose | Versioning rule |
| --- | --- | --- |
| `entity-types.ttl` | Legal and market-facing entity kinds | Additive within a minor release; changed meaning requires a new concept IRI |
| `instrument-types.ttl` | Security and instrument kinds | Map to provider types through claims; never replace canonical identity with a provider enum |
| `relationship-types.ttl` | Issuance, ownership, control, adviser, and economic relationships | Relationships are time-bounded assertions with source evidence |
| `event-types.ttl` | Corporate, market, source, and system events | Corrections and cancellations remain distinct events |
| `market-metadata.ttl` | Venue, session, feed coverage, and market-state vocabulary | Exchange and feed terms must remain source- and time-aware |
| `uncertainty-and-evidence.ttl` | Disagreement, missingness, staleness, ambiguity, and evidence roles | Uncertainty is recorded, never collapsed into a fake confidence score |
| `industry-naics-2022-sectors.ttl` | NAICS 2022 sector-level navigation | Preserve the official code and edition; deeper levels can be added without changing sector IRIs |

All local taxonomies are SKOS concept schemes. OWL classes model what a thing is;
SKOS concepts model the controlled categories used by sources, policies, UI
filters, and training-data manifests. A `skos:closeMatch` or explicit mapping
claim is preferred to `owl:sameAs` when two schemes overlap imperfectly.

## External standards and identifiers

- **FIBO:** use as a semantic reference for financial concepts after reviewing
  the exact module, version, import footprint, and license. Local classes remain
  stable while mappings are versioned independently.
- **GLEIF LEI and relationship data:** treat legal-entity identifiers and
  parent relationships as source-attributed, point-in-time evidence.
- **ISO 10383 MIC:** use MIC values for venue identity where licensed and
  applicable. A ticker plus MIC and validity interval identifies a symbol
  assignment; a ticker alone never identifies a company.
- **NAICS 2022 and SEC SIC:** keep scheme, edition, code, source, and effective
  time. Conflicting schemes may coexist because they answer different questions.
- **Provider asset classes and statuses:** preserve the provider-native record
  as evidence and map it through versioned assertions. Provider enums never
  become the canonical ontology by accident.

This repository ships only a small public, fictional acceptance slice. Loading
complete external taxonomies is a governed data-ingestion task, not a source-code
copy operation. License and redistribution checks must pass before a full scheme
is committed or hosted.

## Truth-surface projection policy

A projected field is addressed by canonical entity, stable field identifier,
valid time, knowledge-time cutoff, and policy version. The projection retains:

1. every candidate claim and source artifact;
2. the selected claim, if any;
3. the deterministic arbitration decision and rationale;
4. disagreements, staleness, missingness, or ambiguity;
5. the code, configuration, ontology, shapes, and runtime fingerprints; and
6. the prior snapshot when the projected value changes.

No projected value is labeled “the truth.” It is the best supportable view under
a named policy at a named cutoff. Re-running with later evidence or a new policy
creates a new immutable snapshot.

## UI, replay, simulation, and ML use

The UI receives a compact projection with friendly labels and drill-down links;
the semantic graph remains the explanatory index. Replay and simulation consume
the canonical knowledge-time event tape. ML features use point-in-time joins and
store the exact taxonomy and truth-surface versions in the dataset manifest.
Training rows must never use a classification or relationship before its
`firstSeenAt` time.

Raw evidence, canonical events, UI projections, ML feature tables, and replay
checkpoints have different physical access patterns. Their storage profiles are
declared in `market-radar-data-products.ttl`. Gzip and Zstandard/Parquet are
target contracts, not claims about the current dependency-free runtime; the
current Rust tape still uses its documented uncompressed `mrcdc-v1` encoding.

## Change control

- Every taxonomy release has an immutable fingerprint and version IRI.
- Deprecate concepts; do not reuse an IRI with different meaning.
- Validate labels, notation uniqueness, broader/narrower cycles, mappings, and
  required provenance before promotion.
- Rebuild affected truth-surface, UI, and ML products after a taxonomy change.
- Record impact counts and regression-query diffs in the audit bundle.
- Keep public examples fictional and free of credentials or proprietary data.

