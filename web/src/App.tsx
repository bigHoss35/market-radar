import { FormEvent, useEffect, useState } from "react";
import "./splash.css";
import { useWorkspaceNavigation } from "./navigation";
import { Exploration } from "./components/Exploration";
import { AppearancePanel } from "./components/AppearancePanel";
import { useAppearance } from "./appearance";
import brand from "./config/brand.json";
import { levelFromQuestion, loadInitialBundle, loadMoment } from "./api";
import { SettingsPanel } from "./components/SettingsPanel";
import { IntakePanel } from "./components/IntakePanel";
import { IngestionPanel } from "./components/IngestionPanel";
import { MarketDashboard } from "./components/MarketDashboard";
import { SecurityMasterPanel } from "./components/SecurityMasterPanel";
import { LiveDataPanel } from "./components/LiveDataPanel";
import { ModelLabPanel } from "./components/ModelLabPanel";
import { SessionOperationsPanel } from "./components/SessionOperationsPanel";
import { GlossaryPanel } from "./components/GlossaryPanel";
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
  const { appearance, setAppearance } = useAppearance();
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const { path, go } = useWorkspaceNavigation();
  const entered = path !== "";
  const [bundle, setBundle] = useState<DemoBundle | null>(null);
  const [level, setLevel] = useState<DisclosureLevel>("overview");
  const [visited, setVisited] = useState<DisclosureLevel[]>(["overview"]);
  const [selectedTime, setSelectedTime] = useState(presentation.demo.finalTime);
  const [question, setQuestion] = useState("");
  const [questionOpen, setQuestionOpen] = useState(false);
  const [loadingMoment, setLoadingMoment] = useState(false);
  const [momentPickerOpen, setMomentPickerOpen] = useState(false);
  const [glossaryOpen, setGlossaryOpen] = useState(false);
  const [timeline, setTimeline] = useState<EvidenceItem[]>([]);

  useEffect(() => {
    if (path !== "explore/saved/trace") return;
    document.getElementById("main-content")?.focus();
    window.scrollTo({ top: 0, behavior: "instant" });
  }, [path]);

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
      <>
      <Splash
        onAppearance={() => setAppearanceOpen(true)}
        onEnter={() => {
          document.documentElement.scrollTop = 0;
          document.body.scrollTop = 0;
          go("stocks");
        }}
      />
      {appearanceOpen && <AppearancePanel selected={appearance.id} onSelect={setAppearance} onClose={() => setAppearanceOpen(false)} />}
      </>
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
        <button className="brand brand-button" type="button" onClick={() => go("")} aria-label={`Return to ${brand.name} welcome`}>
          <span className="brand-thread" aria-hidden="true" /><span>{brand.name}</span>
        </button>
        <div className="header-actions">
          <nav className="primary-nav" aria-label="Main navigation">
            <button type="button" className={path.startsWith("stocks") ? "is-active" : ""} aria-current={path.startsWith("stocks") ? "page" : undefined} onClick={() => go("stocks")}>Stocks</button>
            <button id="explore-trigger" type="button" className={path.startsWith("explore") ? "is-active" : ""} aria-current={path.startsWith("explore") ? "page" : undefined} onClick={() => go("explore/collection")}>Explore</button>
          </nav>
          <button className="text-action glossary-trigger" type="button" onClick={() => setGlossaryOpen(true)}>Glossary</button>
        </div>
      </header>

      {path.startsWith("stocks") ? (
        <MarketDashboard
          key={path.split("/")[1] ?? "companies"}
          mode={bundle.mode}
          selectedSymbol={path.split("/")[1] ?? null}
          view={(path.split("/")[2] ?? "price") as "price" | "replay" | "evidence" | "simulation"}
          onSelectSymbol={(symbol) => go(symbol ? `stocks/${symbol}` : "stocks")}
          onViewChange={(view) => go(`stocks/${path.split("/")[1]}${view === "price" ? "" : `/${view}`}`)}
        />
      ) : path === "explore/saved/trace" ? (
      <main id="main-content" className="trace-workspace" tabIndex={-1}>
        <nav className="exploration-trail" aria-label="Your path">
          <button type="button" onClick={() => go("explore/saved/open")}>← Back to saved data</button>
          <span aria-current="page">Explore / Saved data / Trace a result</span>
        </nav>
        <section className="hero" aria-labelledby="page-title">
          <h1 id="page-title">Trace a result</h1>
          <p className="plain-note">A fictional Aster example, from observation to evidence.</p>
          <button className="text-action" type="button" aria-expanded={momentPickerOpen} onClick={() => setMomentPickerOpen((open) => !open)}>{momentPickerOpen ? "Keep this moment" : "Choose another moment"}</button>
        </section>

        {momentPickerOpen && <section className="replay-card" aria-labelledby="timeline-title">
          <div className="replay-heading">
            <div>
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
            <span>{loadingMoment ? "Loading…" : "Saved view"}</span>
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
        </section>}

        <nav className="story-trail" aria-label="Explanation depth">
          {levels.filter((item, index) => visited.includes(item.id) && index <= currentIndex).map((item) => (
            item.id === level ? <span key={item.id} aria-current="step">{item.navLabel}</span> :
              <button key={item.id} type="button" onClick={() => openLevel(item.id)}>{item.navLabel} <span aria-hidden="true">/</span></button>
          ))}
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
      ) : (
        <Exploration path={path} go={go}>
          {path === "explore/collection/open" && <SessionOperationsPanel mode={bundle.mode} onOpenConnection={() => go("explore/collection/connection")} onClose={() => go("explore/collection")} />}
          {path === "explore/collection/connection" && <LiveDataPanel mode={bundle.mode} editable={bundle.runtimeConfig.editable} onBack={() => go("explore/collection/open")} onClose={() => go("explore/collection")} />}
          {path === "explore/companies/open" && <SecurityMasterPanel mode={bundle.mode} editable={bundle.runtimeConfig.editable} onClose={() => go("explore/companies")} />}
          {path === "explore/saved/open" && <IngestionPanel mode={bundle.mode} onClose={() => go("explore/saved")} onTrace={() => go("explore/saved/trace")} onAddTestData={() => go("explore/saved/intake")} />}
          {path === "explore/saved/intake" && <IntakePanel mode={bundle.mode} onClose={() => go("explore/saved/open")} />}
          {path === "explore/models/open" && <ModelLabPanel mode={bundle.mode} onClose={() => go("explore/models")} />}
          {path === "explore/settings/open" && <SettingsPanel config={bundle.runtimeConfig} mode={bundle.mode} onClose={() => go("explore/settings")} onActivated={applyRuntimeConfig} />}
        </Exploration>
      )}
      {glossaryOpen && <GlossaryPanel onClose={() => setGlossaryOpen(false)} />}
    </div>
  );
}

