import { FormEvent, useEffect, useRef, useState } from "react";
import { levelFromQuestion, loadInitialBundle, loadMoment } from "./api";
import { SettingsPanel } from "./components/SettingsPanel";
import { IntakePanel } from "./components/IntakePanel";
import { IngestionPanel } from "./components/IngestionPanel";
import { MarketDashboard } from "./components/MarketDashboard";
import { SecurityMasterPanel } from "./components/SecurityMasterPanel";
import { LiveDataPanel } from "./components/LiveDataPanel";
import { ModelLabPanel } from "./components/ModelLabPanel";
import { SessionOperationsPanel } from "./components/SessionOperationsPanel";
import presentation from "./config/presentation.json";
import {
  compactFingerprint,
  formatFriendlyTime,
  formatUtcTime,
  hostLabel,
  stateTokens
} from "./format";
import type {
  DemoBundle,
  DisclosureLevel,
  EvidenceItem,
  FusionProjection,
  RuntimeConfigResponse
} from "./types";

const levels = presentation.levels as Array<{
  id: DisclosureLevel;
  navLabel: string;
  eyebrow: string;
  title: string;
  nextLabel: string;
}>;

export default function App() {
  const [entered, setEntered] = useState(false);
  const [workspace, setWorkspace] = useState<"market" | "explain">("market");
  const [bundle, setBundle] = useState<DemoBundle | null>(null);
  const [level, setLevel] = useState<DisclosureLevel>("overview");
  const [visited, setVisited] = useState<DisclosureLevel[]>(["overview"]);
  const [selectedTime, setSelectedTime] = useState(presentation.demo.finalTime);
  const [question, setQuestion] = useState("");
  const [questionOpen, setQuestionOpen] = useState(false);
  const [loadingMoment, setLoadingMoment] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [dataMenuOpen, setDataMenuOpen] = useState(false);
  const [dataView, setDataView] = useState<"entities" | "intake" | "pipeline" | null>(null);
  const [operationsView, setOperationsView] = useState<"status" | "connection" | null>(null);
  const [modelLabOpen, setModelLabOpen] = useState(false);
  const [timeline, setTimeline] = useState<EvidenceItem[]>([]);
  const dataMenuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!entered) {
      document.documentElement.scrollTop = 0;
      document.body.scrollTop = 0;
      const frame = window.requestAnimationFrame(() => {
        window.scrollTo({ top: 0, left: 0, behavior: "auto" });
      });
      return () => window.cancelAnimationFrame(frame);
    }
    return undefined;
  }, [entered]);

  useEffect(() => {
    if (!dataMenuOpen) return undefined;
    function closeMenu(event: KeyboardEvent) {
      if (event.key === "Escape") setDataMenuOpen(false);
    }
    function closeMenuOnOutsidePress(event: PointerEvent) {
      if (event.target instanceof Node && !dataMenuRef.current?.contains(event.target)) {
        setDataMenuOpen(false);
      }
    }
    document.addEventListener("keydown", closeMenu);
    document.addEventListener("pointerdown", closeMenuOnOutsidePress);
    return () => {
      document.removeEventListener("keydown", closeMenu);
      document.removeEventListener("pointerdown", closeMenuOnOutsidePress);
    };
  }, [dataMenuOpen]);

  useEffect(() => {
    let active = true;
    void loadInitialBundle().then((loaded) => {
      if (!active) return;
      const lastEvidence = loaded.explanation.evidence.at(-1)?.first_seen_at_utc;
      setBundle(loaded);
      setTimeline(loaded.explanation.evidence);
      if (lastEvidence) setSelectedTime(lastEvidence);
    });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (!bundle || selectedTime === bundle.explanation.knowledge_time_utc) return;
    let active = true;
    setLoadingMoment(true);
    void loadMoment(selectedTime, bundle.mode)
      .then((moment) => {
        if (active) setBundle((current) => (current ? { ...current, ...moment } : current));
      })
      .finally(() => {
        if (active) setLoadingMoment(false);
      });
    return () => {
      active = false;
    };
  }, [selectedTime]);

  function openLevel(next: DisclosureLevel) {
    setLevel(next);
    setVisited((current) => (current.includes(next) ? current : [...current, next]));
    window.setTimeout(() => {
      document.getElementById("story-panel")?.focus();
    }, 0);
  }

  function submitQuestion(event: FormEvent) {
    event.preventDefault();
    openLevel(levelFromQuestion(question));
  }

  async function applyRuntimeConfig(config: RuntimeConfigResponse) {
    if (!bundle) return;
    const moment = await loadMoment(selectedTime, bundle.mode);
    setBundle({ ...bundle, ...moment, runtimeConfig: config });
  }

  if (!entered) {
    return (
      <Splash
        onEnter={() => {
          document.documentElement.scrollTop = 0;
          document.body.scrollTop = 0;
          setWorkspace("market");
          setEntered(true);
        }}
      />
    );
  }

  if (!bundle) {
    return (
      <main className="loading-screen" aria-live="polite">
        <div className="loading-mark" aria-hidden="true" />
        <p>Preparing the fictional replay…</p>
      </main>
    );
  }

  const currentLevel = levels.find((item) => item.id === level) ?? levels[0];
  if (!currentLevel) return null;
  const currentIndex = levels.indexOf(currentLevel);
  const nextLevel = levels[currentIndex + 1];

  return (
    <div className="app-shell">
      <header className="site-header">
        <button className="brand brand-button" type="button" onClick={() => setEntered(false)} aria-label="Return to Market Radar welcome">
          <BrandMark />
          <span>Market Radar</span>
        </button>
        <div className="header-actions">
          <nav className="primary-nav" aria-label="Main navigation">
            <button
              type="button"
              className={workspace === "market" ? "is-active" : ""}
              aria-current={workspace === "market" ? "page" : undefined}
              onClick={() => setWorkspace("market")}
            >
              Market
            </button>
            <button
              type="button"
              className={workspace === "explain" ? "is-active" : ""}
              aria-current={workspace === "explain" ? "page" : undefined}
              onClick={() => setWorkspace("explain")}
            >
              Explain
            </button>
            <div
              ref={dataMenuRef}
              className="primary-nav-menu"
              onBlur={(event) => {
                if (!event.currentTarget.contains(event.relatedTarget)) setDataMenuOpen(false);
              }}
            >
              <button
                type="button"
                className={dataView !== null ? "is-active" : ""}
                aria-expanded={dataMenuOpen}
                aria-haspopup="menu"
                onClick={() => setDataMenuOpen((open) => !open)}
              >
                Data <span aria-hidden="true">⌄</span>
              </button>
              {dataMenuOpen && (
                <div className="primary-nav-popover" role="menu" aria-label="Data tasks">
                  <button type="button" role="menuitem" onClick={() => { setDataView("entities"); setDataMenuOpen(false); }}>
                    <strong>Find an entity</strong>
                  </button>
                  <button type="button" role="menuitem" onClick={() => { setDataView("intake"); setDataMenuOpen(false); }}>
                    <strong>Add an observation</strong>
                  </button>
                  <button type="button" role="menuitem" onClick={() => { setDataView("pipeline"); setDataMenuOpen(false); }}>
                    <strong>Check the pipeline</strong>
                  </button>
                </div>
              )}
            </div>
            <button
              type="button"
              className={operationsView !== null ? "is-active" : ""}
              onClick={() => setOperationsView("status")}
            >
              Operations
            </button>
            <button
              type="button"
              className={modelLabOpen ? "is-active" : ""}
              onClick={() => setModelLabOpen(true)}
            >
              Models
            </button>
            <button
              type="button"
              className={settingsOpen ? "is-active" : ""}
              onClick={() => setSettingsOpen(true)}
            >
              Config
            </button>
          </nav>
          <span className="fictional-badge">Fictional</span>
        </div>
      </header>

      {workspace === "market" ? (
        <MarketDashboard mode={bundle.mode} onOpenReplay={() => setWorkspace("explain")} />
      ) : (
      <main id="main-content">
        <section className="hero" aria-labelledby="page-title">
          <p className="eyebrow">Explain</p>
          <h1 id="page-title">Trace one moment.</h1>
          <p className="hero-copy">Move from observation to evidence.</p>
        </section>

        <section className="replay-card" aria-labelledby="timeline-title">
          <div className="replay-heading">
            <div>
              <p className="eyebrow">Morning replay</p>
              <h2 id="timeline-title">{presentation.demo.displayName}</h2>
            </div>
            <div className="time-readout" aria-live="polite">
              <strong>{formatFriendlyTime(selectedTime)} {presentation.demo.timeZoneLabel}</strong>
              <span>{formatUtcTime(selectedTime)}</span>
            </div>
          </div>

          <div className="timeline" aria-label="Choose a moment in the replay">
            {timeline.map((item, index) => {
              const kind = presentation.observationKinds[
                item.observation_kind as keyof typeof presentation.observationKinds
              ];
              const selected = item.first_seen_at_utc === selectedTime;
              return (
                <button
                  key={item.event_id}
                  type="button"
                  className={`timeline-stop ${selected ? "is-selected" : ""}`}
                  aria-pressed={selected}
                  onClick={() => setSelectedTime(item.first_seen_at_utc)}
                >
                  <span className="timeline-dot" aria-hidden="true" />
                  <span>{formatFriendlyTime(item.first_seen_at_utc)}</span>
                  <small>{kind?.label ?? "Observation"}</small>
                </button>
              );
            })}
          </div>
          <div className="timeline-controls">
            <button
              className="button button-quiet"
              type="button"
              disabled={timeline.findIndex((item) => item.first_seen_at_utc === selectedTime) <= 0}
              onClick={() => {
                const index = timeline.findIndex(
                  (item) => item.first_seen_at_utc === selectedTime
                );
                const prior = timeline[index - 1];
                if (prior) setSelectedTime(prior.first_seen_at_utc);
              }}
            >
              Previous moment
            </button>
            <span>{loadingMoment ? "Replaying…" : "Knowledge-time view"}</span>
            <button
              className="button button-quiet"
              type="button"
              disabled={
                timeline.findIndex((item) => item.first_seen_at_utc === selectedTime) >=
                timeline.length - 1
              }
              onClick={() => {
                const index = timeline.findIndex(
                  (item) => item.first_seen_at_utc === selectedTime
                );
                const next = timeline[index + 1];
                if (next) setSelectedTime(next.first_seen_at_utc);
              }}
            >
              Next moment
            </button>
          </div>
        </section>

        <nav className="story-nav" aria-label="Explanation depth">
          {levels.map((item, index) => {
            const available = visited.includes(item.id) || index <= currentIndex;
            return (
              <button
                key={item.id}
                type="button"
                className={level === item.id ? "is-active" : ""}
                disabled={!available}
                aria-current={level === item.id ? "step" : undefined}
                onClick={() => openLevel(item.id)}
              >
                <span>{index + 1}</span>
                {item.navLabel}
              </button>
            );
          })}
        </nav>

        <section
          id="story-panel"
          className="story-panel"
          tabIndex={-1}
          aria-labelledby="story-title"
        >
          <header className="story-header">
            <p className="eyebrow">{currentLevel.eyebrow}</p>
            <h2 id="story-title">{currentLevel.title}</h2>
          </header>

          {level === "overview" && <Overview bundle={bundle} />}
          {level === "evidence" && <Evidence evidence={bundle.explanation.evidence} />}
          {level === "fusion" && <Fusion projections={bundle.fusion.projections} />}
          {level === "audit" && <Audit bundle={bundle} />}

          <div className="story-actions">
            {currentIndex > 0 && (
              <button
                className="button button-secondary"
                type="button"
                onClick={() => openLevel(levels[currentIndex - 1]?.id ?? "overview")}
              >
                Back
              </button>
            )}
            {nextLevel && (
              <button
                className="button button-primary"
                type="button"
                onClick={() => openLevel(nextLevel.id)}
              >
                {currentLevel.nextLabel}
              </button>
            )}
          </div>
        </section>

        <section className="question-card" aria-labelledby="question-title">
          <div>
            <span className="eyebrow">Optional</span>
            <strong id="question-title">Ask a question</strong>
          </div>
          <button className="button button-quiet" type="button" onClick={() => setQuestionOpen((open) => !open)}>
            {questionOpen ? "Close" : "Ask"}
          </button>
          {questionOpen && (
            <form onSubmit={submitQuestion} aria-labelledby="question-title">
              <label className="sr-only" htmlFor="question-input">
                Ask about this replay
              </label>
              <div className="question-input-wrap">
                <input
                  id="question-input"
                  value={question}
                  onChange={(event) => setQuestion(event.target.value)}
                  placeholder="Why did the state change?"
                />
                <button className="button button-primary" type="submit" disabled={!question.trim()}>
                  Ask
                </button>
              </div>
              <div className="suggestions" aria-label="Suggested questions">
                {presentation.guidedQuestions.map((item) => (
                  <button
                    key={item.label}
                    type="button"
                    onClick={() => {
                      setQuestion(item.label);
                      openLevel(item.level as DisclosureLevel);
                    }}
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </form>
          )}
        </section>
      </main>
      )}

      <footer className="site-footer">
        <span>Fictional · observation only</span>
        <span>{bundle.mode === "live" ? "Local API" : "Preview"}</span>
      </footer>

      {settingsOpen && (
        <SettingsPanel
          config={bundle.runtimeConfig}
          mode={bundle.mode}
          onClose={() => setSettingsOpen(false)}
          onActivated={applyRuntimeConfig}
        />
      )}
      {dataView === "intake" && (
        <IntakePanel mode={bundle.mode} onClose={() => setDataView(null)} />
      )}
      {dataView === "pipeline" && (
        <IngestionPanel mode={bundle.mode} onClose={() => setDataView(null)} />
      )}
      {dataView === "entities" && (
        <SecurityMasterPanel
          mode={bundle.mode}
          editable={bundle.runtimeConfig.editable}
          onClose={() => setDataView(null)}
        />
      )}
      {operationsView === "connection" && (
        <LiveDataPanel
          mode={bundle.mode}
          editable={bundle.runtimeConfig.editable}
          onBack={() => setOperationsView("status")}
          onClose={() => setOperationsView(null)}
        />
      )}
      {modelLabOpen && (
        <ModelLabPanel mode={bundle.mode} onClose={() => setModelLabOpen(false)} />
      )}
      {operationsView === "status" && (
        <SessionOperationsPanel
          mode={bundle.mode}
          onOpenConnection={() => setOperationsView("connection")}
          onClose={() => setOperationsView(null)}
        />
      )}
    </div>
  );
}

function Splash({
  onEnter
}: {
  onEnter: () => void;
}) {
  return (
    <main id="main-content" className="splash-screen">
      <header className="splash-header">
        <div className="brand" aria-label="Market Radar">
          <BrandMark />
          <span>Market Radar</span>
        </div>
        <span className="splash-demo-badge">Fictional</span>
      </header>

      <div className="splash-home">
        <section className="splash-copy" aria-labelledby="splash-title">
          <p className="splash-kicker">Market intelligence, replayed</p>
          <h1 id="splash-title" aria-label="See the market. Trace the why.">
            See the market.<br /><em>Trace the why.</em>
          </h1>
          <p className="splash-intro">Rewind any moment to its evidence.</p>
          <div className="splash-actions">
            <button className="button splash-primary" type="button" onClick={onEnter}>
              Explore the market <span aria-hidden="true">→</span>
            </button>
          </div>
          <div className="splash-boundaries" aria-label="Safety boundaries">
            <span>Fictional data</span>
            <span>No orders</span>
            <span>Fully traceable</span>
          </div>
        </section>
        <div className="splash-truth-surface" aria-hidden="true">
          <svg viewBox="0 0 640 420" role="presentation">
            <g className="truth-grid">
              <path d="M0 84H640M0 168H640M0 252H640M0 336H640" />
              <path d="M128 0V420M256 0V420M384 0V420M512 0V420" />
            </g>
            <path className="truth-source truth-source-one" d="M18 304 C102 292 129 205 206 224 S325 302 389 248 S501 96 622 120" />
            <path className="truth-source truth-source-two" d="M18 258 C88 264 135 150 214 174 S326 233 402 188 S515 154 622 162" />
            <path className="truth-source truth-source-three" d="M18 330 C96 326 139 274 217 282 S342 217 408 228 S527 204 622 192" />
            <path className="truth-projection" d="M18 286 C92 278 135 218 210 226 S331 255 399 211 S514 151 622 158" />
            <path className="truth-playhead" d="M408 36V384" />
            <rect className="truth-marker" x="401" y="204" width="14" height="14" />
            <rect className="truth-marker truth-marker-muted" x="204" y="220" width="10" height="10" />
          </svg>
        </div>
      </div>
    </main>
  );
}

function BrandMark() {
  return (
    <svg className="brand-mark" viewBox="0 0 32 32" aria-hidden="true" focusable="false">
      <path className="brand-source" d="M5 7h4c5 0 4 7 10 7h2" />
      <path className="brand-source" d="M5 16h16" />
      <path className="brand-source" d="M5 25h4c5 0 4-7 10-7h2" />
      <path className="brand-projection" d="M19 16h8" />
      <rect x="4" y="6" width="2" height="2" />
      <rect x="4" y="15" width="2" height="2" />
      <rect x="4" y="24" width="2" height="2" />
      <rect className="brand-end" x="26" y="14.5" width="2.5" height="3" />
    </svg>
  );
}

function Overview({ bundle }: { bundle: DemoBundle }) {
  const tokens = stateTokens(bundle.explanation.semantic_state);
  return (
    <div className="overview-content">
      <p className="answer-lead">
        By this moment, the system had {tokens.length === 1 ? "one" : tokens.length} clear
        observation{tokens.length === 1 ? "" : "s"} about Aster.
      </p>
      <div className="state-list">
        {tokens.map((token) => {
          const state = presentation.stateLabels[
            token as keyof typeof presentation.stateLabels
          ];
          return (
            <div className="state-row" key={token}>
              <span className="state-check" aria-hidden="true">✓</span>
              <div>
                <strong>{state?.label ?? token}</strong>
                <p>{state?.description}</p>
              </div>
            </div>
          );
        })}
      </div>
      <p className="plain-note">
        These are derived research states. They describe what the system had
        observed—not what is objectively true and not what anyone should trade.
      </p>
    </div>
  );
}

function Evidence({ evidence }: { evidence: EvidenceItem[] }) {
  return (
    <div className="evidence-list">
      {evidence.map((item, index) => {
        const kind = presentation.observationKinds[
          item.observation_kind as keyof typeof presentation.observationKinds
        ];
        const state = presentation.stateLabels[
          item.asserted_state as keyof typeof presentation.stateLabels
        ];
        return (
          <article className="evidence-card" key={item.event_id}>
            <div className={`source-icon tone-${kind?.tone ?? "teal"}`} aria-hidden="true">
              {index + 1}
            </div>
            <div className="evidence-copy">
              <div className="evidence-title-row">
                <div>
                  <span>{kind?.label ?? "Observation"}</span>
                  <h3>{state?.shortLabel ?? item.asserted_state}</h3>
                </div>
                <time dateTime={item.first_seen_at_utc}>
                  {formatFriendlyTime(item.first_seen_at_utc)}
                </time>
              </div>
              <p>{kind?.description}. This observation added the “{state?.shortLabel}” state.</p>
              <details>
                <summary>Source and receipt</summary>
                <dl className="detail-list">
                  <div><dt>Source</dt><dd>{hostLabel(item.source_url)}</dd></div>
                  <div><dt>Receipts retained</dt><dd>{item.receipt_ids.length}</dd></div>
                  <div><dt>Event fingerprint</dt><dd><code>{compactFingerprint(item.event_id)}</code></dd></div>
                </dl>
              </details>
            </div>
          </article>
        );
      })}
    </div>
  );
}

function Fusion({ projections }: { projections: FusionProjection[] }) {
  const status = projections.find((item) => item.field === "issuer_status");
  if (!status) {
    return <p className="empty-state">No source conflict was available at this moment.</p>;
  }
  const preferredKind = status.candidates[0]?.kind;
  const preferredSource = preferredKind
    ? presentation.observationKinds[
        preferredKind as keyof typeof presentation.observationKinds
      ]?.label.toLowerCase()
    : "highest-priority source";
  return (
    <div className="fusion-content">
      <div className="fusion-answer">
        <span className="derived-label">Derived best-available value</span>
        <strong>
          {presentation.valueLabels[
            status.selected_value as keyof typeof presentation.valueLabels
          ] ?? status.selected_value}
        </strong>
        <p>
          The configured policy considered the {preferredSource} first. Every
          other observation is preserved and remains visible below.
        </p>
      </div>
      <div className="candidate-list">
        {status.candidates.map((candidate, index) => {
          const kind = presentation.observationKinds[
            candidate.kind as keyof typeof presentation.observationKinds
          ];
          const selected = candidate.event_id === status.selected_event_id;
          return (
            <article className={`candidate-card ${selected ? "is-selected" : ""}`} key={candidate.event_id}>
              <div>
                <span>{kind?.label ?? candidate.kind}</span>
                <strong>
                  {presentation.valueLabels[
                    candidate.value as keyof typeof presentation.valueLabels
                  ] ?? candidate.value}
                </strong>
              </div>
              <div className="candidate-result">
                {selected ? "Selected by policy" : `Kept as alternative ${index}`}
              </div>
            </article>
          );
        })}
      </div>
      <p className="plain-note">
        “Selected” means preferred by this versioned policy. It does not mean
        proven true. You can preview a different policy in Config.
      </p>
    </div>
  );
}

function Audit({ bundle }: { bundle: DemoBundle }) {
  const checks = [
    `${bundle.manifest.record_count} canonical events are in the replay tape`,
    `${bundle.manifest.quality_counts.quarantined} observations were quarantined`,
    `${bundle.runtimeConfig.audit.length} runtime configuration change${bundle.runtimeConfig.audit.length === 1 ? "" : "s"} recorded`
  ];
  return (
    <div className="audit-content">
      <div className="audit-summary">
        <span className="audit-seal" aria-hidden="true">✓</span>
        <div>
          <strong>This replay is internally reproducible</strong>
          <p>Its data, policies, code, ontology, and shapes are fingerprinted.</p>
        </div>
      </div>
      <ul className="audit-checks">
        {checks.map((check) => <li key={check}>{check}</li>)}
      </ul>
      <details className="technical-details">
        <summary>Show technical fingerprints</summary>
        <dl className="detail-list">
          <div><dt>Manifest</dt><dd><code>{compactFingerprint(bundle.manifest.manifest_id)}</code></dd></div>
          <div><dt>State</dt><dd><code>{compactFingerprint(bundle.explanation.state_fingerprint)}</code></dd></div>
          {Object.entries(bundle.manifest.fingerprints).map(([name, value]) => (
            <div key={name}><dt>{name.replaceAll("_", " ")}</dt><dd><code>{compactFingerprint(value)}</code></dd></div>
          ))}
        </dl>
      </details>
    </div>
  );
}
