import model from "./config/ontology-map.json";

export type OntologyNode = typeof model.nodes[number];
export type OntologyEdge = typeof model.edges[number];
export { model as ontologyModel };
export const ontologyNodes = new Map(model.nodes.map((node) => [node.id, node]));
const adjacency = new Map<string, OntologyEdge[]>();
for (const edge of model.edges) {
  for (const id of new Set([edge.source, edge.target])) {
    const edges = adjacency.get(id) ?? [];
    edges.push(edge);
    adjacency.set(id, edges);
  }
}

export function neighborhood(id: string, limit = model.maxNeighbors) {
  const selected = ontologyNodes.get(id) ?? ontologyNodes.get(model.defaultNode)!;
  const links = adjacency.get(selected.id) ?? [];
  const neighborIds = [...new Set(links.flatMap((edge) => [edge.source, edge.target]))].filter((other) => other !== selected.id);
  const shownIds = new Set([selected.id, ...neighborIds.slice(0, Math.max(0, Math.min(50, limit)))]);
  return {
    selected,
    nodes: [selected, ...neighborIds.filter((other) => shownIds.has(other)).map((other) => ontologyNodes.get(other)!)],
    edges: links.filter((edge) => shownIds.has(edge.source) && shownIds.has(edge.target)),
    remaining: Math.max(0, neighborIds.length - shownIds.size + 1)
  };
}

export { projectNode } from "./graphProjection";
