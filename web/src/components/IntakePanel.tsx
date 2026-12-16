import { FormEvent, useEffect, useState } from "react";
import { loadIntakeSummary, storeFictionalObservation } from "../api";
import { compactFingerprint, formatUtcTime } from "../format";
import type {
  DemoBundle,
  IntakeDraft,
  IntakeResult,
  IntakeSummary
} from "../types";

type Step = "choose" | "describe" | "review" | "complete";

const presets: Array<{
  id: string;
  title: string;
  description: string;
  icon: string;
  draft: IntakeDraft;
}> = [
  {
    id: "market",
    title: "Market change",
    description: "A trade or quote-like observation from a streaming market source.",
    icon: "↗",
    draft: {
      connector_id: "guided-ui",
      source_id: "fictional-market",
      source_url: "https://market.example.invalid/intake/guided",
      observation_kind: "TradeObservation",
      subject_id: "issuer:ASTER",
      measure: "last_price_usd",
      value: "10.05"
    }
  },
  {
    id: "filing",
    title: "Company filing",
    description: "A field observed in a company filing with its source retained.",
    icon: "▤",
    draft: {
      connector_id: "guided-ui",
      source_id: "fictional-filing",
      source_url: "https://filings.example.invalid/intake/guided",
      observation_kind: "FilingObservation",
      subject_id: "issuer:ASTER",
      measure: "issuer_status",
      value: "operating"
    }
  },
  {
    id: "broadcast",
    title: "Radio or transcript",
    description: "An unverified mention captured as an observation—not a fact.",
    icon: "◉",
    draft: {
      connector_id: "guided-ui",
      source_id: "fictional-broadcast",
      source_url: "https://radio.example.invalid/intake/guided",
      observation_kind: "BroadcastObservation",
      subject_id: "issuer:ASTER",
      measure: "issuer_status",
      value: "rumored-pause"
    }
  }
];

