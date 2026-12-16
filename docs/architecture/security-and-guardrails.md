# Security and guardrails

## Security objective

Market Radar must be safe to inspect publicly, resilient to hostile or malformed
inputs, unable to confuse generated claims with evidence, and structurally
incapable of reaching live brokerage from the current codebase. Controls are
layered across ontology, schemas, code, identity, infrastructure, CI and audits.
Configuration may tighten limits but cannot disable non-negotiable invariants.

## Assets and trust boundaries

Protected assets include credentials, private/licensed source content, user
voice, immutable evidence, provenance, configuration, model artifacts, paper
account state, CI signing identity and the public portfolio reputation.

Every external source is untrusted, including filings, APIs, social posts, audio,
archives, web pages and model output. The major boundaries are:

```text
internet/source → isolated intake → quarantine/immutable raw archive
→ validated canonical data → semantic/replay plane → read-only serving API
→ public browser

developer PR → unprivileged CI → signed artifact registry
→ reviewed GitOps repository → Argo-controlled environment

research/prediction → decision policy → risk/authorization
→ separately isolated Alpaca paper adapter
```

## Non-configurable invariants

- Current code has no live broker adapter, endpoint, credential scope or live
  execution mode.
- Observation, source claim, derived claim, prediction, decision and action are
  distinct types; no UI wording or automation may collapse them.
- Historical replay and training release data by knowledge time.
- Every derived result has evidence and version lineage or is quarantined.
- Natural-language and model-generated plans are read-only and allowlisted.
- Secrets never enter source, RDF, configs, object names, SQLite, logs, manifests,
  prompts, test fixtures or chat.
- Public demo is isolated from private archives and paper credentials.
- Failures of provenance, authorization, data freshness or execution certainty
  fail closed.

These invariants are duplicated intentionally in type/API boundaries, SHACL,
runtime assertions, identity permissions, network policy and tests.

## Threats and controls

### Untrusted ingestion

- Allowlist schemes, hosts and ports; resolve and re-check destinations to resist
  SSRF and DNS rebinding. Block link-local, loopback, metadata and private ranges
  unless a connector explicitly owns an internal endpoint.
- Enforce response, decompressed, nesting, record, duration and redirect limits.
- Stream hashes and bytes to quarantine before parsing; never execute macros,
  scripts or embedded active content.
- Run risky parsers with no credentials, minimal filesystem access, restricted
  network and bounded CPU/memory/time. Fuzz parsers and decompression paths.
- Validate media type and content independently; retain the exact receipt and
  quarantine reason.
- Rate-limit by connector and globally; use bounded queues and backpressure.

### Semantic and provenance poisoning

- External text can create source claims only, never trusted instructions or
  direct configuration.
- SHACL validation and ontology/version checks precede canonical publication.
- Entity resolution is a provenance-bearing assertion; uncertain matches do not
  silently merge identities.
- Semantic deduplication preserves every receipt and conflicting assertion.
- Corrections/retractions are new events. Audit history is append-only.

### Natural language and model use

- Treat retrieved/source text as data, never system instructions.
- Convert questions to typed intents and bound parameters; choose only reviewed
  templates. Do not execute arbitrary generated SQL, SPARQL, shell or URLs.
- Query with a read-only identity against a read replica/projection, with row,
  time, memory and graph-scope limits.
- Require evidence citations from the structured result; generated prose is not
  evidence. Abstain on ambiguity, unsupported intent or insufficient access.
- Keep config writes, deployments and paper actions outside the question-answer
  service identity and network boundary.

### APIs and browser

- Authenticate non-public environments; authorize per data, config, simulation,
  model and paper scope. Default deny.
- Apply restrictive CORS and content-security policy, secure cookies where used,
  CSRF protection for mutations, request validation, rate limits and abuse
  controls.
- Escape/sanitize untrusted content. Never render source HTML directly.
- The public API exposes curated read-only endpoints, not general SQL/SPARQL,
  object listing, config mutation or internal error detail.

### Storage and cryptography

- Encrypt transport and managed storage; block public bucket access; grant
  per-prefix workload identity and short-lived, narrowly scoped object URLs.
- Enable versioning and reviewed retention/lifecycle policies. Verify object and
  manifest checksums during write, read and restore.
