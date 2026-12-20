import { useEffect, useState } from "react";
import {
  loadLiveMarket,
  loadSessionOperations,
  runSessionPreflight,
  startLiveMarket,
  stopLiveMarket
} from "../api";
import { compactFingerprint, formatUtcTime } from "../format";
import type { DemoBundle, SessionOperationsStatus } from "../types";

export function SessionOperationsPanel({
  mode,
  onOpenConnection,
  onClose
}: {
  mode: DemoBundle["mode"];
  onOpenConnection: () => void;
  onClose: () => void;
}) {
  const [status, setStatus] = useState<SessionOperationsStatus | null>(null);
  const [busy, setBusy] = useState<"preflight" | "rehearsal" | "">("");
  const [error, setError] = useState("");

  async function refresh(signal?: AbortSignal) {
    const next = await loadSessionOperations(mode, signal);
    setStatus(next);
    setError("");
  }

  useEffect(() => {
    let active = true;
    let controller = new AbortController();
    const poll = async () => {
      try {
        const next = await loadSessionOperations(mode, controller.signal);
        if (active) {
          setStatus(next);
          setError("");
        }
      } catch (caught) {
        if (active && !(caught instanceof DOMException && caught.name === "AbortError")) {
          setError(message(caught));
        }
      }
    };
    void poll();
    const timer = window.setInterval(() => {
      controller.abort();
      controller = new AbortController();
      void poll();
    }, 5_000);
    return () => {
      active = false;
      controller.abort();
      window.clearInterval(timer);
    };
  }, [mode]);

  async function savePreflight() {
    setBusy("preflight");
    setError("");
    try {
      setStatus(await runSessionPreflight(mode));
    } catch (caught) {
      setError(message(caught));
    } finally {
      setBusy("");
    }
  }

  async function runRehearsal() {
    if (!status) return;
    setBusy("rehearsal");
    setError("");
    let started = false;
    try {
      await startLiveMarket(mode, "test", ["FAKEPACA"]);
      started = true;
      const deadline = Date.now() + status.rehearsal.timeout_seconds * 1_000;
      while (Date.now() < deadline) {
        await wait(status.rehearsal.poll_milliseconds);
        const health = await loadLiveMarket(mode);
        if (health.frames_received > 0 || health.last_error) break;
      }
    } catch (caught) {
      setError(message(caught));
    } finally {
      if (started) {
        try {
          await stopLiveMarket(mode);
        } catch (caught) {
          setError((current) => current || message(caught));
        }
      }
      try {
        setStatus(await runSessionPreflight(mode));
      } catch (caught) {
        setError((current) => current || message(caught));
      }
      setBusy("");
    }
  }

  const rehearsalBlocked =
    !status ||
    mode !== "live" ||
    status.live_market.running ||
    status.recorder.owned_session_date !== null ||
    busy !== "";

  return (
    <div className="dialog-backdrop" role="presentation">
      <section
        className="flow-dialog operations-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="operations-title"
      >
        <header className="settings-header">
          <div>
            <p className="eyebrow">Session operations</p>
            <h2 id="operations-title">Know what is ready. See what is still unproven.</h2>
            <p>One calm preflight for observation, recovery, storage, sealing, and training-data handoff.</p>
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close session operations">×</button>
        </header>

        {!status && !error && <p className="flow-loading">Reading private operational evidence…</p>}
        {error && <p className="notice notice-error" role="alert">{error}</p>}

        {status && (
          <div className="operations-content">
            <section className={`operations-hero operations-${status.state}`}>
              <div>
                <p className="eyebrow">Current answer</p>
                <h3>{stateTitle(status.state)}</h3>
                <p>{stateCopy(status.state)}</p>
              </div>
              <span className="model-safety-pill">Observation only · no orders</span>
            </section>

            <div className="operations-actions">
              <button className="button button-primary" type="button" disabled={busy !== ""} onClick={() => void savePreflight()}>
                {busy === "preflight" ? "Saving preflight…" : "Run and save preflight"}
              </button>
              <button className="button button-quiet" type="button" disabled={rehearsalBlocked} onClick={() => void runRehearsal()}>
                {busy === "rehearsal" ? "Testing safe stream…" : "Test credential + stream path"}
              </button>
              <button className="button button-secondary" type="button" onClick={onOpenConnection}>
                Market data connection
              </button>
            </div>
            <p className="operations-rehearsal-note">
              The rehearsal uses Alpaca’s fictional <strong>FAKEPACA</strong> test stream. It proves only the credential and transport path; it does not prove IEX entitlement, live-market coverage, or data quality.
            </p>

            <ul className="operations-checks" aria-label="Session preflight checks">
              {status.checks.map((check) => (
                <li key={check.control_id}>
                  <span className={`operation-check operation-check-${check.status}`} aria-hidden="true">
                    {check.status === "pass" ? "✓" : check.status === "fail" ? "!" : "·"}
                  </span>
                  <div>
                    <strong>{check.label}</strong>
                    <p>{check.observation}</p>
                  </div>
                  <small>{check.status === "pass" ? "Ready" : check.status === "fail" ? "Needs attention" : "Not proven yet"}</small>
                </li>
              ))}
            </ul>

            <div className="operations-disclosures">
              <details>
                <summary><strong>Heartbeat and recovery</strong><span>{status.live_market.frames_received.toLocaleString()} frames observed</span></summary>
                <div>
                  <p>Observer: <strong>{status.live_market.state}</strong> · feed: <strong>{status.live_market.feed ?? "not started"}</strong></p>
                  <p>Gaps: {status.live_market.gap_markers} · failed recoveries: {status.live_market.gap_backfill_failed} · quarantined frames: {status.live_market.quarantined_frames}</p>
                  <p>Last receipt: {status.live_market.last_received_at_utc ? formatUtcTime(status.live_market.last_received_at_utc) : "No observation receipt yet"}</p>
                </div>
              </details>
              <details>
                <summary><strong>Storage</strong><span>{status.storage.replay_packs} replay packs</span></summary>
                <div className="operations-metrics">
                  <span><small>Hot</small><strong>{status.storage.hot_objects}</strong></span>
                  <span><small>Warm</small><strong>{status.storage.warm_objects}</strong></span>
                  <span><small>Cold</small><strong>{status.storage.cold_objects}</strong></span>
                  <span><small>Checkpoints</small><strong>{status.storage.checkpoint_history}</strong></span>
                </div>
              </details>
              <details>
                <summary><strong>Session close and ML handoff</strong><span>{friendlyMaterialization(status.daily_ingestion.session.materialization_state)}</span></summary>
                <div>
                  <p>Last sealed session: <strong>{status.daily_ingestion.session.last_session_date ?? "None yet"}</strong></p>
                  <p>Feature rows: {status.daily_ingestion.session.feature_rows.toLocaleString()} · matured labels: {status.daily_ingestion.session.matured_labels.toLocaleString()}</p>
                  <p>Training can be prepared automatically after sealing; model training, promotion, prediction-to-action, broker routing, and orders all remain disabled.</p>
                </div>
              </details>
              <details>
                <summary><strong>Last immutable preflight</strong><span>{status.last_preflight ? formatUtcTime(status.last_preflight.evaluated_at_utc) : "Not run yet"}</span></summary>
                <div>
                  {status.last_preflight ? (
                    <>
                      <p>Result: <strong>{stateTitle(status.last_preflight.state)}</strong></p>
                      <p>Identity snapshot: {status.last_preflight.identity_snapshot_id ? compactFingerprint(status.last_preflight.identity_snapshot_id) : "None"}</p>
                      <p>Policy: {compactFingerprint(status.last_preflight.configuration_fingerprints.session_operations)}</p>
                    </>
                  ) : <p>Run preflight to create a content-addressed, immutable audit record.</p>}
                </div>
              </details>
            </div>
          </div>
        )}

        <div className="settings-actions">
          <button className="button button-primary" type="button" onClick={onClose}>Done</button>
        </div>
      </section>
    </div>
  );
}

function wait(milliseconds: number) {
  return new Promise<void>((resolve) => window.setTimeout(resolve, milliseconds));
}

function message(caught: unknown) {
  return caught instanceof Error ? caught.message : "Session operations are unavailable.";
}

function stateTitle(state: SessionOperationsStatus["state"]) {
  if (state === "ready") return "Operational evidence is ready";
  if (state === "ready-with-pending-stream-proof") return "Ready except for observed stream proof";
  return "A few things need attention";
}

function stateCopy(state: SessionOperationsStatus["state"]) {
  if (state === "ready") return "Every reviewed preflight boundary has current supporting evidence.";
  if (state === "ready-with-pending-stream-proof") return "Configuration is ready; a real session still has to prove the data path.";
  return "Open only the failed checks below. Nothing here can place an order.";
}

function friendlyMaterialization(state: string) {
  return state.replaceAll("-", " ");
}
