import { FormEvent, useEffect, useState } from "react";
import {
  forgetAlpacaMarketCredentials,
  loadLiveMarket,
  startLiveMarket,
  stopLiveMarket,
  storeAlpacaMarketCredentials
} from "../api";
import { compactFingerprint, formatUtcTime } from "../format";
import type { DemoBundle, LiveMarketHealth, LiveMarketObservation } from "../types";

interface LiveDataPanelProps {
  mode: DemoBundle["mode"];
  editable: boolean;
  onClose: () => void;
}

type Feed = "iex" | "sip" | "delayed_sip" | "test";

export function LiveDataPanel({ mode, editable, onClose }: LiveDataPanelProps) {
  const [health, setHealth] = useState<LiveMarketHealth | null>(null);
  const [keyId, setKeyId] = useState("");
  const [secretKey, setSecretKey] = useState("");
  const [feed, setFeed] = useState<Feed>("iex");
  const [symbols, setSymbols] = useState("AAPL, MSFT, SPY");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    let controller = new AbortController();
    async function refresh() {
      try {
        const next = await loadLiveMarket(mode, controller.signal);
        if (active) {
          setHealth(next);
          setError("");
        }
      } catch (caught) {
        if (active && !(caught instanceof DOMException && caught.name === "AbortError")) {
          setError(message(caught));
        }
      }
    }
    void refresh();
    const timer = window.setInterval(() => {
      controller.abort();
      controller = new AbortController();
      void refresh();
    }, 2_000);
    return () => {
      active = false;
      controller.abort();
      window.clearInterval(timer);
    };
  }, [mode]);

  async function saveCredentials(event: FormEvent) {
    event.preventDefault();
    const submittedKeyId = keyId;
    const submittedSecret = secretKey;
    setKeyId("");
    setSecretKey("");
    setBusy(true);
    setError("");
    try {
      setHealth(
        await storeAlpacaMarketCredentials(mode, submittedKeyId, submittedSecret)
      );
    } catch (caught) {
      setError(message(caught));
    } finally {
      setBusy(false);
    }
  }

  async function startObservation(event: FormEvent) {
    event.preventDefault();
    const selected = symbols
      .split(",")
      .map((value) => value.trim().toUpperCase())
      .filter(Boolean);
    setBusy(true);
    setError("");
    try {
      setHealth(await startLiveMarket(mode, feed, selected));
    } catch (caught) {
      setError(message(caught));
    } finally {
      setBusy(false);
    }
  }

  async function stopObservation() {
    setBusy(true);
    setError("");
    try {
      setHealth(await stopLiveMarket(mode));
    } catch (caught) {
      setError(message(caught));
    } finally {
      setBusy(false);
    }
  }

  async function forgetCredentials() {
    setBusy(true);
    setError("");
    try {
      setHealth(await forgetAlpacaMarketCredentials(mode));
    } catch (caught) {
      setError(message(caught));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="dialog-backdrop" role="presentation">
      <section
        className="flow-dialog live-data-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="live-data-title"
      >
        <header className="settings-header">
          <div>
            <p className="eyebrow">Read-only observation</p>
            <h2 id="live-data-title">Watch actual market messages arrive</h2>
            <p>Every frame is receipted before it is checked, projected, or shown.</p>
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close live data">
            ×
          </button>
        </header>

        <div className="live-data-content">
          <section className="live-safety-note">
            <span aria-hidden="true">✓</span>
            <div>
              <strong>Observation only</strong>
              <p>This connector has no broker endpoint, order route, recommendation, margin, shorting, or options capability.</p>
            </div>
          </section>

          {!health && !error && <p className="flow-loading">Checking the private connector…</p>}
          {error && <p className="notice notice-error" role="alert">{error}</p>}

          {health && (
            <>
              <section className={`live-status state-${health.state}`} aria-live="polite">
                <div>
                  <span className="live-pulse" aria-hidden="true" />
                  <div>
                    <strong>{stateLabel(health)}</strong>
                    <p>{statusCopy(health)}</p>
                  </div>
                </div>
                {health.running && (
                  <button className="button button-quiet" type="button" onClick={stopObservation} disabled={busy}>
                    Stop safely
                  </button>
                )}
              </section>

              {!editable && (
                <p className="plain-note">
                  The public showcase cannot receive or use credentials. Open this panel on the private local admin service to configure observation.
                </p>
              )}

              {editable && !health.credentials_configured && (
                <form className="live-setup" onSubmit={saveCredentials}>
                  <p className="step-label">Step 1</p>
                  <h3>Keep the market-data key in macOS Keychain</h3>
                  <p>The values travel only to this loopback service and are cleared from the form immediately. They are never written to Git, logs, SQLite, or the archive.</p>
                  <label htmlFor="alpaca-key-id">Alpaca API key ID</label>
                  <input
                    id="alpaca-key-id"
                    value={keyId}
                    onChange={(event) => setKeyId(event.target.value)}
                    autoComplete="off"
                    spellCheck={false}
                    required
                  />
                  <label htmlFor="alpaca-secret-key">Alpaca secret key</label>
                  <input
                    id="alpaca-secret-key"
                    type="password"
                    value={secretKey}
                    onChange={(event) => setSecretKey(event.target.value)}
                    autoComplete="new-password"
                    spellCheck={false}
                    required
                  />
                  <button className="button button-primary" type="submit" disabled={busy}>
                    {busy ? "Saving securely…" : "Save to Keychain"}
                  </button>
                </form>
              )}

              {editable && health.credentials_configured && !health.running && (
                <form className="live-setup" onSubmit={startObservation}>
                  <p className="step-label">Step 2</p>
                  <h3>Choose a small, reviewable stream</h3>
                  <label htmlFor="live-feed">Market-data feed</label>
                  <select
                    id="live-feed"
                    value={feed}
                    onChange={(event) => {
                      const next = event.target.value as Feed;
                      setFeed(next);
                      if (next === "test") setSymbols("FAKEPACA");
                    }}
                  >
                    <option value="iex">IEX · basic account starting point</option>
                    <option value="delayed_sip">Delayed SIP · consolidated, delayed</option>
                    <option value="sip">SIP · subscription required</option>
                    <option value="test">Alpaca test stream · FAKEPACA</option>
                  </select>
                  <label htmlFor="live-symbols">Ticker watchlist</label>
                  <input
                    id="live-symbols"
                    value={symbols}
                    onChange={(event) => setSymbols(event.target.value)}
                    disabled={feed === "test"}
                    spellCheck={false}
                  />
                  <small>1–30 unique tickers. Start small so gaps, rates, and storage are easy to inspect.</small>
                  <div className="live-setup-actions">
                    <button className="button button-primary" type="submit" disabled={busy}>
                      {busy ? "Starting observer…" : "Start observing"}
                    </button>
                    <button className="button button-quiet" type="button" onClick={forgetCredentials} disabled={busy}>
                      Forget Keychain credentials
                    </button>
                  </div>
                </form>
              )}

              {(health.started_at_utc || health.recent.length > 0) && (
                <section className="live-observations" aria-labelledby="live-observations-title">
                  <div className="section-heading-row">
                    <div>
                      <p className="step-label">Observed evidence</p>
                      <h3 id="live-observations-title">Latest accepted messages</h3>
                    </div>
                    <span>{health.feed?.toUpperCase()} · {health.symbols.join(", ")}</span>
                  </div>
                  <div className="live-counts" aria-label="Live ingestion counts">
                    <span><strong>{health.frames_received.toLocaleString()}</strong> frames</span>
                    <span><strong>{health.observations_received.toLocaleString()}</strong> observations</span>
                    <span><strong>{health.gap_markers}</strong> gaps</span>
                    <span><strong>{health.quarantined_frames}</strong> quarantined</span>
                  </div>
                  {health.recent.length === 0 ? (
                    <p className="plain-note">Waiting for the first provider observation. Connection and subscription control frames are still archived.</p>
                  ) : (
                    <div className="live-observation-list">
                      {health.recent.slice(0, 20).map((observation) => (
                        <ObservationRow key={observation.observation_id} observation={observation} />
                      ))}
                    </div>
                  )}
                </section>
              )}

              <details className="technical-details flow-details">
                <summary>Show storage and recovery evidence</summary>
                <dl className="detail-list">
                  <div><dt>Provider</dt><dd>Alpaca market data</dd></div>
                  <div><dt>Provider time</dt><dd>{health.last_provider_at_utc ? formatUtcTime(health.last_provider_at_utc) : "Not observed"}</dd></div>
                  <div><dt>Receipt time</dt><dd>{health.last_received_at_utc ? formatUtcTime(health.last_received_at_utc) : "Not observed"}</dd></div>
                  <div><dt>Receipt</dt><dd><code>{health.last_receipt_id ? compactFingerprint(health.last_receipt_id) : "None"}</code></dd></div>
                  <div><dt>Configuration</dt><dd><code>{health.configuration_fingerprint ? compactFingerprint(health.configuration_fingerprint) : "Not activated"}</code></dd></div>
                  <div><dt>Reconnects</dt><dd>{health.reconnects}</dd></div>
                  <div><dt>Semantic duplicates</dt><dd>{health.semantic_duplicates}</dd></div>
                  <div><dt>CDC events</dt><dd>{health.canonical_events_written.toLocaleString()}</dd></div>
                </dl>
                <p className="plain-note">
                  Original frames and receipts are immutable. Valid observations also enter UTC-partitioned hot and warm CDC storage. Every reconnect leaves a gap marker; no missing interval is silently filled.
                </p>
              </details>
            </>
          )}
        </div>

        <div className="settings-actions">
          <button className="button button-primary" type="button" onClick={onClose}>Done</button>
        </div>
      </section>
    </div>
  );
}