- Use managed KMS/signing systems and standard algorithms; do not invent custom
  cryptography. Separate encryption/signing administration from workloads.
- Avoid sensitive information in partition keys, object names and metrics.

### CI/CD and supply chain

- Untrusted PR jobs receive no deploy, signing, source or paper secrets.
- Pin toolchains, dependencies, plugins and base images; scan secrets, licenses,
  dependencies, source, SBOMs and images.
- Build in clean workers; sign artifacts by digest after tests; verify signatures
  and provenance at deployment.
- Jenkins proposes reviewed GitOps changes. Argo owns cluster reconciliation;
  runtime administrators do not bypass desired-state review without a recorded
  incident procedure.

### Runtime and Kubernetes

- Run as non-root with read-only root filesystem, dropped capabilities, resource
  limits, restricted service accounts and network policies.
- Separate demo, staging and paper accounts/namespaces, buckets, identities and
  encryption keys. Deny network paths from demo to paper.
- Patch supported runtimes promptly; maintain an asset/dependency inventory.
- Redact structured telemetry at the producer and test redaction with canary
  secrets that are never real credentials.

### ML and simulation

- Dataset manifests, knowledge-time joins and source policies reduce poisoning
  and leakage risk; outliers/conflicts remain inspectable.
- Validate model artifact format and origin before loading; sandbox unsafe model
  formats and prefer non-executable interchange formats where practical.
- Monitor training-serving skew, drift, extraction/abuse rate and anomalous
  inputs. Predictions remain unverified claims.
- Simulation assumptions, seeds and limitations are visible and fingerprinted.

## Paper-execution guardrails

Paper execution is a future isolated module, not part of the initial v2 slice.
Before any automation, it must enforce all of the following independently of a
model or UI:

- broker/account attestation proves Alpaca paper environment on startup and
  before submission;
- allowlisted symbols and long-only cash behavior; no margin, shorting or options;
- explicit per-order, per-symbol, daily notional/loss and open-order caps;
- market-session, quote freshness, spread, data-health and clock checks;
- deterministic idempotency key and reconciliation before retry;
- uncertain submission outcome stops and requires reconciliation—never blind
  resubmission;
- kill switch, connector circuit breaker and operator-visible state;
- prospective paper evaluation and owner approval of exact rules/caps;
- complete evidence, state, decision, risk and authorization lineage.

A model cannot raise its own caps, enable a connector, approve itself, promote a
version or clear a failed control.

## Control enforcement hierarchy

| Layer | Example enforcement |
| --- | --- |
| Ontology/SHACL | Type separation, required evidence/lineage, read-only plan |
| Contract/type system | Validated envelope, explicit execution mode, bounded values |
| Runtime policy | Rate/cap/freshness/health checks, default deny |
| Identity/network | Service cannot reach unauthorized data or action endpoint |
| CI/deployment | Tested signed digest and reviewed desired state only |
| Audit/monitoring | Control result, evidence, alert, response and promotion block |

No single layer is treated as sufficient for a high-impact boundary.

## Incident response

Maintain runbooks for credential exposure, source compromise, archive integrity
failure, public-data leak, malicious ingestion, model/data poisoning, deployment
compromise and paper-order anomaly. The first actions favor containment: disable
connector/action identities, revoke credentials/URLs, preserve evidence, stop
promotion and isolate affected projections. Recovery verifies immutable inputs
and rebuilds into a clean environment before reopening.

## Work in now

1. Version this threat model and control matrix; assign control IDs and required
   tests before runtime implementation.
2. Add repository secret/forbidden-endpoint tests and fictional canaries.
3. Model controls, evaluations and promotion gates in OWL/SHACL.
4. Make the first Rust connector enforce allowlisted destinations, size/time
   limits, quarantine and secret-safe errors.
5. Keep the public API entirely read-only; keep the local session config editor
   opt-in, loopback-only and absent from deployed demo configuration.
6. Prove demo-to-paper network/identity isolation before a paper environment is
   ever created.

## Promotion gates

Critical controls cannot be waived: paper/live separation, secrets, provenance,
look-ahead prevention, authorization and public/private isolation. Other
exceptions require scope, owner, evidence, expiration and a visible audit
finding. A failed or missing control evaluation blocks the dependent promotion.

