import { useMemo, useState } from "react";
import { activateConfig, validateConfig } from "../api";
import type {
  ConfigKind,
  ConfigValidationResponse,
  DemoBundle,
  RuntimeConfigResponse
} from "../types";

interface SettingsPanelProps {
  config: RuntimeConfigResponse;
  mode: DemoBundle["mode"];
  onClose: () => void;
  onActivated: (config: RuntimeConfigResponse) => Promise<void>;
}

type SourcePreference = "filing" | "broadcast";

const CONFIG_PRESENTATION: Record<
  ConfigKind,
  { label: string; help: string }
> = {
  "fusion-policy": {
    label: "Source arbitration",
    help: "Controls which source is projected first for each field while preserving every claim."
  },
  runtime: {
    label: "Runtime capacity",
    help: "Controls bounded local worker capacity."
  },
  "state-machine": {
    label: "Evidence state rules",
    help: "Maps accepted observation types into ontology-constrained state atoms."
  },
  "market-states": {
    label: "Semantic market states",
    help: "Tunes rolling boundaries and the allowed state-transition graph."
  },
  "strategy-lab": {
    label: "Simulation strategies",
    help: "Tunes teaching algorithms used only inside the paper simulation lab."
  },
  "paper-simulation": {
    label: "Paper simulation limits",
    help: "Controls fictional cash, quantities, costs, and hard risk caps."
  },
  ingestion: {
    label: "Ingestion and storage",
    help: "Controls fictional connector cadence, batches, retention, and compression. A restart is required."
  }
};