export function IntakePanel({
  mode,
  onClose
}: {
  mode: DemoBundle["mode"];
  onClose: () => void;
}) {
  const [step, setStep] = useState<Step>("choose");
  const [draft, setDraft] = useState<IntakeDraft | null>(null);
  const [summary, setSummary] = useState<IntakeSummary | null>(null);
  const [result, setResult] = useState<IntakeResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    void loadIntakeSummary(mode)
      .then((value) => {
        if (active) setSummary(value);
      })
      .catch((caught: unknown) => {
        if (active) setError(errorMessage(caught));
      });
    return () => {
      active = false;
    };
  }, [mode]);

  function choose(next: IntakeDraft) {
    setDraft(structuredClone(next));
    setError("");
    setStep("describe");
  }

  function review(event: FormEvent) {
    event.preventDefault();
    if (!draft) return;
    if ([draft.subject_id, draft.measure, draft.value].some((value) => !value.trim())) {
      setError("Please complete the subject, observed field, and observed value.");
      return;
    }
    if ([draft.subject_id, draft.measure, draft.value].some((value) => /[|\r\n\0]/.test(value))) {
      setError("For this first intake format, values cannot contain a pipe or line break.");
      return;
    }
    setError("");
    setStep("review");
  }

  async function store() {
    if (!draft) return;
    setBusy(true);
    setError("");
    try {
      const stored = await storeFictionalObservation(draft, mode);
      setResult(stored);
      setSummary(await loadIntakeSummary(mode));
      setStep("complete");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  function startAnother() {
    setDraft(null);
    setResult(null);
    setError("");
    setStep("choose");
  }

  return (
    <div className="dialog-backdrop" role="presentation">
      <section
        className="intake-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="intake-title"
      >
        <header className="settings-header">
          <div>
            <p className="eyebrow">Receipt-first intake</p>
            <h2 id="intake-title">Bring data in safely</h2>
            <p>One fictional observation at a time. Every attempt gets an audit trail.</p>
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close intake">
            ×
          </button>
        </header>

        {summary && (
          <div className="intake-status" aria-label="Intake storage status">
            <span><strong>{summary.stored_receipts}</strong> receipts stored</span>
            <span><strong>{summary.inbox_event_records}</strong> inbox records</span>
            <span><strong>{summary.quarantined_receipts}</strong> quarantined</span>
          </div>
        )}

        {step === "choose" && (
          <div>
            <div className="intake-step-heading">
              <span>1 of 3</span>
              <h3>What kind of observation is this?</h3>
            </div>
            <div className="intake-source-grid">
              {presets.map((preset) => (
                <button
                  key={preset.id}
                  type="button"
                  className="intake-source-card"
                  onClick={() => choose(preset.draft)}
                >
                  <span className="intake-source-icon" aria-hidden="true">{preset.icon}</span>
                  <strong>{preset.title}</strong>
                  <small>{preset.description}</small>
                </button>
              ))}
            </div>
            <p className="plain-note">
              This first slice stores fictional, non-resolving sources only. The same
              receipt and validation path will sit behind always-on API and SIP connectors.
            </p>
          </div>
        )}

        {step === "describe" && draft && (
          <form onSubmit={review}>
            <div className="intake-step-heading">
              <span>2 of 3</span>
              <h3>Describe what the source observed</h3>
              <p>We preserve this as a source observation. We do not call it true.</p>
            </div>
            <div className="intake-form-grid">
              <label>
                Entity
                <input
                  value={draft.subject_id}
                  onChange={(event) => setDraft({ ...draft, subject_id: event.target.value })}
                />
                <small>A stable ontology identifier, such as issuer:ASTER.</small>
              </label>
              <label>
                Observed field
                <input
                  value={draft.measure}
                  onChange={(event) => setDraft({ ...draft, measure: event.target.value })}
                />
              </label>
              <label>
                Observed value
                <input
                  value={draft.value}
                  onChange={(event) => setDraft({ ...draft, value: event.target.value })}
                />
              </label>
            </div>
            <details className="advanced-settings">
              <summary>Source details</summary>
              <dl className="detail-list">
                <div><dt>Connector</dt><dd>{draft.connector_id}</dd></div>
                <div><dt>Source</dt><dd>{draft.source_id}</dd></div>
                <div><dt>Address</dt><dd>{draft.source_url}</dd></div>
              </dl>
            </details>
            {error && <p className="notice notice-error" role="alert">{error}</p>}
            <div className="settings-actions">
              <button className="button button-secondary" type="button" onClick={startAnother}>
                Back
              </button>
              <button className="button button-primary" type="submit">Review intake</button>
            </div>
          </form>
        )}

        {step === "review" && draft && (
          <div>
            <div className="intake-step-heading">
              <span>3 of 3</span>
              <h3>Review before storing</h3>
            </div>
            <div className="review-card intake-review">
              <dl className="detail-list">
                <div><dt>Observation</dt><dd>{friendlyKind(draft.observation_kind)}</dd></div>
                <div><dt>Entity</dt><dd>{draft.subject_id}</dd></div>
                <div><dt>Value</dt><dd>{draft.measure} = {draft.value}</dd></div>
                <div><dt>Truth status</dt><dd>Source observation only</dd></div>
              </dl>
            </div>
            <ul className="intake-promises">
              <li>Raw bytes and a server-timestamped receipt are stored before parsing.</li>
              <li>Quality and OWL/SHACL-aligned semantic checks run before acceptance.</li>
              <li>Failures are preserved in quarantine; nothing silently disappears.</li>
              <li>The sealed replay stays unchanged until a separate review and publish step.</li>
            </ul>
            {error && <p className="notice notice-error" role="alert">{error}</p>}
            <div className="settings-actions">
              <button className="button button-secondary" type="button" onClick={() => setStep("describe")}>
                Back
              </button>
              <button className="button button-primary" type="button" disabled={busy || summary?.enabled === false} onClick={store}>
                {busy ? "Storing…" : "Store observation"}
              </button>
            </div>
          </div>
        )}

        {step === "complete" && result && (
          <div aria-live="polite">
            <div className={`intake-result ${result.status === "accepted" ? "is-accepted" : "is-quarantined"}`}>
              <span className="audit-seal" aria-hidden="true">{result.status === "accepted" ? "✓" : "!"}</span>
              <div>
                <p className="eyebrow">{result.status === "accepted" ? "Stored safely" : "Stored in quarantine"}</p>
                <h3>{result.status === "accepted" ? "The observation is in the intake inbox" : "The observation needs attention"}</h3>
                <p>{result.message}</p>
              </div>
            </div>
            <div className="intake-checks">
              <span><strong>{result.quality.checks.length}</strong> quality checks</span>
              <span><strong>{result.semantics.report_count}</strong> semantic report</span>
              <span><strong>{result.deduplication.semantic_duplicate_count}</strong> semantic duplicates</span>
            </div>
            <details>
              <summary>Receipt and storage proof</summary>
              <dl className="detail-list">
                <div><dt>Received</dt><dd>{formatUtcTime(result.receipt.received_at_utc)}</dd></div>
                <div><dt>UTC partition</dt><dd>{result.storage.knowledge_partition}</dd></div>
                <div><dt>Receipt</dt><dd><code>{compactFingerprint(result.receipt.receipt_id)}</code></dd></div>
                <div><dt>Raw fingerprint</dt><dd><code>{compactFingerprint(`sha256:${result.storage.raw_sha256}`)}</code></dd></div>
              </dl>
            </details>
            <div className="settings-actions">
              <button className="button button-secondary" type="button" onClick={startAnother}>Add another</button>
              <button className="button button-primary" type="button" onClick={onClose}>Done</button>
            </div>
          </div>
        )}

        {step === "choose" && error && <p className="notice notice-error" role="alert">{error}</p>}
      </section>
    </div>
  );
}

function friendlyKind(kind: IntakeDraft["observation_kind"]): string {
  if (kind === "TradeObservation") return "Market change";
  if (kind === "FilingObservation") return "Company filing";
  return "Radio or transcript mention";
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "The intake could not be completed.";
}
