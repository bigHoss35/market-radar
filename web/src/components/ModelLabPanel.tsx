import { useEffect, useState } from "react";
import { loadMlLab } from "../api";
import { compactFingerprint, formatUtcTime } from "../format";
import type { DemoBundle, MlLabReport } from "../types";

export function ModelLabPanel({
  mode,
  onClose
}: {
  mode: DemoBundle["mode"];
  onClose: () => void;
}) {
  const [report, setReport] = useState<MlLabReport | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    const controller = new AbortController();
    void loadMlLab(mode, controller.signal)
      .then(setReport)
      .catch((caught: unknown) => {
        if (!controller.signal.aborted) {
          setError(caught instanceof Error ? caught.message : "The prediction lab is unavailable.");
        }
      });
    return () => controller.abort();
  }, [mode]);

  return (
    <div className="dialog-backdrop" role="presentation">
      <section
        className="flow-dialog model-lab-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="model-lab-title"
      >
        <header className="settings-header">
          <div>
            <p className="eyebrow">Prediction lab</p>
            <h2 id="model-lab-title">See how the first model learns</h2>
            <p>A small, traceable baseline before any complex model earns consideration.</p>
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close prediction lab">
            ×
          </button>
        </header>

        {!report && !error && <p className="flow-loading">Opening the fingerprinted model report…</p>}
        {error && <p className="notice notice-error" role="alert">{error}</p>}
        {report && <ModelLabContent report={report} />}

        <div className="settings-actions">
          <button className="button button-primary" type="button" onClick={onClose}>Done</button>
        </div>
      </section>
    </div>
  );
}

