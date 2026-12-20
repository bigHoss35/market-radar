"""Export a bounded, read-only UI projection of named OWL/SKOS terms.

Run with the existing pinned pyshacl tool environment. No imports are fetched,
no reasoner runs, and domain/range links are explicitly schema relationships,
never claims about real companies. Blank-node expressions remain in source.
"""
import hashlib
import json
from pathlib import Path
import sys

from rdflib import Graph, URIRef
from rdflib.namespace import OWL, RDF, RDFS, SKOS

ROOT = Path(__file__).resolve().parents[1]
DESTINATION = ROOT / "web/src/config/ontology-map.json"
PREVIEW = ROOT / "web/src/config/ontology-preview.json"


def build():
    files = sorted([
        path for path in (ROOT / "ontology").glob("*.ttl")
        if path.name not in {"market-radar-shapes.ttl", "market-radar-ui.ttl"}
    ] + list((ROOT / "ontology/taxonomies").glob("*.ttl")))
    merged = Graph()
    provenance = {}
    sources = []
    for path in files:
        relative = path.relative_to(ROOT).as_posix()
        graph = Graph().parse(path, format="turtle")
        sources.append({"path": relative, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()})
        for subject, predicate, obj in graph:
            if isinstance(subject, URIRef):
                provenance.setdefault(str(subject), set()).add(relative)
            merged.add((subject, predicate, obj))

    def label(term):
        values = sorted(str(value) for predicate in (RDFS.label, SKOS.prefLabel) for value in merged.objects(term, predicate))
        return values[0] if values else str(term).rsplit("#", 1)[-1].rsplit("/", 1)[-1]

    nodes = {}
    for kind, iri in (("class", OWL.Class), ("concept", SKOS.Concept)):
        for term in merged.subjects(RDF.type, iri):
            if not isinstance(term, URIRef):
                continue
            definitions = sorted({str(value) for predicate in (SKOS.definition, RDFS.comment) for value in merged.objects(term, predicate)})
            nodes[str(term)] = {
                "id": str(term), "label": label(term), "kind": kind,
                "definition": " ".join(definitions), "sources": sorted(provenance.get(str(term), []))
            }

    edges = []
    omitted = 0
    for predicate, edge_label, kind in ((RDFS.subClassOf, "is a kind of", "subclass"), (SKOS.broader, "is narrower than", "taxonomy")):
        for source, target in merged.subject_objects(predicate):
            if str(source) in nodes and str(target) in nodes:
                edges.append({"source": str(source), "target": str(target), "predicate": str(predicate), "label": edge_label, "kind": kind, "sources": sorted(provenance.get(str(source), []))})
            else:
                omitted += 1
    for prop in sorted(set(merged.subjects(RDF.type, OWL.ObjectProperty)), key=str):
        for source in merged.objects(prop, RDFS.domain):
            for target in merged.objects(prop, RDFS.range):
                if str(source) not in nodes or str(target) not in nodes:
                    omitted += 1
                    continue
                edges.append({"source": str(source), "target": str(target), "predicate": str(prop), "label": label(prop), "kind": "domain-range", "sources": sorted(provenance.get(str(prop), []))})
    edges.sort(key=lambda edge: (edge["source"], edge["predicate"], edge["target"]))
    return {
        "version": "1.0.0", "scope": "named-owl-classes-and-skos-concepts",
        "defaultNode": "https://example.org/market-radar/security-master#Company",
        "maxNeighbors": 10, "omittedLinks": omitted,
        "sources": sources, "nodes": sorted(nodes.values(), key=lambda node: node["id"]), "edges": edges
    }


def preview(model):
    core = "https://example.org/market-radar/core#"
    seeds = [core + name for name in ("DomainEntity", "Issuer", "Security", "Listing", "Source", "Claim", "Observation", "ConfigurationSnapshot")]
    known = {node["id"] for node in model["nodes"]}
    selected = [seed for seed in seeds if seed in known]
    for seed in list(selected):
        neighbors = sorted({edge[side] for edge in model["edges"] if seed in (edge["source"], edge["target"]) for side in ("source", "target")})
        for neighbor in neighbors[:5]:
            if neighbor not in selected and len(selected) < 42:
                selected.append(neighbor)
    return {"nodes": selected, "edges": [{"source": edge["source"], "target": edge["target"]} for edge in model["edges"] if edge["source"] in selected and edge["target"] in selected]}


if __name__ == "__main__":
    result = build()
    if "--check" in sys.argv:
        if json.loads(DESTINATION.read_text()) != result:
            raise SystemExit("Ontology map is stale; regenerate its checked-in projection.")
        if json.loads(PREVIEW.read_text()) != preview(result):
            raise SystemExit("Ontology welcome preview is stale.")
        print(f"Ontology map verified: {len(result['nodes'])} terms, {len(result['edges'])} links.")
    else:
        print(json.dumps(preview(result) if "--preview" in sys.argv else result, indent=2, ensure_ascii=False))
