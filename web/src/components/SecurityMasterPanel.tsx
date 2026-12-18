import { FormEvent, useEffect, useState } from "react";
import {
  loadConnectorStatus,
  loadSecurityMaster,
  refreshSecurityMaster
} from "../api";
import { compactFingerprint, formatUtcTime, hostLabel } from "../format";
import type {
  ConnectorStatus,
  DemoBundle,
  SecurityMasterSnapshot
} from "../types";

export function SecurityMasterPanel({
  mode,
  editable,
  onClose
}: {
  mode: DemoBundle["mode"];
  editable: boolean;
  onClose: () => void;
}) {
  const [snapshot, setSnapshot] = useState<SecurityMasterSnapshot | null>(null);
  const [connectors, setConnectors] = useState<ConnectorStatus | null>(null);
  const [query, setQuery] = useState("");
  const [contact, setContact] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    void Promise.all([loadSecurityMaster(mode), loadConnectorStatus(mode)])
      .then(([nextSnapshot, nextConnectors]) => {
        if (!active) return;
        setSnapshot(nextSnapshot);
        setConnectors(nextConnectors);
      })
      .catch((caught: unknown) => {
        if (active) setError(errorMessage(caught));
      });
    return () => {
      active = false;
    };
  }, [mode]);

  async function search(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError("");
    try {
      setSnapshot(await loadSecurityMaster(mode, query));
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  async function refresh() {
    if (!contact.trim()) {
      setError("Enter the contact email SEC requires for fair-access requests.");
      return;
    }
    setBusy(true);
    setError("");
    try {
      setSnapshot(await refreshSecurityMaster(mode, contact.trim()));
      setContact("");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="dialog-backdrop" role="presentation">
      <section
        className="flow-dialog universe-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="universe-title"
      >
        <header className="settings-header">
          <div>
            <p className="eyebrow">Security master</p>
            <h2 id="universe-title">Explore what each ticker refers to</h2>
            <p>Company, security, listing, and symbol stay separate—and every external row remains a claim.</p>
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close universe">
            ×
          </button>
        </header>

        {!snapshot && !error && <p className="flow-loading">Preparing the universe…</p>}
        {error && <p className="notice notice-error" role="alert">{error}</p>}

        {snapshot && (
          <div className="universe-content">
            <section className={`universe-status ${snapshot.fictional ? "is-fictional" : "is-external"}`}>
              <span aria-hidden="true">{snapshot.fictional ? "○" : "✓"}</span>
              <div>
                <strong>{snapshot.fictional ? "Fictional seed universe" : "SEC provider claims loaded"}</strong>
                <p>
                  {snapshot.fictional
                    ? "Four clearly fictional identities keep the guided replay usable."
                    : `${snapshot.counts.entries.toLocaleString()} ticker/exchange associations are available for exploration.`}
                </p>
              </div>
            </section>

            <div className="universe-counts" aria-label="Security master summary">
              <span><strong>{snapshot.counts.entries.toLocaleString()}</strong> associations</span>
              <span><strong>{snapshot.counts.issuers.toLocaleString()}</strong> issuers</span>
              <span><strong>{snapshot.counts.exchanges}</strong> venues</span>
            </div>

            <form className="universe-search" onSubmit={search}>
              <label htmlFor="universe-query">Find a company, ticker, or CIK</label>
              <div>
                <input
                  id="universe-query"
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  placeholder="Try AAPL or Apple"
                />
                <button className="button button-primary" type="submit" disabled={busy}>Search</button>
              </div>
            </form>

            <div className="universe-results" aria-live="polite">
              {snapshot.entries.length === 0 ? (
                <p className="plain-note">No provider claim matched that search.</p>
              ) : (
                snapshot.entries.map((entry) => (
                  <details className="universe-entry" key={entry.claim_id}>
                    <summary>
                      <span>{entry.symbol}</span>
                      <div><strong>{entry.company_name}</strong><small>{entry.exchange} · source claim</small></div>
                      <b aria-hidden="true">+</b>
                    </summary>
                    <ol>
                      <li><span>Company claim</span><code>{entry.issuer_id}</code></li>
                      <li><span>Projected security</span><code>{entry.security_id}</code></li>
                      <li><span>Projected listing</span><code>{entry.listing_id}</code></li>
                      <li><span>Time-bounded symbol</span><code>{entry.symbol_assignment_id}</code></li>
                    </ol>
                    <p>
                      {entry.cik ? `SEC CIK ${entry.cik}. ` : ""}
                      This row has not been promoted to canonical truth.
                    </p>
                  </details>
                ))
              )}
            </div>

            {snapshot.fictional && editable && connectors?.security_master.enabled && (
              <details className="universe-refresh">
                <summary>Load current SEC ticker associations</summary>
                <p>
                  This fixed-destination refresh stores the raw SEC response and receipt before parsing.
                  SEC asks automated clients to identify a contact; the email is used for that request only and is not stored.
                </p>
                <label htmlFor="sec-contact">SEC fair-access contact email</label>
                <input
                  id="sec-contact"
                  type="email"
                  autoComplete="email"
                  value={contact}
                  onChange={(event) => setContact(event.target.value)}
                  placeholder="you@example.com"
                />
                <button className="button button-primary" type="button" onClick={refresh} disabled={busy}>
                  {busy ? "Loading and checking…" : "Load SEC claims"}
                </button>
              </details>
            )}

            {snapshot.fictional && !editable && (
              <p className="plain-note">
                External refresh is available only on the private local admin service. The public showcase stays read-only.
              </p>
            )}

            <details className="technical-details flow-details">
              <summary>Show provenance and connector boundaries</summary>
              <dl className="detail-list">
                <div><dt>Provider</dt><dd>{snapshot.provider_id}</dd></div>
                <div><dt>Source</dt><dd>{hostLabel(snapshot.source_url)}</dd></div>
                <div><dt>Received</dt><dd>{formatUtcTime(snapshot.received_at_utc)}</dd></div>
                <div><dt>Computed</dt><dd>{formatUtcTime(snapshot.computed_at_utc)}</dd></div>
                <div><dt>Snapshot</dt><dd><code>{compactFingerprint(snapshot.snapshot_id)}</code></dd></div>
                <div><dt>Duplicates</dt><dd>{snapshot.counts.semantic_duplicates}</dd></div>
                <div><dt>Alpaca market adapter</dt><dd>{connectors?.market_data.transport_state ?? "Checking"} · no orders</dd></div>
              </dl>
            </details>

            <p className="plain-note flow-note">
              SEC says this association file is periodically updated and does not guarantee accuracy or scope. Market Radar therefore preserves it as evidence and projects identities without declaring them true.
            </p>
          </div>
        )}

        <div className="settings-actions">
          <button className="button button-primary" type="button" onClick={onClose}>Done</button>
        </div>
      </section>
    </div>
  );
}

function errorMessage(value: unknown): string {
  return value instanceof Error ? value.message : "The security master is unavailable.";
}