function Splash({
  onEnter,
  onAppearance
}: {
  onEnter: () => void;
  onAppearance: () => void;
}) {
  return (
    <main id="main-content" className="splash-screen">
      <header className="splash-header">
        <span className="splash-wordmark">{brand.name}</span>
      </header>

      <div className="splash-home">
        <section className="splash-copy" aria-labelledby="splash-title">
          <h1 id="splash-title">
            Trading, <em>with context.</em>
          </h1>
          <p className="splash-intro">Watch stocks, test ideas, and replay the day.</p>
          <div className="splash-actions">
            <button className="button splash-primary" type="button" onClick={onEnter}>
              Open workspace <span aria-hidden="true">→</span>
            </button>
          </div>
        </section>
        <div className="splash-trace" aria-hidden="true">
          <svg viewBox="0 0 560 72" fill="none" focusable="false">
            <path className="splash-trace-source" d="M0 12H170C225 12 225 36 280 36M0 60H170C225 60 225 36 280 36M0 36H280" />
            <path className="splash-trace-result" d="M280 36H560" />
            <path className="splash-trace-tick" d="M280 28V44M420 32V40" />
          </svg>
        </div>
      </div>
      <footer className="splash-note"><span>Fictional data. No real trades.</span><button className="text-action" type="button" onClick={onAppearance}>Change the mood</button></footer>
    </main>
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
        Derived from fictional evidence. Not verified facts or trading advice.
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
        Preferred by policy, not proven true. Review the policy in Explore → Settings.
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
