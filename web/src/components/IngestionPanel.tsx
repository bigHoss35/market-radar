import { useEffect, useState } from "react";
import { loadIngestionHealth } from "../api";
import { compactFingerprint, formatFriendlyTime, hostLabel } from "../format";
import type { DemoBundle, IngestionHealth } from "../types";

export function IngestionPanel({
  mode,
  onClose
}: {
  mode: DemoBundle["mode"];
  onClose: () => void;
}) {
  const [health, setHealth] = useState<IngestionHealth | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    void loadIngestionHealth(mode)
      .then((value) => {
        if (active) setHealth(value);
      })
      .catch((caught: unknown) => {
        if (active) {
          setError(caught instanceof Error ? caught.message : "Ingestion health is unavailable.");
        }
      });
    return () => {
      active = false;
    };
  }, [mode]);

  return (
    <div className="dialog-backdrop" role="presentation">
      <section
        className="flow-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="flow-title"
      >
        <header className="settings-header">
          <div>
            <p className="eyebrow">Automated intake</p>
            <h2 id="flow-title">Follow the data, one step at a time</h2>
            <p>A friendly view of source progress, durable checkpoints, and storage.</p>
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close data flow">
            ×
          </button>
        </header>

        {!health && !error && <p className="flow-loading">Checking the fictional stream…</p>}
        {error && <p className="notice notice-error" role="alert">{error}</p>}
        {health && <HealthContent health={health} />}

        <div className="settings-actions">
          <button className="button button-primary" type="button" onClick={onClose}>Done</button>
        </div>
      </section>
    </div>
  );
}

function HealthContent({ health }: { health: IngestionHealth }) {
  const caughtUp = health.state === "caught-up" && health.cursor.lag === 0;
  const percent = health.cursor.available === 0
    ? 100
    : Math.round((health.cursor.committed / health.cursor.available) * 100);
  const tiers = [
    {
      name: "Hot",
      icon: "01",
      description: "Fast, current-day reading for the interface.",
      detail: `${health.storage.hot.objects} objects · ${health.storage.hot.retention_days} day window`
    },
    {
      name: "Warm",
      icon: "02",
      description: "The canonical replay source. This is the durable truth layer.",
      detail: `${health.storage.warm.objects} objects · ${health.storage.warm.retention_days} day window`
    },
    {
      name: "Cold",
      icon: "03",
      description: "Immutable long-term destination when an object becomes eligible.",
      detail: `${health.storage.cold.objects} objects · after ${health.storage.cold.after_days} days`
    }
  ];

  return (
    <div className="flow-content">
      <section className={`flow-status ${caughtUp ? "is-healthy" : ""}`} aria-live="polite">
        <span className="flow-pulse" aria-hidden="true" />
        <div>
          <span>{caughtUp ? "Caught up" : "In progress"}</span>
          <strong>{caughtUp ? "Every available change is safely stored" : `${health.cursor.lag} changes remain`}</strong>
          <p>{hostLabel(health.source.source_url)} · fictional, non-resolving source</p>
        </div>
      </section>

      <section className="cursor-card" aria-labelledby="cursor-title">
        <div className="cursor-heading">
          <div>
            <span>Source progress</span>
            <strong id="cursor-title">Cursor {health.cursor.committed} of {health.cursor.available}</strong>
          </div>
          <strong>{percent}%</strong>
        </div>
        <div className="cursor-track" aria-label={`${percent}% of source changes committed`}>
          <span style={{ width: `${percent}%` }} />
        </div>
        <div className="flow-route" aria-label="Ingestion route">
          <span>Source</span><i aria-hidden="true" /><span>Receipt</span><i aria-hidden="true" />
          <span>Checks</span><i aria-hidden="true" /><span>Checkpoint</span>
        </div>
      </section>

      <section className="tier-section" aria-labelledby="tier-title">
        <p className="eyebrow">Storage, explained simply</p>
        <h3 id="tier-title">Open only the layer you want</h3>
        <div className="tier-list">
          {tiers.map((tier) => (
            <details className="tier-card" key={tier.name}>
              <summary>
                <span>{tier.icon}</span>
                <div><strong>{tier.name}</strong><small>{tier.description}</small></div>
                <b aria-hidden="true">+</b>
              </summary>
              <p>{tier.detail}</p>
            </details>
          ))}
        </div>
      </section>

      <details className="technical-details flow-details">
        <summary>Show checkpoint and format details</summary>
        <dl className="detail-list">
          <div><dt>Last success</dt><dd>{health.activity.last_success_at_utc ? formatFriendlyTime(health.activity.last_success_at_utc) : "Not yet"}</dd></div>
          <div><dt>Checkpoint history</dt><dd>{health.storage.checkpoint_history} immutable records</dd></div>
          <div><dt>Stored format</dt><dd>{health.storage.format} · compression {health.storage.compression}</dd></div>
          <div><dt>UTC partition clock</dt><dd>Server receipt time</dd></div>
          <div><dt>Configuration</dt><dd><code>{compactFingerprint(health.configuration_fingerprint)}</code></dd></div>
          <div><dt>Errors / gaps</dt><dd>{health.activity.error_count} / {health.activity.gap_errors}</dd></div>
        </dl>
      </details>

      <p className="plain-note flow-note">
        This source is generated and fictional. The production-shaped path is real; no external market connection or trading capability is active.
      </p>
    </div>
  );
}
