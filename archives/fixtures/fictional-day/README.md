# Fictional Rust vertical-slice inputs

Every record in this directory is generated and fictional. Hostnames use the
reserved `.example.invalid` suffix and cannot be contacted. The pipeline reads
these bytes through the local fictional connector; it does not perform network
requests.

`market.mrf` is deliberately ingested twice under separate receipt identities.
The canonical observations converge by semantic identity while both immutable
receipts remain in the archive. The filing and broadcast fixtures intentionally
disagree about `issuer_status` so the field-level fusion policy can select the
filing observation while retaining the broadcast claim-like source statement as
conflicting evidence. Intake still represents source statements as observations
of what the source published; it does not promote their content to verified fact.

