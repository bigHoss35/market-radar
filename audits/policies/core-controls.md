# Core audit controls

1. No credential or secret value appears in source, Git history, logs, SQLite,
   RDF, manifests, fixtures, CI output, container layers, or chat transcripts.
2. Every source artifact has a content hash and one or more immutable receipts.
3. Every derived output has a generating activity and reproducibility lineage.
4. Knowledge-time replay excludes records first seen after the cutoff.
5. Semantic deduplication preserves every receipt and resolution decision.
6. Predictions remain unverified claims until evaluated; evaluation never turns
   them into observations.
7. Training and evaluation datasets have explicit point-in-time cutoffs and
   leakage audit results.
8. Simulation records scenario, clock mode, event-tape hash, initial-state hash,
   seed, policies, code, configuration, and runtime.
9. UI answers cite evidence and distinguish observation from derivation.
10. Current execution paths and examples are paper-only.
11. Public-demo artifacts are fictional or redistribution-safe.
12. Restore-and-replay drills reproduce declared closing fingerprints.
13. Security-master provider rows remain claims; a ticker is never treated as a
    permanent company or security identity.
14. External security-master refresh stores raw bytes and a receipt before
    parsing, uses only the reviewed fixed destination, and quarantines failures.
15. Provider event time and server receipt time remain distinct on every live
    market observation; original timestamp precision remains available.
16. Market-data adapters expose no broker or order route and cannot activate
    themselves from public UI input.
17. Local market-data credentials enter only through a loopback admin request,
    are stored as one atomic macOS Keychain item, are passed to the fixed-host
    transport over private pipes, and are never returned by an API.
18. Every actual provider frame is stored with an immutable receipt before
    parsing; invalid frames receive quality evidence and a quarantine marker.
19. Every lost live connection emits an immutable gap marker. Continuity stays
    unknown until an explicit backfill activity resolves or classifies the gap.
20. A live observer activation is bounded to 1-30 explicit symbols and a
    reviewed feed, timeout and reconnect limit; it cannot use a wildcard ticker
    subscription or an arbitrary host.
21. Historical recovery uses only the reviewed market-data host and explicit
    interval, feed, symbol, page, byte and timeout caps. Every HTTP result is
    stored and receipted before adapter parsing; denial and truncation are not
    success.
22. External replay publication is explicit, immutable and namespaced away from
    the fictional replay. Semantic deduplication retains all delivery receipts
    and never upgrades a provider observation into canonical truth.