function ModelLabContent({ report }: { report: MlLabReport }) {
  const holdout = report.model_card.evaluation.holdout;
  const baseline = report.model_card.evaluation.zero_change_holdout_baseline;
  const sample = report.sample_predictions[0];
  const improvement = baseline.mean_absolute_error_basis_points - holdout.mean_absolute_error_basis_points;

  return (
    <div className="model-lab-content">
      <section className="model-lab-status">
        <span aria-hidden="true">○</span>
        <div>
          <strong>Experimental fictional challenger</strong>
          <p>One pooled model learns across {report.summary.security_count} fictional securities. It produces research claims only.</p>
        </div>
        <span className="model-safety-pill">No orders</span>
      </section>

      <div className="model-lab-summary" aria-label="Prediction model summary">
        <div><span>Feature rows</span><strong>{report.summary.feature_row_count}</strong></div>
        <div><span>Future horizon</span><strong>{report.summary.horizon_steps} steps</strong></div>
        <div><span>Sealed holdout</span><strong>{report.summary.holdout_row_count} rows</strong></div>
        <div><span>Tuning trials</span><strong>{report.model_card.autotune.candidates.length}</strong></div>
      </div>

      <section className="model-simple-answer" aria-labelledby="pooled-model-title">
        <p className="eyebrow">Why one shared model first?</p>
        <h3 id="pooled-model-title">It can learn common behavior without pretending each stock has enough history.</h3>
        <p>
          Security identity and semantic state stay in the feature rows. A dedicated model for one security remains disabled until it has at least {report.model_card.security_specific_model_gate.minimum_mature_rows.toLocaleString()} mature examples and proves a walk-forward improvement.
        </p>
      </section>

      <div className="model-disclosures">
        <details>
          <summary><span>01</span><div><strong>What the model sees</strong><small>Seven point-in-time features, with future labels kept separate.</small></div><b aria-hidden="true">+</b></summary>
          <div className="model-detail-body">
            <ul className="feature-chip-list">
              {report.dataset_manifest.feature_names.map((feature) => (
                <li key={feature}>{friendlyFeature(feature)}</li>
              ))}
            </ul>
            <p>Each row is built only from information available at its knowledge timestamp. Labels mature later and cannot leak backward.</p>
          </div>
        </details>

        <details>
          <summary><span>02</span><div><strong>How autotuning stays honest</strong><small>Bounded candidates, walk-forward folds, and no automatic promotion.</small></div><b aria-hidden="true">+</b></summary>
          <div className="model-detail-body">
            <div className="model-split-route" aria-label="Chronological model evaluation flow">
              <span>Train<br /><strong>{report.dataset_manifest.split.train_rows}</strong></span>
              <i aria-hidden="true">→</i>
              <span>Validate<br /><strong>{report.dataset_manifest.split.validation_rows}</strong></span>
              <i aria-hidden="true">→</i>
              <span>Holdout<br /><strong>{report.dataset_manifest.split.holdout_rows}</strong></span>
            </div>
            <p>
              {report.model_card.autotune.candidates.length} allowed settings were compared across {report.model_card.autotune.walk_forward_folds} expanding time folds. The final holdout stayed sealed until the setting was chosen. Promotion is still a human decision.
            </p>
            <ul className="model-check-list">
              {report.dataset_manifest.leakage_checks.map((check) => (
                <li key={check.control}><span aria-hidden="true">✓</span>{friendlyControl(check.control)}</li>
              ))}
            </ul>
          </div>
        </details>

        <details>
          <summary><span>03</span><div><strong>How it compares with doing nothing</strong><small>Error diagnostics on fictional holdout data—not expected profit.</small></div><b aria-hidden="true">+</b></summary>
          <div className="model-detail-body">
            <div className="model-comparison">
              <div><span>Pooled baseline error</span><strong>{holdout.mean_absolute_error_basis_points.toFixed(2)} bp</strong></div>
              <div><span>Zero-change error</span><strong>{baseline.mean_absolute_error_basis_points.toFixed(2)} bp</strong></div>
              <div><span>Difference</span><strong>{improvement.toFixed(2)} bp lower</strong></div>
            </div>
            <p>
              Lower mean absolute error is useful for testing the pipeline. The fictional result does not estimate profit, costs, fill quality, or real-market performance.
            </p>
          </div>
        </details>

        <details>
          <summary><span>04</span><div><strong>Trace one prediction</strong><small>Follow its time boundary and fingerprints.</small></div><b aria-hidden="true">+</b></summary>
          <div className="model-detail-body">
            {sample ? (
              <>
                <p>
                  At {formatUtcTime(sample.as_of_knowledge_time_utc)}, the model made an unverified derived claim for {sample.listing_id.replace("listing:FICTIONAL-", "")}. The answer became measurable at {formatUtcTime(sample.label_matured_at_utc)}.
                </p>
                <dl className="detail-list">
                  <div>
                    <dt>Knowledge time</dt>
                    <dd><time dateTime={sample.as_of_knowledge_time_utc}>{sample.as_of_knowledge_time_utc}</time></dd>
                  </div>
                  <div>
                    <dt>Label maturity</dt>
                    <dd><time dateTime={sample.label_matured_at_utc}>{sample.label_matured_at_utc}</time></dd>
                  </div>
                  <div><dt>Predicted move</dt><dd>{sample.predicted_return_basis_points.toFixed(2)} basis points</dd></div>
                  <div><dt>Later observed</dt><dd>{sample.observed_future_return_basis_points.toFixed(2)} basis points</dd></div>
                  <div><dt>Feature row</dt><dd><code>{compactFingerprint(sample.feature_row_id)}</code></dd></div>
                  <div><dt>Model</dt><dd><code>{compactFingerprint(sample.model_fingerprint)}</code></dd></div>
                  <div><dt>Report</dt><dd><code>{compactFingerprint(report.report_fingerprint)}</code></dd></div>
                </dl>
              </>
            ) : <p>No sample prediction is available.</p>}
          </div>
        </details>
      </div>

      <p className="plain-note model-lab-note">
        Fictional teaching data only. This model is not a recommendation, cannot promote itself, and has no path to paper or live orders.
      </p>
    </div>
  );
}

function friendlyFeature(value: string): string {
  const labels: Record<string, string> = {
    return_1_basis_points: "1-minute return",
    return_3_basis_points: "3-minute return",
    moving_mean_gap_basis_points: "distance from moving mean",
    mean_absolute_move_basis_points: "recent movement",
    spread_basis_points: "bid–ask spread",
    volume_gap_basis_points: "volume change",
    semantic_state_code: "semantic market state"
  };
  return labels[value] ?? value.replaceAll("_", " ");
}

function friendlyControl(value: string): string {
  return value.replaceAll("-", " ").replace(/^./, (letter) => letter.toUpperCase());
}
