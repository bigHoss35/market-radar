# Always-on deployment and secret boundary

Market Radar is designed to become an always-on service, while the public
showcase remains read-only. The deployment has two security planes:

1. The public UI and read API may expose fictional replay, provenance, and
   audit evidence. They have no connector credentials and no mutation routes.
2. The private ingestion/admin service receives source events, writes immutable
   receipts and raw objects, and may resolve connector secrets. Its network and
   identity policies are separate from the public service.

Production secret values are created directly in a cloud secret manager. A
cluster secret operator or CSI driver projects each value as a file under
`/run/secrets/market-radar`. Repository configuration stores only the `file:`
references in `config/v2-connectors.conf`. The process rejects paths outside
the configured root, symlink escapes, non-regular files, files above 8 KiB,
empty or NUL-containing values, and permissive Unix modes.

The Rust secret wrapper has no `Display` implementation, redacts `Debug`, is
not cloneable, and clears its byte buffer when dropped. APIs must use a secret
only at the connector authentication boundary and must never return, persist,
fingerprint, or log the value. Environment references are an explicit local
development exception and are disabled by the committed production config.

Enabling a market connector requires all of the following:

- an authenticated private workload identity;
- projected secrets from the chosen secret manager;
- outbound allowlisting for the documented source endpoint;
- sequence-gap detection, reconnect, and backfill tests;
- raw and receipt storage with retention and restore tests;
- dashboards and alerts that contain identifiers and counts, never payload
  credentials; and
- a reviewed Argo rollout with a fast rollback path.

Broker/order credentials are a separate future boundary. They are not accepted
by the current application and must not be added merely because a market-data
connector is enabled.

## Private local development

The loopback-only editable service supports one local alternative for the
read-only Alpaca market-data observer. The **Live data** form sends the key ID
and secret once to the local service, then clears both fields before awaiting a
response. Browser local storage, session storage, SQLite and the operational
archive are not used.

The service stores both values atomically in one macOS Keychain generic-password
item. `/usr/bin/security` receives the combined value through standard input
with `-w` as the final option, never as a command argument. Loading uses a pipe
directly into the fixed-host transport bootstrap. API status exposes only
configured/not-configured. Stopping the observer drops and clears the in-memory
Rust wrapper; **Forget Keychain credentials** removes the item while stopped.

This local ceremony is not the hosted deployment design. Public services reject
all credential and observer mutations, and production continues to require
projected secret files and private workload identity.