function ObservationRow({ observation }: { observation: LiveMarketObservation }) {
  return (
    <details className="live-observation">
      <summary>
        <span>{observation.symbol}</span>
        <div>
          <strong>{observationLabel(observation)}</strong>
          <small>{formatUtcTime(observation.provider_timestamp_utc)} provider time</small>
        </div>
        <b aria-hidden="true">+</b>
      </summary>
      <dl className="detail-list">
        <div><dt>Kind</dt><dd>{observation.kind}</dd></div>
        <div><dt>Provider time</dt><dd>{observation.provider_timestamp_raw}</dd></div>
        <div><dt>Received</dt><dd>{formatUtcTime(observation.received_at_utc)}</dd></div>
        <div><dt>Message</dt><dd><code>{compactFingerprint(observation.observation_id)}</code></dd></div>
        <div><dt>Raw frame</dt><dd><code>{compactFingerprint(observation.raw_frame_sha256)}</code></dd></div>
      </dl>
      <p>This is an external source observation, not a canonical fact or recommendation.</p>
    </details>
  );
}

function observationLabel(observation: LiveMarketObservation): string {
  if (observation.kind === "trade" && observation.price_micros !== null) {
    return `Trade ${money(observation.price_micros)} · ${observation.size ?? 0} shares`;
  }
  if (
    observation.kind === "quote" &&
    observation.bid_price_micros !== null &&
    observation.ask_price_micros !== null
  ) {
    return `${money(observation.bid_price_micros)} bid · ${money(observation.ask_price_micros)} ask`;
  }
  return `Trading status · ${observation.status_code ?? "unknown"}`;
}

function money(micros: number): string {
  return new Intl.NumberFormat("en-US", {
    style: "currency",
    currency: "USD",
    minimumFractionDigits: 2,
    maximumFractionDigits: 4
  }).format(micros / 1_000_000);
}

function stateLabel(health: LiveMarketHealth): string {
  if (!health.credentials_configured) return "Credentials are not configured";
  const labels: Record<LiveMarketHealth["state"], string> = {
    idle: "Ready to configure",
    connecting: "Connecting securely",
    running: "Observations are arriving",
    reconnecting: "Reconnecting with a visible gap",
    stopping: "Stopping the observer",
    stopped: "Observer stopped",
    degraded: "Observer needs review"
  };
  return labels[health.state];
}

function statusCopy(health: LiveMarketHealth): string {
  if (health.last_error) return health.last_error;
  if (!health.credentials_configured) return "Add an Alpaca market-data key when you are ready.";
  if (health.running) return "Raw frames, receipts, quality results, and CDC records are being preserved.";
  return "The key is available to the private observer, but no connection is active.";
}

function message(value: unknown): string {
  return value instanceof Error ? value.message : "The live market observer is unavailable.";
}
