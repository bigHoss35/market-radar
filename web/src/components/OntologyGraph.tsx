import { useEffect, useRef, useState, type PointerEvent } from "react";
import { neighborhood, ontologyModel, ontologyNodes, projectNode } from "../ontologyGraph";
import { evidenceSteps, type EvidenceDestination } from "../evidencePath";
import "../ontology-graph.css";

export function OntologyGraph({ onInspect }: { onInspect?: (destination: EvidenceDestination) => void }) {
  const [selected, setSelected] = useState(ontologyModel.defaultNode);
  const [trail, setTrail] = useState<string[]>([]);
  const [limit, setLimit] = useState(ontologyModel.maxNeighbors);
  const [query, setQuery] = useState("");
  const [identity, setIdentity] = useState(false);
  const [connections, setConnections] = useState(false);
  const [help, setHelp] = useState(false);
  const [stepIndex, setStepIndex] = useState<number | null>(null);
  const [stepDetail, setStepDetail] = useState(false);
  const [definitionOpen, setDefinitionOpen] = useState(false);
  const stepHeading = useRef<HTMLHeadingElement>(null);
  const guide = stepIndex === null ? null : evidenceSteps[stepIndex]!;
  const context = evidenceSteps.find((step) => step.node === selected);
  const [view, setView] = useState({ yaw: -.35, pitch: .15, zoom: 1 });
  const drag = useRef<{ x: number; y: number; pointer: number } | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const priorSelection = useRef(selected);
  const priorStep = useRef(stepIndex);
  useEffect(() => {
    if (stepIndex === null && (selected !== priorSelection.current || priorStep.current !== null)) heading.current?.focus();
    priorSelection.current = selected;
    priorStep.current = stepIndex;
  }, [selected, stepIndex]);
  useEffect(() => {
    if (stepIndex !== null) {
      stepHeading.current?.focus({ preventScroll: true });
      stepHeading.current?.scrollIntoView({ block: "nearest", behavior: "instant" });
    }
  }, [stepIndex]);
  const graph = neighborhood(selected, limit);
  const points = new Map(graph.nodes.map((node, index) => [node.id, projectNode(index, graph.nodes.length, view.yaw, view.pitch, view.zoom)]));
  const results = query.trim() ? ontologyModel.nodes.filter((node) => `${node.label} ${node.id}`.toLowerCase().includes(query.trim().toLowerCase())).slice(0, 8) : [];

  function choose(id: string, back = false, guided = false) {
    if (!guided) setStepIndex(null);
    setQuery("");
    if (!ontologyNodes.has(id) || id === selected) return;
    if (!back) setTrail((prior) => [...prior.slice(-49), selected]);
    setSelected(id); setLimit(ontologyModel.maxNeighbors); setQuery(""); setIdentity(false); setConnections(false);
  }
  function follow(index: number) {
    choose(evidenceSteps[index]!.node, false, true);
    setStepIndex(index); setStepDetail(false); setDefinitionOpen(false); setIdentity(false); setConnections(false); setHelp(false);
  }
  function pointerMove(event: PointerEvent<HTMLDivElement>) {
    if (!drag.current || event.pointerId !== drag.current.pointer) return;
    const dx = event.clientX - drag.current.x; const dy = event.clientY - drag.current.y;
    drag.current = { x: event.clientX, y: event.clientY, pointer: event.pointerId };
    setView((prior) => ({ ...prior, yaw: prior.yaw + dx * .008, pitch: Math.max(-1.4, Math.min(1.4, prior.pitch + dy * .008)) }));
  }
  return (
    <section className="ontology-explorer" aria-labelledby="ontology-title">
      <header className="ontology-heading">
        <div><h2 id="ontology-title">Under the surface</h2><p>Model definitions—not live company records.</p></div>
        <div className="ontology-heading-actions">
          <button className="text-action" type="button" onClick={() => guide ? setStepIndex(null) : follow(0)}>{guide ? "Explore freely" : "Follow the evidence →"}</button>
          <button className="text-action" type="button" onClick={() => setHelp(!help)} aria-expanded={help}>How to read this</button>
        </div>
      </header>
      {help && <div className="ontology-help">
        <p>Each node is a named OWL class or a SKOS category from this repository. Choose one to follow its connections.</p>
        <p>Solid links show a property’s declared domain and range—not an assertion that two individual companies are related. Dashed links show a kind-of or taxonomy relationship. Arrowheads show direction.</p>
        <p>This map does not run a reasoner. Anonymous expressions and links outside the exported terms stay in the OWL source ({ontologyModel.omittedLinks} links omitted). Layout distance has no business meaning.</p>
      </div>}
      {!guide && <div className="ontology-search">
        <label htmlFor="ontology-search">Find a concept</label>
        <input id="ontology-search" type="search" placeholder="Company, stock, observation…" value={query} onChange={(event) => setQuery(event.target.value)} />
        {query.trim() && <div className="ontology-results" aria-label="Matching concepts">
          {results.length ? results.map((node) => <button type="button" key={node.id} onClick={() => choose(node.id)}>{node.label}<small>{node.kind === "class" ? "Type" : "Category"}</small></button>) : <p>No matching concept.</p>}
        </div>}
      </div>}
      <div className="ontology-layout">
        <div>
          <div className="ontology-stage" aria-label="Rotatable three-dimensional ontology view"
            onPointerDown={(event) => {
              if (event.button !== 0 || (event.target as Element).closest("button")) return;
              drag.current = { x: event.clientX, y: event.clientY, pointer: event.pointerId };
              event.currentTarget.setPointerCapture(event.pointerId);
            }} onPointerMove={pointerMove} onPointerUp={() => { drag.current = null; }} onPointerCancel={() => { drag.current = null; }} onLostPointerCapture={() => { drag.current = null; }}>
            <svg viewBox="0 0 800 560" aria-hidden="true" className="ontology-edges">
              <defs><marker id="ontology-arrow" viewBox="0 0 10 10" refX="20" refY="5" markerWidth="6" markerHeight="6" orient="auto"><path d="M0 1L9 5L0 9" fill="none" stroke="currentColor" /></marker></defs>
              {graph.edges.map((edge, index) => {
                const a = points.get(edge.source)!; const b = points.get(edge.target)!;
                return <path key={`${edge.source}-${edge.predicate}-${edge.target}`} className={edge.kind === "domain-range" ? "" : "is-taxonomy"} markerEnd="url(#ontology-arrow)" d={`M${a.x} ${a.y}Q${(a.x + b.x) / 2 + (index % 3 - 1) * 16} ${(a.y + b.y) / 2 + (index % 3 - 1) * 16} ${b.x} ${b.y}`} />;
              })}
            </svg>
            {graph.nodes.map((node) => {
              const p = points.get(node.id)!;
              return <button className="ontology-node" key={node.id} type="button" aria-label={`Explore ${node.label}`} aria-pressed={node.id === selected}
                style={{ left: `${p.x / 8}%`, top: `${p.y / 5.6}%`, zIndex: Math.round(p.depth + 250) }} onClick={() => choose(node.id)}>
                <span className="ontology-dot" aria-hidden="true" style={{ transform: `scale(${p.scale})` }} /><span>{node.label}</span>
              </button>;
            })}
          </div>
          <div className="ontology-controls" aria-label="Graph view controls">
            <span>Drag to turn.</span>
            <button type="button" aria-label="Rotate left" onClick={() => setView({ ...view, yaw: view.yaw - .3 })}>↶</button>
            <button type="button" aria-label="Rotate right" onClick={() => setView({ ...view, yaw: view.yaw + .3 })}>↷</button>
            <button type="button" aria-label="Tilt up" onClick={() => setView({ ...view, pitch: Math.max(-1.4, view.pitch - .2) })}>↑</button>
            <button type="button" aria-label="Tilt down" onClick={() => setView({ ...view, pitch: Math.min(1.4, view.pitch + .2) })}>↓</button>
            <button type="button" aria-label="Zoom out" disabled={view.zoom <= .65} onClick={() => setView({ ...view, zoom: Math.max(.65, view.zoom - .15) })}>−</button>
            <button type="button" aria-label="Zoom in" disabled={view.zoom >= 1.25} onClick={() => setView({ ...view, zoom: Math.min(1.25, view.zoom + .15) })}>+</button>
            <button type="button" onClick={() => setView({ yaw: -.35, pitch: .15, zoom: 1 })}>Reset view</button>
          </div>
        </div>
        <section className="ontology-inspector" aria-label="Selected concept">
          {guide && <section className="evidence-path" aria-label="Follow the evidence">
            <span className="ontology-kind">{String(stepIndex! + 1).padStart(2, "0")} / {String(evidenceSteps.length).padStart(2, "0")} · How the pieces fit</span>
            <h3 ref={stepHeading} tabIndex={-1}>{guide.title}</h3>
            <p>{guide.description}</p>
            <button className="text-action" type="button" aria-expanded={stepDetail} onClick={() => setStepDetail(!stepDetail)}>A little deeper</button>
            {stepDetail && <p className="evidence-path-detail">{guide.detail}</p>}
            {onInspect && <button className="thread-action" type="button" onClick={() => onInspect(guide.destination)}>{guide.action}<span aria-hidden="true">↗</span></button>}
            <nav className="evidence-path-navigation" aria-label="Evidence path steps">
              <button type="button" disabled={stepIndex === 0} onClick={() => follow(stepIndex! - 1)}>← Previous</button>
              {stepIndex! < evidenceSteps.length - 1
                ? <button type="button" onClick={() => follow(stepIndex! + 1)}>Continue →</button>
                : <button type="button" onClick={() => setStepIndex(null)}>Explore freely →</button>}
            </nav>
          </section>}
          {guide && <button className="text-action" type="button" aria-expanded={definitionOpen} onClick={() => setDefinitionOpen(!definitionOpen)}>Inspect this definition</button>}
          {(!guide || definitionOpen) && <>
          {!guide && trail.length > 0 && <button className="text-action" type="button" onClick={() => { const previous = trail[trail.length - 1]!; setTrail(trail.slice(0, -1)); choose(previous, true); }}>← {ontologyNodes.get(trail[trail.length - 1]!)!.label}</button>}
          <div aria-live="polite"><span className="ontology-kind">{graph.selected.kind === "class" ? "Type of thing" : "Category"}</span><h3 ref={heading} tabIndex={-1}>{graph.selected.label}</h3></div>
          {graph.selected.definition && <p>{graph.selected.definition}</p>}
          {!guide && context && onInspect && <button className="text-action ontology-context-link" type="button" onClick={() => onInspect(context.destination)}>{context.action} ↗</button>}
          <button className="text-action" type="button" onClick={() => setIdentity(!identity)} aria-expanded={identity}>Identity & source</button>
          {identity && <div className="ontology-identity"><dl><dt>Stable IRI</dt><dd>{graph.selected.id}</dd><dt>Definition</dt><dd>{graph.selected.kind === "class" ? "OWL class" : "SKOS concept"}</dd></dl>
            {graph.selected.sources.map((source) => <div key={source}><a href={`https://github.com/bigHoss35/market-radar/blob/main/${source}`} target="_blank" rel="noreferrer">{source}</a><small>Snapshot SHA-256</small><code>{ontologyModel.sources.find((item) => item.path === source)?.sha256}</code></div>)}
          </div>}
          <button className="text-action ontology-connections-toggle" type="button" onClick={() => setConnections(!connections)} aria-expanded={connections}>Follow a connection</button>
          {connections && <div className="ontology-relations">
            {graph.edges.map((edge) => {
              const outgoing = edge.source === selected;
              const other = ontologyNodes.get(outgoing ? edge.target : edge.source)!;
              return <button type="button" key={`${edge.source}-${edge.predicate}-${edge.target}`} onClick={() => choose(other.id)}>
                <small>{outgoing ? "→" : "←"} {edge.label}{edge.kind === "domain-range" ? " · domain → range" : ""}</small><span>{other.label} <span aria-hidden="true">↗</span></span>
              </button>;
            })}
            {!graph.edges.length && <p>No named links in this projection.</p>}
          </div>}
          {graph.remaining > 0 && limit < 50 && <button className="text-action" type="button" onClick={() => setLimit(Math.min(50, limit + ontologyModel.maxNeighbors))}>Reveal more connections ({graph.remaining})</button>}
          {graph.remaining > 0 && limit >= 50 && <p className="ontology-limit">View capped at 50 neighbors. Search for another concept to continue.</p>}
          </>}
        </section>
      </div>
    </section>
  );
}
