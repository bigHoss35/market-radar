# Market Radar handoff

## Current implementation

Market Radar 0.2 is a local, standard-library Python application for market research and Alpaca paper trading. It has:

- Config-driven scanning, scoring, SEC ingestion, fictional demo data and paper-risk thresholds in `config/*.yaml`.
- A Settings UI that writes validated local overrides under `.radar/config`.
- Immutable source observations, fetch receipts, derived claims and point-in-time replay in SQLite.
- Explicitly paper-only order routing. There is no live-trading endpoint, margin, shorting, options or autonomous execution.
- 22 passing unit tests. Run `python3 -m unittest discover -s tests -v` from the repository root.

Read `AGENTS.md`, `README.md` and `SOURCE_PLAN.md` before changing the application.

The side-by-side v2 implementation now includes a dependency-free Rust
receipt-first intake/replay/simulation API, a supervised fictional CDC stream,
checkpoint-last crash recovery, explicit hot/warm/cold storage layouts,
OWL/SHACL change-capture contracts, and a polished React/TypeScript experience
with a showcase welcome page. A bounded spoofed-live source now feeds immutable
CDC observations into content-addressed, losslessly compressed replay packs; the
market UI can play, pause, step, scrub, and follow the live edge while exposing
source and receipt times. The UI can also inspect automated source health and
store a reviewed observation, while raw bytes, receipts, change envelopes,
checkpoints, quality reports, semantic reports, quarantine markers, replay packs,
and canonical inbox records remain auditable. The public server is read-only. A dedicated
Rust secret boundary resolves projected files, redacts formatting and clears
memory; the committed Alpaca SIP connector config is disabled and contains
references only. No v2 broker or order execution capability exists.

## Agreed next direction

Preserve version 0.2 as a working reference and continue version 2 side by side.
The initial ontology and guided interface are now implemented. Keep the next
work focused on the private ingestion plane, durable config promotion, storage
adapters and replay/simulation readiness; do not add GraphRAG before the
validated graph and natural-language query allowlist are ready.

Use these layers deliberately:

1. OWL 2 DL for domain meaning, class relationships and safe inference.
2. SHACL Core for operational data constraints and later form/UI generation.
3. PROV-O for source, activity, agent and derivation lineage.
4. SKOS for controlled concepts such as catalyst and risk categories.
5. SPARQL competency queries as executable acceptance criteria.
6. GraphRAG only after the validated graph exists. LLM extractions begin as candidate or unverified claims and never become trusted facts automatically.

Initial domain areas:

- Issuer, Security, Listing, MarketVenue and Identifier.
- Source, SourceDocument, Filing, NewsArticle and DocumentChunk.
- Trade, Quote, Volume and FinancialFact observations.
- Corporate, Filing, Financing, Earnings and Regulatory events.
- Reported, Derived, Classification, ResearchPriority and Unverified claims.
- Investigation, Hypothesis, ResearchNote and Decision.
- PaperOrderIntent, PaperOrder, PaperFill and PaperPosition.
- IngestionActivity, ComputationActivity, Agent and ConfigurationSnapshot.

Important relationships include `issues`, `hasListing`, `observes`, `obtainedFrom`, `supportedBy`, `contradictedBy`, `affects`, `mentions`, `investigates`, `basedOn` and `wasGeneratedBy`.

Every observation and claim must preserve occurrence time, publication time, first-seen time, retrieval activity, source links and computation/configuration lineage. Actual observations must remain distinct from derived claims.

## First ontology deliverable

Create these side-by-side with the existing application:

- `ontology/docs/competency-questions.md`
- `ontology/market-radar-core.ttl`
- `ontology/market-radar-shapes.ttl`
- `ontology/market-radar-ui.ttl`
- `ontology/examples/fictional-demo.trig`
- `ontology/queries/*.rq`
- `ontology/README.md` with a guided Protégé walkthrough

Begin with competency questions, then review the conceptual model before committing to storage technology or GraphRAG libraries. Use only fictional example data.

## Suggested opening message on the new computer

> Read AGENTS.md, HANDOFF.md, README.md and SOURCE_PLAN.md. Preserve the existing v0.2 application. Start the ontology-first v2 design by drafting competency questions and an OWL/SHACL conceptual model using fictional examples. Explain OWL, SHACL, PROV-O, SKOS and SPARQL as we use them. Do not add GraphRAG or migrate the UI until the model is reviewed. Run the existing tests before and after any changes.
