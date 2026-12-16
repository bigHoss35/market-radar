# CI/CD, security and operations

## Delivery split

- **Jenkins** performs continuous integration: test, audit, build, scan, sign and
  propose a versioned deployment change.
- **Argo CD** performs GitOps deployment by reconciling an environment repository
  to Kubernetes. Jenkins does not receive broad cluster credentials.
- **Argo Workflows** is optional for scheduled/reproducible data and ML pipelines;
  it is not required for the first vertical slice.

## Jenkins pipeline

The repository-owned pipeline runs these increasingly expensive stages:

1. Checkout, source/dirty-state capture, secret and policy scan.
2. Python v0.2 tests and repository contract checks.
3. Ontology parse, OWL/SHACL validation and SPARQL golden queries.
4. Rust formatting, linting, unit/property/integration tests and audit.
5. Frontend format, lint, type, component, accessibility and production build.
6. Container build using pinned bases; SBOM, license and vulnerability scan.
7. Sign immutable images/artifacts and publish by digest.
8. Create a reviewed GitOps change for the target environment.

Pull requests never deploy. Logs and artifacts are redacted and retained under a
declared policy. Untrusted pull requests cannot access credentials.

## Environments and promotion

| Environment | Purpose | Data/action boundary |
| --- | --- | --- |
| local | Developer vertical slice | Fictional; paper mode unavailable by default |
| CI | Deterministic tests | Generated/fictional fixtures only |
| dev | Shared integration | Fictional or approved public data |
| staging | Release/restore/load proof | Sanitized or explicitly approved data |
| demo | Employer portfolio | Public-safe, read-only, isolated |
| paper | Prospective evaluation | Alpaca paper only; separately approved rules |

There is no live-money environment in the current plan. A continuously deployed
paper environment is the first execution target; any live environment requires
a separate design, prospective evidence, security/risk review and explicit
owner approval. Promotion uses the same signed image digest, changed only by
reviewed environment configuration. Database, ontology and contract migrations
run as explicit preflight jobs with rollback/forward plans.

## Argo CD policy

- Desired state is reviewed Git; runtime edits are drift and are reconciled.
- Automatic sync may be enabled for dev after tests; staging/demo/paper retain
  explicit promotion gates.
- Pruning and self-healing are enabled only after resource ownership and backup
  behavior are proven.
- Deployments pin image digests, surface health checks and retain rollback
  history. A rollback does not roll back immutable archived data.

## Observability

Use structured logs, metrics and traces with shared trace/activity IDs and safe
provenance IDs. Never log credentials, authorization headers, licensed payloads
or unnecessary personal data. Initial service indicators include:

- intake freshness, success, retry, quarantine and late-arrival rate;
- archive/manifest verification and replay mismatch count;
- query latency, evidence completeness and explanation abstention;
- replay throughput/checkpoint duration and simulation determinism failures;
- model/data drift and training-serving skew;
- API availability, saturation, errors and deployment health.

Each alert links to an owned runbook. Alerts are tested through controlled fault
injection rather than assumed to work.

## Security baseline

- Threat-model sources, parsers, object access, query generation, CI supply chain,
  public demo and paper boundary before implementation.
- Keep secrets in a managed secret store, use short-lived workload identity and
  least privilege, and rotate/revoke without code changes.
- Restrict connector egress to approved endpoints and enforce size, type, time,
  decompression and parser limits.
- Authenticate private environments and authorize data/config/action scopes.
- Produce SBOMs, pin dependencies/base images, scan and sign releases, and
  verify signatures at deployment.
- Isolate the public read-only demo from private archives and paper credentials.

## Backup and disaster recovery

- Enable object versioning and lifecycle policies appropriate to source terms.
- Back up semantic/config/serving metadata independently of disposable indexes.
- Define RPO/RTO per environment; do not claim them until a timed restore drill.
- Restore into a clean account/namespace, verify manifests, rebuild projections,
  replay a day and compare closing fingerprints.
- Document regional/provider failure and credential-loss procedures.

## Cost and capacity controls

Track storage by retention/license class, request/egress cost, replay compute,
model training and demo idle cost. Put explicit budgets and alerts around public
hosting. Static public assets stay available continuously. Keep the read API
small and redundant; keep private stream ingestion resident during its declared
service window, with an explicit degraded mode rather than silent scale-to-zero.

## Work in now

1. Add a Jenkinsfile only when the first Rust/frontend workspaces exist; until
   then, document the exact local checks and run them in the GitHub baseline.
2. Create threat-model and deployment ADRs before cloud credentials exist.
3. Make the first container reproducible and emit SBOM/test/audit artifacts.
4. Deploy fictional data to dev, prove rollback and restore, then create the
   isolated public demo.
5. Introduce Argo Workflows when a repeatable training pipeline exists.

## References

- Jenkins Pipeline: <https://www.jenkins.io/doc/pipeline/>
- Argo CD automated sync: <https://argo-cd.readthedocs.io/en/stable/user-guide/auto_sync/>

