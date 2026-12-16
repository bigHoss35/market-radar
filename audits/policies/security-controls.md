# Security control matrix

Status: design baseline. Evidence locations are contracts for future CI and
runtime audit bundles.

| Control | Requirement | Primary enforcement | Required evidence |
| --- | --- | --- | --- |
| MR-SEC-001 | No secret material in repository or artifacts | pre-commit/CI scan, serializers, log redaction | scan report and canary test |
| MR-SEC-002 | External retrieval cannot reach unapproved networks | connector allowlist, resolver checks, egress policy | SSRF/DNS-rebinding tests and network policy |
| MR-SEC-003 | Parser resource and execution isolation | sandbox, size/time/decompression limits | adversarial fixtures, fuzz and limit results |
| MR-SEC-004 | Public demo cannot access private/paper resources | separate identity/account/network, default deny | authorization and reachability tests |
| MR-SEC-005 | Natural-language plans are allowlisted/read-only | typed planner, SHACL, DB identity | adversarial intent and mutation-denial tests |
| MR-SEC-006 | Source text cannot act as instructions | trust-boundary parser and prompt isolation | prompt-injection golden suite |
| MR-SEC-007 | Builds are reproducible, inventoried and signed | pinned build, SBOM, scan, signing | build provenance, SBOM, signature verification |
| MR-SEC-008 | Deployments use reviewed desired state | protected GitOps and Argo identity | PR approval and Argo reconciliation record |
| MR-SEC-009 | Artifacts retain integrity and restoreability | checksums, versioning, clean restore | timed restore/replay report |
| MR-SEC-010 | Sensitive data follows license/privacy/retention | source policy and projection enforcement | policy evaluation and deletion propagation test |
| MR-SEC-011 | Prediction cannot directly authorize action | type/API/identity separation | negative integration test and lineage audit |
| MR-SEC-012 | Only Alpaca paper can ever be reached | absent live adapter, endpoint/account attestation, egress deny | source scan, startup attestation and network test |
| MR-SEC-013 | Paper behavior obeys reviewed hard caps | independent risk guard, config ceilings | boundary/property tests and prospective audit |
| MR-SEC-014 | Uncertain submission is never blindly retried | idempotency/reconciliation state machine | failure-injection integration test |
| MR-SEC-015 | Kill switch and incident containment work | identity revocation and circuit breakers | scheduled drill and response timings |

Critical controls are MR-SEC-001, 004, 005, 009, and 011 through 015. A missing
or failed critical evaluation is an automatic promotion block and cannot be
converted to a warning by configuration.

