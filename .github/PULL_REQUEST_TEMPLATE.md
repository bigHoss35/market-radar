## Outcome

Describe the user-visible or architectural result.

## Evidence and lineage impact

- [ ] Observation, source claim, derived claim, prediction, decision and action remain distinct.
- [ ] Occurrence, publication, first-seen/receipt and computation times are preserved where applicable.
- [ ] Code, config, ontology, shape, runtime, data and model fingerprints are updated where applicable.
- [ ] Fictional/demo data is explicitly labeled; licensing, privacy and redistribution were reviewed.

## Security and guardrails

- [ ] No credential, secret, private data, signed URL or sensitive log was added.
- [ ] Trust-boundary, authorization, resource-limit and public-demo impact was reviewed.
- [ ] No live adapter, live endpoint, margin, shorting or options capability was introduced.
- [ ] Failed provenance, authorization, freshness and execution-certainty checks fail closed.

## Verification

- [ ] `python3 -m unittest discover -s tests -v`
- [ ] Applicable ontology/SHACL/SPARQL checks pass.
- [ ] Applicable unit, regression, integration, security and restore/replay checks pass.
- [ ] Baseline changes are explained rather than blindly refreshed.

## Migration and rollback/forward

Describe contract/config/data/deployment migration and recovery, or state why it
is not applicable.

