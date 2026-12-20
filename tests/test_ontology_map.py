"""Standard-library contracts for the checked-in named-model UI projection."""
import hashlib
import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]


class OntologyMapTests(unittest.TestCase):
    def setUp(self):
        self.model = json.loads((ROOT / "web/src/config/ontology-map.json").read_text())

    def test_sources_are_current_and_only_local_ontology_files(self):
        for source in self.model["sources"]:
            path = ROOT / source["path"]
            self.assertTrue(path.resolve().is_relative_to(ROOT / "ontology"))
            self.assertEqual(path.suffix, ".ttl")
            self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), source["sha256"])

    def test_graph_is_closed_unique_named_and_schema_only(self):
        nodes = {node["id"] for node in self.model["nodes"]}
        self.assertEqual(len(nodes), len(self.model["nodes"]))
        self.assertIn(self.model["defaultNode"], nodes)
        self.assertEqual(self.model["scope"], "named-owl-classes-and-skos-concepts")
        self.assertGreater(self.model["omittedLinks"], 0)
        links = set()
        for node in self.model["nodes"]:
            self.assertTrue(node["id"].startswith("https://"))
            self.assertIn(node["kind"], ("class", "concept"))
            self.assertTrue(node["sources"])
        for edge in self.model["edges"]:
            self.assertIn(edge["source"], nodes)
            self.assertIn(edge["target"], nodes)
            self.assertIn(edge["kind"], ("domain-range", "subclass", "taxonomy"))
            key = (edge["source"], edge["predicate"], edge["target"])
            self.assertNotIn(key, links)
            links.add(key)

    def test_welcome_preview_is_an_actual_bounded_excerpt(self):
        preview = json.loads((ROOT / "web/src/config/ontology-preview.json").read_text())
        self.assertLessEqual(len(preview["nodes"]), 42)
        nodes = {node["id"] for node in self.model["nodes"]}
        links = {(edge["source"], edge["target"]) for edge in self.model["edges"]}
        self.assertTrue(set(preview["nodes"]).issubset(nodes))
        for edge in preview["edges"]:
            self.assertIn((edge["source"], edge["target"]), links)
