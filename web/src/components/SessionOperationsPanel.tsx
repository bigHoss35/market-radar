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
  const [reviewOpen, setReviewOpen] = useState(false);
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

  const nextAction = status ? sessionPreparationAction(status, mode) : null;

  function performNextAction() {
    if (!nextAction) return;
    if (nextAction.kind === "setup" || nextAction.kind === "active-session") {
      onOpenConnection();
      return;
    }
    if (nextAction.kind === "review") {
      setReviewOpen(true);
      return;
    }
    if (nextAction.kind === "rehearsal") {
      void runRehearsal();
      return;
    }
    void savePreflight();
  }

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
            <p className="eyebrow">Operations</p>
            <h2 id="operations-title">Prepare next session</h2>
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close session operations">×</button>
        </header>

        {!status && !error && <p className="flow-loading">Reading private operational evidence…</p>}
        {error && <p className="notice notice-error" role="alert">{error}</p>}

        {status && (
          <div className="operations-content">
            <section className={`operations-hero operations-${status.state}`}>
              <div>
                <h3>{stateTitle(status.state)}</h3>
                <p>{stateCopy(status.state)}</p>
              </div>
              <span className="operations-boundary">Observation only · no orders</span>
            </section>

            {nextAction && (
              <section className="operations-next" aria-labelledby="operations-next-title">
                <p className="eyebrow">Next</p>
                <h3 id="operations-next-title">{nextAction.title}</h3>
                <button
                  className="button button-primary operations-primary-action"
                  type="button"
                  disabled={busy !== "" || (nextAction.kind === "rehearsal" && rehearsalBlocked)}
                  onClick={performNextAction}
                >
                  {busy === "preflight"
                    ? "Saving readiness…"
                    : busy === "rehearsal"
                      ? "Testing connection…"
                      : nextAction.label}
                </button>
                <p>{nextAction.note}</p>
              </section>
            )}

            {nextAction?.kind !== "review" && (
              <button
                className="operations-review-toggle"
                type="button"
                aria-expanded={reviewOpen}
                onClick={() => setReviewOpen((current) => !current)}
              >
                {reviewOpen ? "Hide checks" : "Review checks"}
              </button>
            )}

            {reviewOpen && (
              <section className="operations-review" aria-labelledby="operations-review-title">
                <header>
                  <div>
                    <p className="eyebrow">Evidence</p>
                    <h3 id="operations-review-title">Session checks</h3>
                  </div>
                  <button className="button button-quiet" type="button" onClick={onOpenConnection}>
                    Market data setup
                  </button>
                </header>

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
                      ) : <p>Save readiness to create a content-addressed, immutable audit record.</p>}
                    </div>
                  </details>
                </div>
              </section>
            )}
          </div>
        )}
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
  if (state === "ready") return "Ready for observation";
  if (state === "ready-with-pending-stream-proof") return "Connection proof needed";
  return "Setup needs attention";
}

function stateCopy(state: SessionOperationsStatus["state"]) {
  if (state === "ready") return "The reviewed boundaries have current evidence.";
  if (state === "ready-with-pending-stream-proof") return "Configuration is ready. The data path still needs evidence.";
  return "Resolve the next blocking check before observation begins.";
}

type SessionPreparationAction = {
  kind: "setup" | "review" | "rehearsal" | "save" | "active-session";
  title: string;
  label: string;
  note: string;
};

export function sessionPreparationAction(
  status: SessionOperationsStatus,
  mode: DemoBundle["mode"]
): SessionPreparationAction {
  if (status.live_market.running || status.recorder.owned_session_date !== null) {
    return {
      kind: "active-session",
      title: "An observation session is active",
      label: "View current session",
      note: "Open the observer without changing its state."
    };
  }

  const credentials = status.checks.find((check) => check.control_id === "MR-OPS-KEYCHAIN-001");
  if (mode !== "live" || credentials?.status === "fail") {
    return {
      kind: "setup",
      title: "Connect paper market data",
      label: "Open market data setup",
      note: "Keys stay in macOS Keychain. No broker or order path exists."
    };
  }

  const blockingCheck = status.checks.find((check) => check.critical && check.status === "fail");
  if (blockingCheck) {
    return {
      kind: "review",
      title: `${blockingCheck.label} needs attention`,
      label: "Review what needs attention",
      note: "Only the blocking evidence will prevent observation."
    };
  }

  if (status.state === "ready-with-pending-stream-proof") {
    return {
      kind: "rehearsal",
      title: "Prove the connection path",
      label: "Test connection safely",
      note: "FAKEPACA checks credentials and transport only. It does not prove IEX entitlement or live data quality."
    };
  }

  return {
    kind: "save",
    title: status.last_preflight ? "Refresh the readiness record" : "Record current readiness",
    label: status.last_preflight ? "Refresh readiness" : "Save readiness",
    note: "Stores a content-addressed, microsecond-timestamped audit record."
  };
}

function friendlyMaterialization(state: string) {
  return state.replaceAll("-", " ");
}
