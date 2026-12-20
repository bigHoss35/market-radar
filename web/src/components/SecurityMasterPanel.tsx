import { FormEvent, useEffect, useState } from "react";
import {
  loadConnectorStatus,
  loadSecurityMaster,
  refreshAlpacaSecurityMaster,
  refreshSecurityMaster,
  resolveSecurityMaster
} from "../api";
import { compactFingerprint, formatUtcTime, hostLabel } from "../format";
import type {
  ConnectorStatus,
  DemoBundle,
  IdentityResolution,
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
  const [resolution, setResolution] = useState<IdentityResolution | null>(null);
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
      const nextSnapshot = await loadSecurityMaster(mode, query);
      setSnapshot(nextSnapshot);
      const entered = query.trim();
      const ticker = entered.toUpperCase();
      const tickerShaped = /^[A-Z0-9.-]{1,15}$/.test(ticker);
      const namesExactTicker = nextSnapshot.entries.some(
        (entry) => entry.symbol === ticker
      );
      if (tickerShaped && (entered === ticker || namesExactTicker)) {
        setResolution(await resolveSecurityMaster(mode, ticker));
      } else {
        setResolution(null);
      }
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
      setResolution(null);
      setContact("");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  async function refreshAlpaca() {
    setBusy(true);
    setError("");
    try {
      setSnapshot(await refreshAlpacaSecurityMaster(mode));
      setResolution(null);
      setConnectors(await loadConnectorStatus(mode));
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
                <strong>
                  {snapshot.fictional
                    ? "Fictional seed universe"
                    : snapshot.mode === "multi-source-projection"
                      ? "SEC and Alpaca claims are being compared"
                      : "One external source is loaded"}
                </strong>
                <p>
                  {snapshot.fictional
                    ? "Four clearly fictional identities keep the guided replay usable."
                    : snapshot.mode === "multi-source-projection"
                      ? `${snapshot.counts.entries.toLocaleString()} identities are projected from ${snapshot.counts.providers} independent sources.`
                      : `${snapshot.counts.entries.toLocaleString()} source claims are available for exploration.`}
                </p>
              </div>
            </section>

            <div className="universe-counts" aria-label="Security master summary">
              <span><strong>{snapshot.counts.entries.toLocaleString()}</strong> associations</span>
              <span><strong>{snapshot.counts.issuers.toLocaleString()}</strong> issuers</span>
              <span><strong>{snapshot.counts.exchanges}</strong> venues</span>
              {snapshot.counts.providers && <span><strong>{snapshot.counts.providers}</strong> sources</span>}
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

            {resolution && (
              <section className={`identity-resolution is-${resolution.status}`} aria-live="polite">
                <div className="identity-resolution-heading">
                  <div>
                    <p className="eyebrow">Best available identity</p>
                    <h3>{resolutionTitle(resolution)}</h3>
                  </div>
                  <span>Provisional projection</span>
                </div>

                {resolution.selected ? (
                  <>
                    <p className="identity-lead">
                      <strong>{resolution.selected.symbol}</strong> currently leads to one supported path.
                      The original market observation keeps its own provider identity.
                    </p>
                    <ol className="identity-path">
                      <li><span>Company</span><strong>{resolution.selected.company_name}</strong><code>{resolution.selected.company_id}</code></li>
                      <li><span>Security</span><strong>Provider-projected security</strong><code>{resolution.selected.security_id}</code></li>
                      <li><span>Listing</span><strong>{resolution.selected.venue}</strong><code>{resolution.selected.listing_id}</code></li>
                      <li><span>Symbol assignment</span><strong>{resolution.selected.symbol}</strong><code>{resolution.selected.symbol_assignment_id}</code></li>
                    </ol>
                  </>
                ) : (
                  <p className="identity-lead">
                    {resolution.rationale} Nothing was silently linked or renamed.
                  </p>
                )}

                {resolution.field_projection && (
                  <details className="identity-fusion" open={resolution.field_projection.conflict_count > 0}>
                    <summary>
                      How the sources {resolution.field_projection.conflict_count > 0 ? "disagree" : "fit together"}
                    </summary>
                    <p>
                      Each row is selected independently by policy. A conflict stays visible and never deletes either source claim.
                    </p>
                    <div className="identity-field-list">
                      {resolution.field_projection.fields.map((field) => (
                        <details className={`identity-field is-${field.agreement}`} key={field.field}>
                          <summary>
                            <span>{fieldLabel(field.field)}</span>
                            <strong>{displayFieldValue(field.selected_value)}</strong>
                            <small>{agreementLabel(field.agreement)}</small>
                          </summary>
                          <ul>
                            {field.evidence.map((evidence) => (
                              <li key={`${field.field}-${evidence.claim_id}`}>
                                <span>{providerLabel(evidence.provider_id)}</span>
                                <strong>{displayFieldValue(evidence.value)}</strong>
                                <small>known {formatUtcTime(evidence.known_from_utc)}</small>
                              </li>
                            ))}
                          </ul>
                        </details>
                      ))}
                    </div>
                  </details>
                )}

                <details className="identity-why">
                  <summary>Why did the resolver say this?</summary>
                  <p>{resolution.rationale}</p>
                  <dl className="detail-list">
                    <div><dt>Observation stays at</dt><dd><code>{resolution.provider_subject_id}</code></dd></div>
                    <div><dt>Knowledge cutoff</dt><dd>{formatUtcTime(resolution.knowledge_at_utc)}</dd></div>
                    <div><dt>Snapshot received</dt><dd>{formatUtcTime(resolution.snapshot_received_at_utc)}</dd></div>
                    <div><dt>Claims considered</dt><dd>{resolution.candidate_count}</dd></div>
                    <div><dt>Snapshots considered</dt><dd>{resolution.snapshots_considered}</dd></div>
                    <div><dt>Policy</dt><dd><code>{compactFingerprint(resolution.policy.fingerprint)}</code></dd></div>
                  </dl>
                  <p className="identity-caveat">{resolution.uncertainties[1]}</p>
                </details>
              </section>
            )}

            <div className="universe-results" aria-live="polite">
              {snapshot.entries.length === 0 ? (
                <p className="plain-note">No provider claim matched that search.</p>
              ) : (
                snapshot.entries.map((entry) => (
                  <details className="universe-entry" key={entry.claim_id}>
                    <summary>
                      <span>{entry.symbol}</span>
                      <div>
                        <strong>{entry.company_name}</strong>
                        <small>
                          {entry.exchange} · {entry.source_claim_count > 1
                            ? `${entry.source_claim_count} source claims`
                            : "source claim"}
                        </small>
                      </div>
                      <b aria-hidden="true">+</b>
                    </summary>
                    <ol>
                      <li><span>Company claim</span><code>{entry.issuer_id}</code></li>
                      <li><span>Projected security</span><code>{entry.security_id}</code></li>
                      <li><span>Projected listing</span><code>{entry.listing_id}</code></li>
                      <li><span>Time-bounded symbol</span><code>{entry.symbol_assignment_id}</code></li>
                      {entry.asset_id && <li><span>Alpaca asset</span><code>{entry.asset_id}</code></li>}
                    </ol>
                    <p>
                      {entry.cik ? `SEC CIK ${entry.cik}. ` : ""}
                      {entry.asset_status ? `Asset status ${entry.asset_status}. ` : ""}
                      {entry.tradable !== null ? `Tradable at Alpaca: ${entry.tradable ? "yes" : "no"}. ` : ""}
                      This projection has not been promoted to canonical truth.
                    </p>
                  </details>
                ))
              )}
            </div>

            {editable && connectors?.security_master.enabled && (
              <details className="universe-refresh" open={snapshot.fictional}>
                <summary>Bring in reference claims</summary>
                <div className="reference-source-card">
                  <div>
                    <strong>Alpaca asset catalog</strong>
                    <p>
                      Read-only asset IDs, names, symbols, venues, status, and tradability. The local service refreshes this automatically every {connectors.security_master.alpaca_refresh_interval_hours} hours.
                    </p>
                    <small>
                      {connectors.market_data.credentials_configured
                        ? `Automation is ${connectors.security_master.alpaca_refresh_state.replaceAll("-", " ")}.`
                        : "Add Alpaca paper keys in Operations → Market data connection first."}
                    </small>
                  </div>
                  <button
                    className="button button-primary"
                    type="button"
                    onClick={refreshAlpaca}
                    disabled={busy || !connectors.market_data.credentials_configured}
                  >
                    {busy ? "Loading and checking…" : "Load Alpaca claims now"}
                  </button>
                </div>
                <div className="reference-source-card">
                  <div>
                    <strong>SEC ticker associations</strong>
                    <p>
                      Issuer CIK, name, ticker, and exchange from the fixed SEC file. Your contact is sent to SEC for this request only.
                    </p>
                  </div>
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
                </div>
              </details>
            )}

            {!editable && (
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
                {snapshot.counts.historical_snapshots && <div><dt>Historical snapshots</dt><dd>{snapshot.counts.historical_snapshots}</dd></div>}
                <div><dt>Alpaca market adapter</dt><dd>{connectors?.market_data.transport_state ?? "Checking"} · no orders</dd></div>
              </dl>
            </details>

            <p className="plain-note flow-note">
              SEC does not guarantee its association file’s accuracy or scope, and Alpaca describes availability on its own platform. Market Radar preserves both as timestamped evidence and projects fields without declaring either source to be objective truth.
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

function resolutionTitle(resolution: IdentityResolution): string {
  switch (resolution.status) {
    case "resolved-provisional":
      return `${resolution.observed_symbol} has one supported path`;
    case "ambiguous":
      return `${resolution.observed_symbol} has more than one possible path`;
    case "not-known-at-cutoff":
      return `${resolution.observed_symbol} was not known yet`;
    case "unresolved":
      return `${resolution.observed_symbol} has no identity claim yet`;
  }
}

function fieldLabel(field: string): string {
  return {
    company_name: "Company name",
    security_type: "Security type",
    venue: "Venue",
    symbol: "Symbol",
    status: "Asset status",
    tradable: "Tradable at Alpaca"
  }[field] ?? field;
}

function displayFieldValue(value: string | null): string {
  if (value === null || value === "") return "Unknown";
  if (value === "true") return "Yes";
  if (value === "false") return "No";
  return value.replaceAll("_", " ");
}

function agreementLabel(agreement: string): string {
  return {
    agreed: "sources agree",
    "single-source": "one source",
    conflict: "sources differ",
    unknown: "not supplied"
  }[agreement] ?? agreement;
}

function providerLabel(provider: string): string {
  return {
    "sec-edgar-company-tickers-exchange": "SEC",
    "alpaca-paper-assets": "Alpaca",
    "fictional-market-session": "Fictional demo"
  }[provider] ?? provider;
}
