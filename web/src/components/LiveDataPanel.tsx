import { FormEvent, useEffect, useState } from "react";
import {
  forgetAlpacaMarketCredentials,
  loadDailyIngestionCoordinator,
  loadExternalMarketReplay,
  loadLiveMarket,
  loadMarketSessionRecorder,
  publishLiveMarketReplay,
  setMarketSessionRecorderEnabled,
  startLiveMarket,
  stopLiveMarket,
  storeAlpacaMarketCredentials
} from "../api";
import { compactFingerprint, formatUtcTime } from "../format";
import type {
  DailyIngestionCoordinatorHealth,
  DemoBundle,
  ExternalMarketReplay,
  LiveMarketHealth,
  LiveMarketObservation,
  MarketSessionRecorderHealth
} from "../types";

interface LiveDataPanelProps {
  mode: DemoBundle["mode"];
  editable: boolean;
  onBack: () => void;
  onClose: () => void;
}

type Feed = "iex" | "sip" | "delayed_sip" | "test";

export function LiveDataPanel({ mode, editable, onBack, onClose }: LiveDataPanelProps) {
  const [health, setHealth] = useState<LiveMarketHealth | null>(null);
  const [recorder, setRecorder] = useState<MarketSessionRecorderHealth | null>(null);
  const [coordinator, setCoordinator] = useState<DailyIngestionCoordinatorHealth | null>(null);
  const [keyId, setKeyId] = useState("");
  const [secretKey, setSecretKey] = useState("");
  const [feed, setFeed] = useState<Feed>("iex");
  const [symbols, setSymbols] = useState("AAPL, MSFT, SPY");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [replay, setReplay] = useState<ExternalMarketReplay | null>(null);
  const [playhead, setPlayhead] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [replaySymbol, setReplaySymbol] = useState("AAPL");

  useEffect(() => {
    let active = true;
    let controller = new AbortController();
    async function refresh() {
      try {
        const [next, nextRecorder, nextCoordinator] = await Promise.all([
          loadLiveMarket(mode, controller.signal),
          loadMarketSessionRecorder(mode, controller.signal),
          loadDailyIngestionCoordinator(mode, controller.signal)
        ]);
        if (active) {
          setHealth(next);
          setRecorder(nextRecorder);
          setCoordinator(nextCoordinator);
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

  useEffect(() => {
    if (!playing || !replay || replay.points.length < 2) return;
    const timer = window.setInterval(() => {
      setPlayhead((current) => {
        if (current >= replay.points.length - 1) {
          setPlaying(false);
          return current;
        }
        return current + 1;
      });
    }, 650);
    return () => window.clearInterval(timer);
  }, [playing, replay]);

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

  async function toggleRecorder() {
    if (!recorder) return;
    setBusy(true);
    setError("");
    try {
      setRecorder(
        await setMarketSessionRecorderEnabled(mode, recorder, !recorder.enabled)
      );
    } catch (caught) {
      setError(message(caught));
    } finally {
      setBusy(false);
    }
  }

  async function sealReplay() {
    const symbol = health?.symbols[0];
    if (!symbol) return;
    setBusy(true);
    setError("");
    try {
      await publishLiveMarketReplay(mode);
      const next = await loadExternalMarketReplay(mode, symbol);
      setReplay(next);
      setReplaySymbol(symbol);
      setPlayhead(Math.max(0, next.points.length - 1));
      setPlaying(false);
      setHealth(await loadLiveMarket(mode));
    } catch (caught) {
      setError(message(caught));
    } finally {
      setBusy(false);
    }
  }

  async function chooseReplaySymbol(symbol: string) {
    setBusy(true);
    setError("");
    try {
      const next = await loadExternalMarketReplay(mode, symbol);
      setReplay(next);
      setReplaySymbol(symbol);
      setPlayhead(Math.max(0, next.points.length - 1));
      setPlaying(false);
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
            <button className="panel-back" type="button" onClick={onBack}>← Operations</button>
            <p className="eyebrow">Market data connection</p>
            <h2 id="live-data-title">Connect and observe market data</h2>
            <p>Configure one read-only source, then watch every frame enter the receipt-first path.</p>
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close market data connection">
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

              {coordinator && recorder && (
                <section className="live-setup daily-ingestion" aria-labelledby="daily-ingestion-title">
                  <div className="section-heading-row">
                    <div>
                      <p className="step-label">Automatic daily workflow</p>
                      <h3 id="daily-ingestion-title">{coordinatorLabel(coordinator)}</h3>
                    </div>
                    <span>{coordinator.enabled ? "Guarded" : "Paused"}</span>
                  </div>
                  <p>{coordinatorCopy(coordinator)}</p>
                  <ol className="daily-ingestion-steps">
                    <li className={coordinator.identity.ready ? "is-complete" : "is-waiting"}>
                      <span>1</span>
                      <div><strong>Identity first</strong><small>{identityStepCopy(coordinator)}</small></div>
                    </li>
                    <li className={recorder.state === "session-complete" ? "is-complete" : "is-waiting"}>
                      <span>2</span>
                      <div><strong>Record and seal</strong><small>{recorderStepCopy(recorder)}</small></div>
                    </li>
                    <li className={coordinator.session.materialization_state === "materialized" ? "is-complete" : "is-waiting"}>
                      <span>3</span>
                      <div><strong>Build training data</strong><small>{materializationStepCopy(coordinator)}</small></div>
                    </li>
                  </ol>
                  {(coordinator.identity.last_refresh_error || coordinator.session.last_error) && (
                    <p className="notice notice-error" role="alert">
                      {coordinator.session.last_error ?? coordinator.identity.last_refresh_error}
                    </p>
                  )}
                  <details className="technical-details flow-details">
                    <summary>See lineage and safeguards</summary>
                    <dl className="detail-list">
                      <div><dt>Identity snapshot</dt><dd><code>{coordinator.identity.snapshot_id ? compactFingerprint(coordinator.identity.snapshot_id) : "Waiting"}</code></dd></div>
                      <div><dt>Snapshot received</dt><dd>{coordinator.identity.snapshot_received_at_utc ? formatUtcTime(coordinator.identity.snapshot_received_at_utc) : "Not received"}</dd></div>
                      <div><dt>Missing symbols</dt><dd>{coordinator.identity.missing_symbols.join(", ") || "None"}</dd></div>
                      <div><dt>Last session</dt><dd>{coordinator.session.last_session_date ?? "Not sealed yet"}</dd></div>
                      <div><dt>Data product</dt><dd><code>{coordinator.session.last_materialization_id ? compactFingerprint(coordinator.session.last_materialization_id) : "Not built yet"}</code></dd></div>
                      <div><dt>Feature rows</dt><dd>{coordinator.session.feature_rows.toLocaleString()}</dd></div>
                      <div><dt>Mature labels</dt><dd>{coordinator.session.matured_labels.toLocaleString()}</dd></div>
                      <div><dt>Coordinator policy</dt><dd><code>{compactFingerprint(coordinator.configuration_fingerprint)}</code></dd></div>
                    </dl>
                    <p className="plain-note">A committed, fresh identity snapshot must cover every watchlist symbol before the observer can start. Session replay is sealed before private feature and label partitions are built. Training, promotion, broker routing, and orders remain unavailable.</p>
                  </details>
                </section>
              )}

              {recorder && (
                <section className="live-setup session-recorder" aria-labelledby="session-recorder-title">
                  <div className="section-heading-row">
                    <div>
                      <p className="step-label">Always-on recorder</p>
                      <h3 id="session-recorder-title">{recorderLabel(recorder)}</h3>
                    </div>
                    <span>{recorder.enabled ? "On" : "Paused"}</span>
                  </div>
                  <p>{recorderCopy(recorder)}</p>
                  {recorder.next_window && (
                    <p className="plain-note">
                      Next core session opens {formatSessionTime(recorder.next_window.opens_at_utc)} and closes {formatSessionTime(recorder.next_window.closes_at_utc)}.
                    </p>
                  )}
                  {recorder.last_error && (
                    <p className="notice notice-error" role="alert">{recorder.last_error}</p>
                  )}
                  {editable && (
                    <button
                      className={recorder.enabled ? "button button-quiet" : "button button-primary"}
                      type="button"
                      disabled={busy}
                      onClick={toggleRecorder}
                    >
                      {recorder.enabled ? "Pause automatic recording" : "Resume automatic recording"}
                    </button>
                  )}
                  <details className="technical-details flow-details">
                    <summary>Show schedule evidence</summary>
                    <dl className="detail-list">
                      <div><dt>Watchlist</dt><dd>{recorder.symbols.join(", ")}</dd></div>
                      <div><dt>Feed</dt><dd>{recorder.feed.toUpperCase()}</dd></div>
                      <div><dt>Clock</dt><dd>UTC · microsecond representation</dd></div>
                      <div><dt>Exchange zone</dt><dd>{recorder.timezone}</dd></div>
                      <div><dt>Calendar coverage</dt><dd>{recorder.calendar_valid_from} through {recorder.calendar_valid_through}</dd></div>
                      <div><dt>Policy</dt><dd><code>{compactFingerprint(recorder.configuration_fingerprint)}</code></dd></div>
                      <div><dt>Last session audit</dt><dd><code>{recorder.last_summary_fingerprint ? compactFingerprint(recorder.last_summary_fingerprint) : "Not sealed yet"}</code></dd></div>
                    </dl>
                    <p className="plain-note">The scheduler observes NYSE core sessions only, accounts for configured holidays and early closes, and fails closed beyond reviewed calendar coverage. It can record and seal evidence; it cannot place orders.</p>
                  </details>
                </section>
              )}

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
                <details className="technical-details flow-details" open={!recorder?.enabled}>
                  <summary>{recorder?.enabled ? "Run a manual connection test" : "Choose a stream to observe"}</summary>
                  <form className="live-setup" onSubmit={startObservation}>
                    <p className="step-label">Manual observation</p>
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
                </details>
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

              {editable && !health.running && health.canonical_events_written > 0 && (
                <section className="live-setup" aria-labelledby="external-replay-title">
                  <p className="step-label">Step 3</p>
                  <h3 id="external-replay-title">Seal what you observed</h3>
                  <p>
                    Publish a compressed, immutable snapshot only when you are ready to replay it.
                    This stays separate from the fictional teaching tape.
                  </p>
                  <button className="button button-primary" type="button" onClick={sealReplay} disabled={busy}>
                    {busy ? "Sealing replay…" : "Seal replay snapshot"}
                  </button>
                </section>
              )}

              {editable && !health.running && (
                <details className="technical-details flow-details">
                  <summary>Open a stored external replay</summary>
                  <div className="live-setup stored-replay-picker">
                    <label htmlFor="stored-replay-symbol">Ticker symbol</label>
                    <input
                      id="stored-replay-symbol"
                      value={replaySymbol}
                      onChange={(event) => setReplaySymbol(event.target.value.toUpperCase())}
                      maxLength={15}
                      spellCheck={false}
                    />
                    <button
                      className="button button-quiet"
                      type="button"
                      disabled={busy || replaySymbol.length === 0}
                      onClick={() => void chooseReplaySymbol(replaySymbol)}
                    >
                      Open replay
                    </button>
                    <small>Private local archive only. Public redistribution remains disabled.</small>
                  </div>
                </details>
              )}

              {replay && replay.points.length > 0 && (
                <ExternalReplayConsole
                  replay={replay}
                  playhead={playhead}
                  playing={playing}
                  symbols={health.symbols}
                  busy={busy}
                  onChooseSymbol={chooseReplaySymbol}
                  onPlayhead={setPlayhead}
                  onPlaying={setPlaying}
                />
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
                  <div><dt>Gap recovery</dt><dd>{health.last_gap_status ?? "No recovery attempted"}</dd></div>
                  <div><dt>Recovery caps</dt><dd>{health.gap_backfill_config ? `${health.gap_backfill_config.max_symbols} symbols · ${health.gap_backfill_config.max_pages_per_kind} pages/type · ${health.gap_backfill_config.page_limit} rows/page` : "Not activated"}</dd></div>
                  <div><dt>Pages receipted</dt><dd>{health.gap_backfill_pages}</dd></div>
                  <div><dt>Recovered observations</dt><dd>{health.gap_backfill_observations}</dd></div>
                  <div><dt>Sealed replay events</dt><dd>{health.sealed_replay_events}</dd></div>
                  <div><dt>Semantic duplicates</dt><dd>{health.semantic_duplicates}</dd></div>
                  <div><dt>CDC events</dt><dd>{health.canonical_events_written.toLocaleString()}</dd></div>
                </dl>
                <p className="plain-note">
                  Original frames and receipts are immutable. Valid observations also enter UTC-partitioned hot and warm CDC storage. Every reconnect leaves a gap marker and bounded recovery result; an unresolved or capped interval stays visibly unresolved.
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

interface ExternalReplayConsoleProps {
  replay: ExternalMarketReplay;
  playhead: number;
  playing: boolean;
  symbols: string[];
  busy: boolean;
  onChooseSymbol: (symbol: string) => void;
  onPlayhead: (value: number) => void;
  onPlaying: (value: boolean) => void;
}

function ExternalReplayConsole({
  replay,
  playhead,
  playing,
  symbols,
  busy,
  onChooseSymbol,
  onPlayhead,
  onPlaying
}: ExternalReplayConsoleProps) {
  const point = replay.points[playhead] ?? replay.points[replay.points.length - 1]!;
  const last = replay.points.length - 1;
  return (
    <section className="replay-console external-replay-console" aria-labelledby="external-playhead-title">
      <div className="replay-heading">
        <div>
          <p className="step-label">Sealed external replay</p>
          <h3 id="external-playhead-title">Rewind the accepted observations</h3>
        </div>
        <select
          aria-label="Replay ticker"
          value={replay.symbol}
          disabled={busy}
          onChange={(event) => void onChooseSymbol(event.target.value)}
        >
          {symbols.map((symbol) => <option key={symbol}>{symbol}</option>)}
        </select>
      </div>
      <div className="external-replay-price">
        <strong>{point.last_price === null ? "No trade yet" : money(point.last_price * 1_000_000)}</strong>
        <span>{formatUtcTime(point.event_time_utc)} provider time</span>
      </div>
      <input
        className="replay-slider"
        type="range"
        min={0}
        max={last}
        value={playhead}
        aria-label="External replay position"
        onChange={(event) => {
          onPlaying(false);
          onPlayhead(Number(event.target.value));
        }}
      />
      <div className="replay-controls">
        <button type="button" disabled={playhead === 0} onClick={() => { onPlaying(false); onPlayhead(0); }}>First</button>
        <button type="button" disabled={playhead === 0} onClick={() => { onPlaying(false); onPlayhead(Math.max(0, playhead - 1)); }}>Back</button>
        <button className="replay-play" type="button" onClick={() => onPlaying(!playing)}>{playing ? "Pause" : "Play"}</button>
        <button type="button" disabled={playhead === last} onClick={() => { onPlaying(false); onPlayhead(Math.min(last, playhead + 1)); }}>Next</button>
        <button type="button" disabled={playhead === last} onClick={() => { onPlaying(false); onPlayhead(last); }}>Latest</button>
      </div>
      <div className="replay-facts">
        <span><small>Position</small>{playhead + 1} of {replay.total_points}</span>
        <span><small>Bid</small>{point.bid_price === null ? "—" : money(point.bid_price * 1_000_000)}</span>
        <span><small>Ask</small>{point.ask_price === null ? "—" : money(point.ask_price * 1_000_000)}</span>
        <span><small>Storage</small>{replay.storage.compression}</span>
      </div>
      <p className="replay-storage-note">
        External provider observations, not canonical truth or a recommendation. Semantic market state remains deliberately unclassified.
      </p>
    </section>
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

function recorderLabel(recorder: MarketSessionRecorderHealth): string {
  const labels: Record<MarketSessionRecorderHealth["state"], string> = {
    "not-started": "Schedule is ready",
    disabled: "Automatic recording is paused",
    "closed-day": "The market is closed today",
    "waiting-for-open": "Waiting for the opening bell",
    "waiting-for-identity": "Waiting for identity evidence",
    starting: "Starting the session recorder",
    recording: "Recording this market session",
    "observer-in-use": "A manual observation is active",
    stopping: "Closing the session safely",
    sealing: "Sealing replay and audit evidence",
    "session-ended": "Today’s session has ended",
    "session-complete": "Today’s session is sealed",
    "calendar-coverage-required": "Calendar review is required",
    degraded: "Recorder needs review"
  };
  return labels[recorder.state];
}

function coordinatorLabel(coordinator: DailyIngestionCoordinatorHealth): string {
  if (!coordinator.enabled) return "Daily collection is paused";
  if (!coordinator.identity.ready) return "Identity must be ready before observation";
  if (coordinator.state === "materializing") return "Building the sealed data product";
  if (coordinator.state === "materialization-retry") return "Data product needs review";
  return "Ready for the next market session";
}

function coordinatorCopy(coordinator: DailyIngestionCoordinatorHealth): string {
  if (!coordinator.identity.ready) return coordinator.identity.reason;
  if (coordinator.session.materialization_state === "materialized") {
    return "The latest sealed session has been converted into separate, compressed feature and mature-label partitions.";
  }
  return "The service will record only after identity is committed, then seal and materialize the session automatically.";
}

function identityStepCopy(coordinator: DailyIngestionCoordinatorHealth): string {
  if (coordinator.identity.ready) {
    return `Fresh snapshot covers the watchlist · ${coordinator.identity.maximum_age_hours} hour maximum age`;
  }
  if (coordinator.identity.missing_symbols.length > 0) {
    return `Waiting for ${coordinator.identity.missing_symbols.join(", ")}`;
  }
  return coordinator.identity.reason;
}

function recorderStepCopy(recorder: MarketSessionRecorderHealth): string {
  if (recorder.state === "recording") return "Receipt-first observation is active";
  if (recorder.state === "session-complete") return "Replay and session audit are sealed";
  if (recorder.state === "waiting-for-identity") return "Blocked safely until identity is ready";
  if (recorder.next_window) return `Next: ${formatSessionTime(recorder.next_window.opens_at_utc)}`;
  return recorderLabel(recorder);
}

function materializationStepCopy(coordinator: DailyIngestionCoordinatorHealth): string {
  const state = coordinator.session.materialization_state;
  if (state === "materialized") {
    return `${coordinator.session.feature_rows.toLocaleString()} features · ${coordinator.session.matured_labels.toLocaleString()} mature labels`;
  }
  if (state === "awaiting-materialization") return "Sealed replay is queued";
  if (state === "retry-scheduled") return "A bounded retry is scheduled";
  if (state === "no-observations") return "The last session had no accepted observations";
  return "Waiting for the first sealed session";
}

function recorderCopy(recorder: MarketSessionRecorderHealth): string {
  if (!recorder.enabled) return "Resume it when you want core-session observations to start and stop automatically.";
  if (!recorder.credentials_configured) return "The schedule is active, but it will remain safely disconnected until Keychain credentials are available.";
  if (recorder.state === "recording") return "Provider frames are being receipted and UTC-partitioned now.";
  if (recorder.state === "session-complete") return "The replay and end-of-day audit are immutable and ready to inspect.";
  return "The service will connect at the reviewed open, stop at the reviewed close, then seal a compressed replay and audit summary.";
}

function formatSessionTime(value: string): string {
  return new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
    timeZoneName: "short"
  }).format(new Date(value));
}

function message(value: unknown): string {
  return value instanceof Error ? value.message : "The live market observer is unavailable.";
}
