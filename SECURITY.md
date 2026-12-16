# Security policy

Market Radar is currently a local, paper-only research application plus a v2
architecture baseline. It contains no supported live-trading capability.

## Reporting a vulnerability

Do not open a public issue for a suspected vulnerability, exposed credential,
private/licensed data disclosure or paper-account control failure. When the
GitHub repository is created, use GitHub private vulnerability reporting if it
is enabled. Until a private reporting channel is published, stop using the
affected feature and contact the repository owner privately.

Never include real credentials, authorization headers, private source payloads,
account identifiers or sensitive logs in a report. Use redacted reproduction
steps and fictional fixtures.

## Supported scope

Security fixes target the current default branch. Historical demonstration tags
are retained for reproducibility and may not receive patches. No branch or tag
is approved for live orders.

The threat model and mandatory controls are documented in
`docs/architecture/security-and-guardrails.md` and
`audits/policies/security-controls.md`.

