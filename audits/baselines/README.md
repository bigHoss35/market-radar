# Audit regression baselines

Store only small deterministic expected results here, such as fictional query
result hashes, replay closing-state hashes, manifest hashes, and simulation
result hashes. Each baseline must name its generator version and inputs.

Do not commit generated logs, large datasets, mutable reports, or sensitive
source content.

`fictional-demo-semantic-baseline.json` pins the accepted ontology/UI/example
hashes, graph sizes, SHACL result and competency-query row counts. Updating it
requires a reviewed explanation of the semantic change.

Baseline 3.0 adds the fictional teaching analogue of sealed external
training-data materialization: as-of identity lineage, separate compressed
feature/label partitions, private redistribution, and explicit prohibition of
automatic training or action routing.

Baseline 4.0 adds the identity-first daily coordinator analogue: full-watchlist
snapshot readiness, exact session identity lineage, post-seal materialization,
and explicit prohibition of automatic training, action conversion, broker
routing, and orders.

Runtime audit bundles belong under ignored `audits/generated/`. They contain
input receipts, quality and transition reports, manifests, projections,
simulation results, code/config/ontology/shape fingerprints, Git source state,
and a checksum inventory. Load tests emit evidence during CI; machine-specific
timings are not treated as portable performance promises.
