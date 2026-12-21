import { useEffect, useRef, type ReactNode } from "react";
import exploration from "../config/exploration.json";
import { EmbeddedPanelContext } from "./DialogFrame";
import { OntologySculpture } from "./OntologySculpture";

export function Exploration({ path, go, children }: {
  path: string;
  go: (path: string) => void;
  children: ReactNode;
}) {
  const index = exploration.layers.findIndex((layer) => layer.id === path.split("/")[1]);
  const layer = exploration.layers[index]!;
  const next = exploration.layers[index + 1];
  const previous = exploration.layers[index - 1];
  const detail = path.split("/")[2];
  const root = `explore/${layer.id}`;
  const back = detail === "connection" || detail === "intake" || detail === "map" ? `${root}/open` : root;
  const stage = useRef<HTMLDivElement>(null);

  useEffect(() => {
    stage.current?.focus();
    window.scrollTo({ top: 0, behavior: "instant" });
  }, [path]);

  return (
    <main id="main-content" className="exploration">
      <nav className="exploration-trail" aria-label="Your path">
        {detail ? (
          <button type="button" onClick={() => go(back)}>← Back to {layer.label.toLowerCase()}</button>
        ) : (
          <button type="button" onClick={() => go("stocks")}>← Stocks</button>
        )}
        <span aria-current="page">Explore / {layer.label}</span>
      </nav>
      <div ref={stage} tabIndex={-1} className="exploration-stage">
        {detail ? (
          <EmbeddedPanelContext value={true}>
            <h1 className="sr-only">Explore {layer.label.toLowerCase()}</h1>
            {children}
          </EmbeddedPanelContext>
        ) : (
          <section className="exploration-layer" aria-labelledby="layer-title">
            <div className="layer-aperture" aria-hidden="true"><OntologySculpture /></div>
            <span className="layer-number" aria-label={`Layer ${index + 1} of ${exploration.layers.length}`}>{String(index + 1).padStart(2, "0")} <span>/ {String(exploration.layers.length).padStart(2, "0")}</span></span>
            <h1 id="layer-title">{layer.title}</h1>
            <p>{layer.description}</p>
            <button className="thread-action" type="button" onClick={() => go(`${root}/open`)}>{layer.action}<span aria-hidden="true">↗</span></button>
            <nav className="layer-navigation" aria-label="Explore layers">
              {previous ? <button type="button" onClick={() => go(`explore/${previous.id}`)}>← {previous.label}</button> : <span />}
              {next ? <button type="button" onClick={() => go(`explore/${next.id}`)}>Next: {next.label} →</button> : <span>End of the thread</span>}
            </nav>
          </section>
        )}
      </div>
    </main>
  );
}
