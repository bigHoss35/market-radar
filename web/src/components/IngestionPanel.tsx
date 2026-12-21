import { DialogFrame } from "./DialogFrame";
import { TopicExplorer } from "./TopicExplorer";
import { useEffect, useState } from "react";
import { loadIngestionHealth } from "../api";
import { compactFingerprint, formatFriendlyTime, hostLabel } from "../format";
import type { DemoBundle, IngestionHealth } from "../types";

export function IngestionPanel({
  mode,
  onClose,
  onTrace,
  onAddTestData
}: {
  mode: DemoBundle["mode"];
  onClose: () => void;
  onTrace: () => void;
  onAddTestData: () => void;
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
    <DialogFrame className="flow-dialog" labelledBy="flow-title" onClose={onClose}>
      <header className="settings-header">
        <div>
          <p className="eyebrow">Fictional stream</p>
          <h2 id="flow-title">Saved data</h2>
        </div>
        <button className="icon-button" type="button" onClick={onClose} aria-label="Close data flow">
          ×
        </button>
      </header>

      {!health && !error && <p className="flow-loading">Checking the fictional stream…</p>}
      {error && <p className="notice notice-error" role="alert">{error}</p>}
      {health && <HealthContent health={health} onTrace={onTrace} onAddTestData={onAddTestData} />}

      {!health && error && <nav className="thread-branches" aria-label="Follow this data">
        <button type="button" onClick={onTrace}>Trace a result<span aria-hidden="true">↗</span></button>
        <button type="button" onClick={onAddTestData}>Add test data<span aria-hidden="true">↗</span></button>
      </nav>}

      <div className="settings-actions">
        <button className="button button-primary" type="button" onClick={onClose}>Done</button>
      </div>
    </DialogFrame>
  );
}

function HealthContent({ health, onTrace, onAddTestData }: { health: IngestionHealth; onTrace: () => void; onAddTestData: () => void }) {
  const caughtUp = health.state === "caught-up" && health.cursor.lag === 0;
  const percent = health.cursor.available === 0
    ? 100
    : Math.round((health.cursor.committed / health.cursor.available) * 100);
  const tiers = [
    {
      name: "Hot",
      description: "Ready for the screen.",
      detail: `${health.storage.hot.objects} objects · ${health.storage.hot.retention_days} day window`
    },
    {
      name: "Warm",
      description: "Kept for replay.",
      detail: `${health.storage.warm.objects} objects · ${health.storage.warm.retention_days} day window`
    },
    {
      name: "Cold",
      description: "Archived for the long term.",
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

      <TopicExplorer menuLabel="Saved data paths" backLabel="Saved data paths" topics={[
        { id: "storage", label: "Where it lives", content: <TopicExplorer menuLabel="Storage layers" backLabel="Storage layers" topics={tiers.map((tier) => ({
          id: tier.name, label: tier.name, hint: tier.description,
          content: <div className="storage-record"><p>{tier.description}</p><strong>{tier.detail}</strong></div>
        }))} /> },
        { id: "progress", label: "Collection progress", content: <section className="cursor-card" aria-labelledby="cursor-title">
        <div className="cursor-heading">
          <div>
            <span>Source progress</span>
            <strong id="cursor-title">Cursor {health.cursor.committed} of {health.cursor.available}</strong>
          </div>
          <strong>{percent}%</strong>
        </div>
        <div className="cursor-track" role="progressbar" aria-label="Source changes stored" aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100}>
          <span style={{ width: `${percent}%` }} />
        </div>
        <div className="flow-route" aria-label="Ingestion route">
          <span>Source</span><i aria-hidden="true" /><span>Receipt</span><i aria-hidden="true" />
          <span>Checks</span><i aria-hidden="true" /><span>Checkpoint</span>
        </div>
      </section> },
        { id: "checkpoint", label: "Checkpoint & format", content: <dl className="detail-list">
          <div><dt>Last success</dt><dd>{health.activity.last_success_at_utc ? formatFriendlyTime(health.activity.last_success_at_utc) : "Not yet"}</dd></div>
          <div><dt>Checkpoint history</dt><dd>{health.storage.checkpoint_history} immutable records</dd></div>
          <div><dt>Stored format</dt><dd>{health.storage.format} · compression {health.storage.compression}</dd></div>
          <div><dt>UTC partition clock</dt><dd>Server receipt time</dd></div>
          <div><dt>Configuration</dt><dd><code>{compactFingerprint(health.configuration_fingerprint)}</code></dd></div>
          <div><dt>Errors / gaps</dt><dd>{health.activity.error_count} / {health.activity.gap_errors}</dd></div>
        </dl> },
        { id: "trace", label: "Trace a result", onOpen: onTrace },
        { id: "test-data", label: "Add test data", onOpen: onAddTestData }
      ]} />
    </div>
  );
}
