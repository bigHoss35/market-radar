import { useEffect, useRef, useState, type CSSProperties, type PointerEvent } from "react";
import brand from "../config/brand.json";
import covers from "../config/covers.json";
import { resolveAppearance } from "../appearance";
import { ClaimFlowSculpture, illustratedSource, type ClaimStage } from "./ClaimFlowSculpture";
import claimStory from "../config/claim-illustration.json";
import { DialogFrame } from "./DialogFrame";
import "../splash.css";
import "../claim-illustration.css";

function coverTokens(id: string): CSSProperties {
  return Object.fromEntries(Object.entries(resolveAppearance(id).tokens).map(([key, value]) => [`--${key}`, value]));
}

function HiddenMachine({ onExplore }: { onExplore: () => void }) {
  const [stepIndex, setStepIndex] = useState(0);
  const step = claimStory.steps[stepIndex]!;
  const stage = step.id as ClaimStage;
  const ref = useRef<HTMLDivElement>(null);
  const frame = useRef<number | null>(null);
  const reduced = useRef(false);
  function reset() {
    if (frame.current !== null) cancelAnimationFrame(frame.current);
    frame.current = null;
    if (!ref.current) return;
    ref.current.dataset.hover = "false";
    ref.current.style.removeProperty("--reveal-x");
    ref.current.style.removeProperty("--reveal-y");
  }
  useEffect(() => {
    const query = window.matchMedia("(prefers-reduced-motion: reduce)");
    const update = () => { reduced.current = query.matches; reset(); };
    update(); query.addEventListener("change", update);
    return () => { query.removeEventListener("change", update); if (frame.current !== null) cancelAnimationFrame(frame.current); };
  }, []);
  function follow(event: PointerEvent<HTMLDivElement>) {
    if (reduced.current || event.pointerType !== "mouse" || frame.current !== null) return;
    const { clientX, clientY } = event;
    frame.current = requestAnimationFrame(() => {
      frame.current = null;
      const element = ref.current;
      if (!element) return;
      const box = element.getBoundingClientRect();
      element.style.setProperty("--reveal-x", `${Math.max(0, Math.min(box.width, clientX - box.left))}px`);
      element.style.setProperty("--reveal-y", `${Math.max(0, Math.min(box.height, clientY - box.top))}px`);
      element.dataset.hover = "true";
    });
  }
  return (
    <div className="claim-machine">
      <div className="hidden-machine" ref={ref} onPointerMove={follow} onPointerLeave={reset} data-stage={stage}
        style={{ "--reveal-radius": `${covers.revealRadiusPx}px` } as CSSProperties}>
        <div className="machine-aura" aria-hidden="true" />
        <div className="machine-haze" aria-hidden="true"><ClaimFlowSculpture stage={stage} /></div>
        <div className="machine-detail" aria-hidden="true"><ClaimFlowSculpture stage={stage} /></div>
        <div className="machine-surface" aria-hidden="true" />
        <button className="machine-reveal" type="button" onClick={onExplore}>
          <span className="reveal-cross" aria-hidden="true">+</span>Look beneath
        </button>
      </div>
      <section className="claim-caption" aria-label="How the graph gets its current view">
        <div className="claim-caption-heading">
          <span className="claim-step" aria-hidden="true">{String(stepIndex + 1).padStart(2, "0")} / {String(claimStory.steps.length).padStart(2, "0")}</span>
          <span>Fictional illustration · not live</span>
        </div>
        <div className="claim-story" aria-live="polite" aria-atomic="true">
          <p>{step.title}</p>
          <span className="sr-only">{step.description}</span>
          {stage === "policy" && <p className="claim-rule">Name priority: {claimStory.sourcePriority.map((id) => id.toUpperCase()).join(" → ")}</p>}
          {stage === "projection" && <p className="claim-rule">{claimStory.field}: {illustratedSource.value} · {illustratedSource.id.toUpperCase()}</p>}
        </div>
        <ul className="claim-legend" aria-label="Illustrative source claims">
          {claimStory.sources.map((source) => <li key={source.id} style={{ "--source-color": `var(--${source.color})` } as CSSProperties}>
            <span className={`claim-key claim-key-${source.shape}`} aria-hidden="true" />
            <span>{source.label}{stage !== "claims" && <small>{source.value}</small>}</span>
          </li>)}
        </ul>
        <div className="claim-story-actions">
          <button type="button" className="text-action" onClick={() => setStepIndex((value) => (value + 1) % claimStory.steps.length)}>
            {step.action}<span aria-hidden="true"> ↗</span>
          </button>
          {stage === "projection" && <span>Other claims kept.</span>}
        </div>
      </section>
    </div>
  );
}

export function Splash({ cover, onEnter, onAppearance, onExplore }: {
  cover: string;
  onEnter: () => void;
  onAppearance: () => void;
  onExplore: () => void;
}) {
  return (
    <main id="main-content" className="splash-screen" data-cover={cover} style={coverTokens(cover)}>
      <header className="splash-header" aria-hidden="true"><span className="splash-mark">s.</span></header>
      <section className="splash-home" aria-labelledby="splash-title">
        <div className="splash-copy">
          <h1 id="splash-title">{brand.name}</h1>
          <button className="splash-enter" type="button" onClick={onEnter}>Open workspace <span aria-hidden="true">↗</span></button>
        </div>
        <HiddenMachine key={cover} onExplore={onExplore} />
      </section>
      <footer className="splash-note">
        <span>Fictional data. No real trades.</span>
        <div className="splash-customize">
          <button className="text-action" type="button" onClick={onAppearance}>Change the mood</button>
        </div>
      </footer>
    </main>
  );
}

export function MoodPanel({ selected, onSelect, onClose }: {
  selected: string;
  onSelect: (id: string) => void;
  onClose: () => void;
}) {
  return (
    <DialogFrame className="flow-dialog cover-dialog" labelledBy="cover-title" onClose={onClose}>
      <header className="settings-header">
        <h2 id="cover-title">Change the mood</h2>
        <button className="icon-button" type="button" aria-label="Close mood choices" onClick={onClose}>×</button>
      </header>
      <div className="cover-choices" role="group" aria-label="Visual styles">
        {covers.styles.map((style) => (
          <button type="button" key={style.id} aria-pressed={selected === style.id} onClick={() => { onSelect(style.id); onClose(); }}>
            <span className="cover-thumbnail" data-cover={style.id} style={coverTokens(style.id)} aria-hidden="true"><span>{brand.name}</span><ClaimFlowSculpture stage="projection" /></span>
            <span className="cover-choice-label"><strong>{style.label}</strong><span aria-hidden="true">{selected === style.id ? "✓" : "↗"}</span></span>
            <small>{style.description}</small>
          </button>
        ))}
      </div>
      <p className="cover-mood-note">One mood, throughout Seeker.</p>
    </DialogFrame>
  );
}
