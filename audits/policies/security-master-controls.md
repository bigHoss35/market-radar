# Security-master ingestion and projection controls

This control set governs the SEC association file, Alpaca paper asset catalog,
snapshot history, and knowledge-time identity projection. Provider data is
evidence, not canonical truth. None of these controls authorizes an order.

| Control | Requirement | Evidence |
| --- | --- | --- |
| MR-SM-001 | SEC and Alpaca transports use reviewed fixed destinations; redirects or caller-selected hosts are impossible | strict config parsers, fixed-host helpers, helper unit tests |
| MR-SM-002 | Credentials stay in macOS Keychain and cross only a private length-prefixed pipe; values never enter arguments, logs, receipts, snapshots, SQLite, or API responses | secret boundary tests, helper bootstrap tests, source inspection |
| MR-SM-003 | Exact response bytes and a receipt are durable before provider parsing | `SecurityMasterIngestion::ingest`, archive integration tests |
| MR-SM-004 | Malformed, oversized, empty, or semantically invalid payloads create quality evidence and quarantine without activation | adapter and quarantine tests |
| MR-SM-005 | Every accepted provider snapshot is immutable and byte-verified; the history catalog retains corrections rather than overwriting prior knowledge | repository history tests |
| MR-SM-006 | As-of resolution chooses only the latest snapshot from each provider received by the requested cutoff | multi-source no-look-ahead regression test |
| MR-SM-007 | Identity joins require exact symbol plus normalized venue; duplicate or multiple clusters remain ambiguous | identity policy parser and resolver tests |
| MR-SM-008 | Company name, security type, venue, symbol, status, and tradability are arbitrated separately by versioned provider priorities | config fingerprint, field-projection regression test, OWL/SHACL shapes |
| MR-SM-009 | Agreement, single-source values, conflicts, selected values, and every considered claim retain provider, receipt, snapshot, and known-from lineage | API integration test and `identity-field-arbitration.rq` |
| MR-SM-010 | The immutable provider subject is never rewritten and every projection remains provisional | API contract, SHACL `observationSubjectRewritten false` |
| MR-SM-011 | Reference ingestion exposes no account, position, broker mutation, or order endpoint; `orders_permitted` remains false | fixed helper path, source contract test, public-route test |
| MR-SM-012 | Private automation is bounded by refresh and retry intervals; the public service cannot trigger either refresh | config bounds and API integration tests |

Known limitations: neither source supplies authoritative issuer/security
effective dates for this use. SEC does not guarantee the association file's
accuracy or scope. Alpaca tradability describes its platform at receipt time.
The projection must therefore remain provisional until a licensed reference
source with corporate-action history and permanent identifiers is introduced.
