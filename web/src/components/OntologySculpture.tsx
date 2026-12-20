import preview from "../config/ontology-preview.json";
import { projectNode } from "../graphProjection";

/** Actual named-model excerpt. Colors and positions are decorative, not measurements. */
export function OntologySculpture() {
  const points = new Map(preview.nodes.map((id, index) => [id, projectNode(index, preview.nodes.length, -.45, .3, 1.1)]));
  return (
    <svg className="machine-drawing" viewBox="0 0 800 560" fill="none" aria-hidden="true" focusable="false">
      <g className="machine-traces">{preview.edges.map((edge, index) => {
        const a = points.get(edge.source)!; const b = points.get(edge.target)!;
        return <path key={index} d={`M${a.x} ${a.y}Q${(a.x + b.x) / 2 + 22} ${(a.y + b.y) / 2 - 22} ${b.x} ${b.y}`} />;
      })}</g>
      {preview.nodes.map((id, index) => {
        const p = points.get(id)!;
        return <g key={id} className={index === 0 || index % 5 === 0 ? "machine-hot-node" : "machine-cool-node"}>
          <circle className="machine-halo" cx={p.x} cy={p.y} r={index === 0 ? 30 : 10 * p.scale} />
          <circle cx={p.x} cy={p.y} r={index === 0 ? 5 : 2.5 * p.scale} />
          <circle className="machine-node-ring" cx={p.x} cy={p.y} r={index === 0 ? 14 : 6 * p.scale} />
        </g>;
      })}
    </svg>
  );
}
