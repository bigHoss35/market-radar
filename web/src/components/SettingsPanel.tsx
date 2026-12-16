import { useMemo, useState } from "react";
import { activateConfig, validateConfig } from "../api";
import type {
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
  const [stateMachineText, setStateMachineText] = useState(
    config.state_machine.text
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
          : "The new configuration is active for this server session."
      );
      setReview([]);
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "Activation failed.");
    } finally {
      setBusy(false);
    }
  }

  async function validateAdvancedState() {
    setBusy(true);
    try {
      const result = await validateConfig("state-machine", stateMachineText, mode);
      setReview([result]);
      setMessage(result.messages.join(" "));
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "Validation failed.");
    } finally {
      setBusy(false);
    }
  }

  async function activateAdvancedState() {
    if (!review[0]?.valid || review[0].kind !== "state-machine") return;
    setBusy(true);
    try {
      const active = await activateConfig(
        "state-machine",
        stateMachineText,
        config.state_machine.fingerprint,
        mode
      );
      await onActivated(active);
      setMessage("The validated state rules are active for this runtime session.");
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
          <summary>Advanced: inspect state rules</summary>
          <p>
            These rules are still constrained by the ontology. An invalid state
            transition cannot be activated.
          </p>
          <label htmlFor="state-machine-text">State-machine configuration</label>
          <textarea
            id="state-machine-text"
            rows={7}
            value={stateMachineText}
            disabled={!canEdit || busy}
            onChange={(event) => setStateMachineText(event.target.value)}
          />
          <div className="inline-actions">
            <button
              className="button button-secondary"
              type="button"
              disabled={!canEdit || busy}
              onClick={validateAdvancedState}
            >
              Validate state rules
            </button>
            <button
              className="button button-primary"
              type="button"
              disabled={
                !canEdit || busy || !review[0]?.valid || review[0].kind !== "state-machine"
              }
              onClick={activateAdvancedState}
            >
              Activate validated rules
            </button>
          </div>
        </details>
      </section>
    </div>
  );
}