export function SettingsPanel({
  config,
  mode,
  onClose,
  onActivated
}: SettingsPanelProps) {
  const currentPreference: SourcePreference = config.fusion_policy.text.includes(
    "field.issuer_status=BroadcastObservation>FilingObservation"
  )
    ? "broadcast"
    : "filing";
  const [sourcePreference, setSourcePreference] =
    useState<SourcePreference>(currentPreference);
  const [workers, setWorkers] = useState(config.max_workers);
  const advancedDocuments = config.documents.filter(
    (document) => document.kind !== "fusion-policy" && document.kind !== "runtime"
  );
  const initialAdvanced =
    advancedDocuments.find((document) => document.kind === "market-states") ??
    advancedDocuments[0];
  const [advancedKind, setAdvancedKind] = useState<ConfigKind>(
    initialAdvanced?.kind ?? "state-machine"
  );
  const [advancedText, setAdvancedText] = useState(
    initialAdvanced?.text ?? config.state_machine.text
  );
  const [review, setReview] = useState<ConfigValidationResponse[]>([]);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);

  const fusionText = useMemo(
    () =>
      config.fusion_policy.text.replace(
        /field\.issuer_status=.*/,
        sourcePreference === "filing"
          ? "field.issuer_status=FilingObservation>BroadcastObservation"
          : "field.issuer_status=BroadcastObservation>FilingObservation"
      ),
    [config.fusion_policy.text, sourcePreference]
  );
  const runtimeText = `runtime_version=1.0.0\nmax_workers=${workers}\n`;
  const changed =
    sourcePreference !== currentPreference || workers !== config.max_workers;
  const canEdit = config.editable;

  async function reviewFriendlyChanges() {
    setBusy(true);
    setMessage("");
    try {
      const checks = await Promise.all([
        validateConfig("fusion-policy", fusionText, mode),
        validateConfig("runtime", runtimeText, mode)
      ]);
      setReview(checks);
      setMessage(
        checks.every((item) => item.valid)
          ? "Ready. The current evidence will stay intact; only the runtime projection policy changes."
          : "One or more changes need attention."
      );
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "Validation failed.");
    } finally {
      setBusy(false);
    }
  }

  async function applyFriendlyChanges() {
    if (!review.every((item) => item.valid)) return;
    setBusy(true);
    try {
      let active = config;
      if (sourcePreference !== currentPreference) {
        active = await activateConfig(
          "fusion-policy",
          fusionText,
          active.fusion_policy.fingerprint,
          mode
        );
      }
      if (workers !== config.max_workers) {
        active = await activateConfig(
          "runtime",
          runtimeText,
          `runtime-workers:${active.max_workers}`,
          mode
        );
      }
      await onActivated(active);
      setMessage(
        active.scope === "browser-preview"
          ? "Updated in this browser preview. Reloading restores the committed configuration."
          : "The new configuration is active, durable, and attached to subsequent lineage."
      );
      setReview([]);
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "Activation failed.");
    } finally {
      setBusy(false);
    }
  }

  const advancedDocument = config.documents.find(
    (document) => document.kind === advancedKind
  );
  const advancedReview = review.find((item) => item.kind === advancedKind);

  function chooseAdvanced(kind: ConfigKind) {
    const document = config.documents.find((item) => item.kind === kind);
    setAdvancedKind(kind);
    setAdvancedText(document?.text ?? "");
    setReview([]);
    setMessage("");
  }

  async function validateAdvancedConfig() {
    setBusy(true);
    try {
      const result = await validateConfig(advancedKind, advancedText, mode);
      setReview([result]);
      setMessage(result.messages.join(" "));
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "Validation failed.");
    } finally {
      setBusy(false);
    }
  }

  async function activateAdvancedConfig() {
    if (!advancedReview?.valid || !advancedDocument) return;
    setBusy(true);
    try {
      const active = await activateConfig(
        advancedKind,
        advancedText,
        advancedDocument.fingerprint,
        mode
      );
      await onActivated(active);
      setMessage(
        advancedDocument.reload_class === "drain-restart"
          ? "Saved and audited. This change takes effect after a controlled restart."
          : "The validated configuration is active and its snapshot is now part of the lineage."
      );
      setReview([]);
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "Activation failed.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="dialog-backdrop" role="presentation">
      <section
        className="settings-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
      >
        <header className="settings-header">
          <div>
            <p className="eyebrow">Runtime settings</p>
            <h2 id="settings-title">Adjust the demo gently</h2>
            <p>
              Changes are checked first, explained second, and activated only
              after you approve them.
            </p>
          </div>
          <button className="icon-button" type="button" onClick={onClose}>
            <span aria-hidden="true">×</span>
            <span className="sr-only">Close settings</span>
          </button>
        </header>

        {!canEdit && (
          <div className="notice notice-neutral">
            This server is in read-only mode. Restart it with the reviewed local
            configuration-edit flag to activate changes.
          </div>
        )}

        {config.pending_restart && (
          <div className="notice notice-neutral">
            A reviewed ingestion or storage change is saved and will take effect at
            the next controlled restart.
          </div>
        )}

        <fieldset className="setting-group" disabled={!canEdit || busy}>
          <legend>When sources disagree, which should be considered first?</legend>
          <p className="setting-help">
            Both observations remain visible. This only changes the projected
            best-available value.
          </p>
          <label className="choice-card">
            <input
              type="radio"
              name="source-preference"
              value="filing"
              checked={sourcePreference === "filing"}
              onChange={() => setSourcePreference("filing")}
            />
            <span>
              <strong>Company filing first</strong>
              <small>A filed record wins over an unverified radio mention.</small>
            </span>
          </label>
          <label className="choice-card">
            <input
              type="radio"
              name="source-preference"
              value="broadcast"
              checked={sourcePreference === "broadcast"}
              onChange={() => setSourcePreference("broadcast")}
            />
            <span>
              <strong>Radio mention first</strong>
              <small>Useful for previewing policy impact; it does not make the claim true.</small>
            </span>
          </label>
        </fieldset>

        <div className="setting-group">
          <label htmlFor="worker-level">
            <strong>Background work level</strong>
          </label>
          <p className="setting-help">
            Work stays bounded. Events for the same entity remain in causal order.
          </p>
          <select
            id="worker-level"
            value={workers}
            disabled={!canEdit || busy}
            onChange={(event) => setWorkers(Number(event.target.value))}
          >
            <option value={2}>Gentle · 2 workers</option>
            <option value={4}>Balanced · 4 workers</option>
            <option value={8}>Fast · 8 workers</option>
          </select>
        </div>

        {review.length > 0 && (
          <div className="review-card" aria-live="polite">
            <strong>Review result</strong>
            {review.map((item) => (
              <p key={item.kind}>
                <span className={item.valid ? "check-pass" : "check-fail"}>
                  {item.valid ? "Passed" : "Needs attention"}
                </span>{" "}
                {item.messages.join(" ")}
              </p>
            ))}
          </div>
        )}

        {message && <p className="settings-message" aria-live="polite">{message}</p>}

        <div className="settings-actions">
          <button className="button button-secondary" type="button" onClick={onClose}>
            Done
          </button>
          <button
            className="button button-secondary"
            type="button"
            disabled={!canEdit || !changed || busy}
            onClick={reviewFriendlyChanges}
          >
            Review changes
          </button>
          <button
            className="button button-primary"
            type="button"
            disabled={!canEdit || !review.every((item) => item.valid) || review.length < 2 || busy}
            onClick={applyFriendlyChanges}
          >
            Activate for this session
          </button>
        </div>

        <details className="advanced-settings">
          <summary>Advanced: configuration library</summary>
          <p>
            Open one configuration at a time. Every candidate is checked before it
            can become an immutable, versioned snapshot.
          </p>
          <label htmlFor="advanced-config-kind">Configuration</label>
          <select
            id="advanced-config-kind"
            value={advancedKind}
            disabled={!canEdit || busy}
            onChange={(event) => chooseAdvanced(event.target.value as ConfigKind)}
          >
            {advancedDocuments.map((document) => (
              <option key={document.kind} value={document.kind}>
                {CONFIG_PRESENTATION[document.kind].label}
              </option>
            ))}
          </select>
          <p className="setting-help">{CONFIG_PRESENTATION[advancedKind].help}</p>
          {advancedDocument && (
            <p className="setting-help">
              Revision {advancedDocument.revision} · {advancedDocument.reload_class === "hot" ? "updates at runtime" : "controlled restart required"}
            </p>
          )}
          <label htmlFor="advanced-config-text">
            {CONFIG_PRESENTATION[advancedKind].label} configuration
          </label>
          <textarea
            id="advanced-config-text"
            rows={10}
            value={advancedText}
            disabled={!canEdit || busy}
            onChange={(event) => setAdvancedText(event.target.value)}
          />
          <div className="inline-actions">
            <button
              className="button button-secondary"
              type="button"
              disabled={!canEdit || busy}
              onClick={validateAdvancedConfig}
            >
              Review configuration
            </button>
            <button
              className="button button-primary"
              type="button"
              disabled={
                !canEdit || busy || !advancedReview?.valid || !advancedDocument
              }
              onClick={activateAdvancedConfig}
            >
              Activate validated configuration
            </button>
          </div>
        </details>
      </section>
    </div>
  );
}
