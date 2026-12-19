import json
import hashlib
import re
import unittest
from datetime import date, datetime
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
ONTOLOGY = ROOT / "ontology"
MANIFEST_PATH = ROOT / "archives" / "manifests" / "fictional-day-manifest.json"
SCHEMA_PATH = ROOT / "archives" / "manifests" / "archive-manifest.schema.json"
SHA256 = re.compile(r"^sha256:[0-9a-f]{64}$")
RAW_SHA256 = re.compile(r"^[0-9a-f]{64}$")


def _walk_json(value):
    if isinstance(value, dict):
        for key, child in value.items():
            yield key, child
            yield from _walk_json(child)
    elif isinstance(value, list):
        for child in value:
            yield from _walk_json(child)


class ArchitectureDocumentTests(unittest.TestCase):
    def test_major_specs_exist_and_are_substantive(self):
        names = {
            "archive-and-audit.md",
            "cicd-and-operations.md",
            "data-contracts-and-storage.md",
            "frontend.md",
            "governance-and-hosting.md",
            "implementation-plan.md",
            "natural-language-explanations.md",
            "security-and-guardrails.md",
            "simulation-and-prediction.md",
            "testing-and-audits.md",
        }
        architecture_dir = ROOT / "docs" / "architecture"
        self.assertTrue(names.issubset({path.name for path in architecture_dir.glob("*.md")}))
        for name in names:
            text = (architecture_dir / name).read_text(encoding="utf-8")
            self.assertGreater(len(text), 1_000, name)
            self.assertIn("Work in now", text, name)

    def test_adr_template_contains_verification_and_rollback(self):
        text = (ROOT / "docs" / "architecture" / "decisions" / "README.md").read_text(
            encoding="utf-8"
        )
        self.assertIn("Migration and rollback/forward plan", text)
        self.assertIn("Verification and audit controls", text)

    def test_v02_reference_files_remain_present(self):
        for relative in ("market_radar", "config", "README.md", "SOURCE_PLAN.md"):
            self.assertTrue((ROOT / relative).exists(), relative)

    def test_generated_and_secret_paths_are_ignored(self):
        lines = set((ROOT / ".gitignore").read_text(encoding="utf-8").splitlines())
        self.assertIn("archives/generated/", lines)
        self.assertIn("audits/generated/", lines)
        self.assertIn(".env", lines)
        self.assertIn("!.env.example", lines)


class OntologyRepositoryTests(unittest.TestCase):
    def test_ontology_artifacts_exist(self):
        for relative in (
            "market-radar-core.ttl",
            "market-radar-shapes.ttl",
            "market-radar-ui.ttl",
            "market-radar-security-master.ttl",
            "market-radar-truth-surface.ttl",
            "market-radar-intraday.ttl",
            "market-radar-data-products.ttl",
            "market-radar-machine-learning.ttl",
            "market-radar-paper-simulation.ttl",
            "market-radar-regimes.ttl",
            "market-radar-objectives.ttl",
            "examples/fictional-demo.trig",
            "docs/competency-questions.md",
            "docs/regime-modeling.md",
            "docs/taxonomy-registry.md",
        ):
            path = ONTOLOGY / relative
            self.assertTrue(path.is_file(), relative)
            self.assertGreater(path.stat().st_size, 500, relative)

    def test_core_distinguishes_observations_claims_and_predictions(self):
        core = (ONTOLOGY / "market-radar-core.ttl").read_text(encoding="utf-8")
        self.assertIn("mr:Observation owl:disjointWith mr:Claim", core)
        self.assertIn("mr:PredictionClaim", core)
        self.assertIn("mr:Decision", core)
        self.assertIn("mr:OrderIntent", core)

    def test_core_models_natural_language_lineage(self):
        core = (ONTOLOGY / "market-radar-core.ttl").read_text(encoding="utf-8")
        for term in (
            "mr:UserQuestion",
            "mr:QueryInterpretation",
            "mr:QueryTemplate",
            "mr:QueryPlan",
            "mr:StructuredAnswer",
            "mr:Explanation",
            "mr:citesEvidence",
        ):
            self.assertIn(term, core)

    def test_security_master_keeps_company_security_listing_and_symbol_distinct(self):
        security_master = (ONTOLOGY / "market-radar-security-master.ttl").read_text(
            encoding="utf-8"
        )
        for term in (
            "sm:LegalEntity",
            "sm:Company",
            "sm:ShareClass",
            "sm:SecurityMasterEntry",
            "sm:SymbolAssignment",
            "sm:ProviderAssetRecord",
            "sm:AlpacaAssetRecord",
            "sm:ProviderSecurityMasterSnapshot",
            "sm:ClassificationAssertion",
            "sm:RelationshipAssertion",
        ):
            self.assertIn(term, security_master)
        self.assertIn("sm:LegalEntity owl:disjointWith mr:Security", security_master)

    def test_truth_surface_retains_candidates_policy_and_uncertainty(self):
        truth_surface = (ONTOLOGY / "market-radar-truth-surface.ttl").read_text(
            encoding="utf-8"
        )
        for term in (
            "ts:TruthSurfaceSnapshot",
            "ts:ProjectionCell",
            "ts:CandidateClaimSet",
            "ts:ArbitrationDecision",
            "ts:IdentityResolutionDecision",
            "ts:FieldArbitrationDecision",
            "ts:IdentityCluster",
            "ts:ProjectionUncertainty",
            "ts:knowledgeTimeCutoff",
            "ts:governedByPolicy",
            "ts:observedProviderSubject",
            "ts:selectedSecurityMasterEntry",
            "ts:consideredSecurityMasterEntry",
            "ts:resolutionPolicyFingerprint",
            "ts:observationSubjectRewritten",
        ):
            self.assertIn(term, truth_surface)
        shapes = (ONTOLOGY / "market-radar-shapes.ttl").read_text(encoding="utf-8")
        self.assertIn("mrs:IdentityResolutionDecisionShape", shapes)
        self.assertIn("mrs:FieldArbitrationDecisionShape", shapes)
        self.assertIn("mrs:AlpacaAssetRecordShape", shapes)
        self.assertIn('sh:hasValue false', shapes)

    def test_intraday_model_preserves_feed_and_exchange_context(self):
        intraday = (ONTOLOGY / "market-radar-intraday.ttl").read_text(encoding="utf-8")
        for term in (
            "im:MarketDataFeed",
            "im:FeedEntitlement",
            "im:TradingSession",
            "im:exchangeTimestamp",
            "im:providerTimestamp",
            "im:sourceSequence",
            "im:sequenceGapDetected",
            "im:bidPrice",
            "im:askPrice",
        ):
            self.assertIn(term, intraday)

    def test_data_products_separate_ui_and_point_in_time_ml_access_patterns(self):
        products = (ONTOLOGY / "market-radar-data-products.ttl").read_text(
            encoding="utf-8"
        )
        for term in (
            "dp:UiProjectionProduct",
            "dp:MlFeatureProduct",
            "dp:knowledgeTimePreserved",
            "dp:pointInTimeSafe",
            "dp:UiProjectionProfile",
            "dp:MlColumnarProfile",
            "dp:ZstandardCompression",
            "dp:ParquetEncoding",
        ):
            self.assertIn(term, products)

    def test_ml_model_is_pooled_autotuned_lineaged_and_action_isolated(self):
        machine_learning = (ONTOLOGY / "market-radar-machine-learning.ttl").read_text(
            encoding="utf-8"
        )
        for term in (
            "ml:FeatureDefinition",
            "ml:LabelDefinition",
            "ml:TrainingExample",
            "ml:ChronologicalSplit",
            "ml:AutotuningRun",
            "ml:HyperparameterCandidate",
            "ml:ModelCard",
            "ml:PooledModelScope",
            "ml:SecuritySpecificModelGate",
            "ml:PredictionRecord",
            "ml:labelMaturedAt",
            "ml:automaticPromotionPermitted",
            "ml:predictionToActionPermitted",
        ):
            self.assertIn(term, machine_learning)
        self.assertIn("no recommendation", machine_learning)
        config = (ROOT / "config" / "v2-ml-baseline.conf").read_text(
            encoding="utf-8"
        )
        for invariant in (
            "model_scope=pooled",
            "random_shuffle=false",
            "dedicated_security_models_enabled=false",
            "prediction_to_action_permitted=false",
            "broker_routing_permitted=false",
        ):
            self.assertIn(invariant, config)

    def test_local_simulation_is_broker_isolated_cash_only_and_auditable(self):
        simulation = (ONTOLOGY / "market-radar-paper-simulation.ttl").read_text(
            encoding="utf-8"
        )
        shapes = (ONTOLOGY / "market-radar-shapes.ttl").read_text(encoding="utf-8")
        config = (ROOT / "config" / "v2-paper-simulation.conf").read_text(
            encoding="utf-8"
        )
        for term in (
            "ps:SimulatedCashAccount",
            "ps:StrategyDefinition",
            "ps:ProposedTradeAction",
            "ps:SimulationRiskDecision",
            "ps:SimulatedFill",
            "ps:EndOfDayEvaluation",
            "ps:DoNothingBenchmark",
        ):
            self.assertIn(term, simulation)
        self.assertIn("sh:path ps:brokerRoutingPermitted", shapes)
        self.assertIn("sh:hasValue false", shapes)
        for invariant in (
            "allow_margin=false",
            "allow_shorting=false",
            "allow_options=false",
            "broker_routing=false",
        ):
            self.assertIn(invariant, config)

    def test_regime_model_is_orthogonal_configurable_and_point_in_time_safe(self):
        regimes = (ONTOLOGY / "market-radar-regimes.ttl").read_text(encoding="utf-8")
        for term in (
            "rg:SessionSegmentState",
            "rg:TrendRegimeState",
            "rg:VolatilityRegimeState",
            "rg:LiquidityRegimeState",
            "rg:BreadthRegimeState",
            "rg:DrawdownRegimeState",
            "rg:DataSufficiencyState",
            "rg:RegimeStateVector",
            "rg:BoundaryPolicy",
            "rg:PolicyBinding",
            "rg:BehavioralPeerGroup",
            "rg:RegimeLabelDefinition",
            "rg:vectorKnowledgeTime",
        ):
            self.assertIn(term, regimes)
        self.assertIn("neither a prediction nor a recommendation", regimes)

    def test_algorithm_coordination_is_explicit_and_simulation_only(self):
        objectives = (ONTOLOGY / "market-radar-objectives.ttl").read_text(
            encoding="utf-8"
        )
        shapes = (ONTOLOGY / "market-radar-shapes.ttl").read_text(encoding="utf-8")
        for term in (
            "ob:OptimizationObjective",
            "ob:ObjectiveConstraint",
            "ob:Minimize",
            "ob:Maximize",
            "ob:Target",
            "ob:AlgorithmProposal",
            "ob:CoordinationPolicy",
            "ob:ProposalConflict",
            "ob:ParetoSelectionMethod",
            "ob:VetoMethod",
            "ob:CascadeMethod",
        ):
            self.assertIn(term, objectives)
        self.assertIn("sh:path ob:externalRoutingPermitted", shapes)
        self.assertIn("sh:hasValue false", shapes)
        self.assertNotIn("LiveExecutionMode", objectives)

    def test_every_taxonomy_is_a_versioned_skos_scheme(self):
        taxonomies = sorted((ONTOLOGY / "taxonomies").glob("*.ttl"))
        self.assertGreaterEqual(len(taxonomies), 7)
        for taxonomy in taxonomies:
            text = taxonomy.read_text(encoding="utf-8")
            self.assertIn("skos:ConceptScheme", text, taxonomy.name)
            self.assertIn("owl:versionInfo", text, taxonomy.name)
            self.assertIn("dcterms:source", text, taxonomy.name)

    def test_security_controls_are_ontologized(self):
        core = (ONTOLOGY / "market-radar-core.ttl").read_text(encoding="utf-8")
        for term in (
            "mr:SecurityControl",
            "mr:Guardrail",
            "mr:PromotionGate",
            "mr:ControlEvaluation",
            "mr:blocksPromotion",
        ):
            self.assertIn(term, core)
        policy = (ROOT / "audits" / "policies" / "security-controls.md").read_text(
            encoding="utf-8"
        )
        self.assertIn("MR-SEC-012", policy)
        self.assertIn("Only Alpaca paper can ever be reached", policy)

    def test_query_plan_shape_forces_read_only(self):
        shapes = (ONTOLOGY / "market-radar-shapes.ttl").read_text(encoding="utf-8")
        match = re.search(
            r"mrs:QueryPlanShape(?P<body>.*?)(?=\nmrs:QueryExecutionActivityShape)",
            shapes,
            re.DOTALL,
        )
        self.assertIsNotNone(match)
        self.assertIn("sh:path mr:isReadOnly", match.group("body"))
        self.assertIn("sh:hasValue true", match.group("body"))

    def test_demo_is_explicitly_fictional(self):
        demo = (ONTOLOGY / "examples" / "fictional-demo.trig").read_text(encoding="utf-8")
        self.assertIn("Every organization, event, source", demo)
        self.assertGreaterEqual(demo.count("mr:isFictional true"), 20)
        self.assertNotIn("example.com/market-radar/demo", demo)

    def test_demo_network_endpoints_cannot_resolve(self):
        demo = (ONTOLOGY / "examples" / "fictional-demo.trig").read_text(encoding="utf-8")
        endpoints = re.findall(r'mr:endpointTemplate "([^"]+)"', demo)
        self.assertGreaterEqual(len(endpoints), 3)
        self.assertTrue(all(".example.invalid/" in endpoint for endpoint in endpoints))

    def test_no_live_execution_mode_is_defined(self):
        paths = [
            ONTOLOGY / "market-radar-core.ttl",
            ONTOLOGY / "market-radar-shapes.ttl",
            ONTOLOGY / "examples" / "fictional-demo.trig",
        ]
        combined = "\n".join(path.read_text(encoding="utf-8") for path in paths)
        for forbidden in ("LiveExecutionMode", "LiveOrder", "live-order"):
            self.assertNotIn(forbidden, combined)
        self.assertIn("PaperExecutionMode", combined)

    def test_all_queries_are_read_only_selects(self):
        forbidden = re.compile(
            r"\b(INSERT|DELETE|LOAD|CLEAR|DROP|CREATE|MOVE|COPY|ADD|SERVICE)\b",
            re.IGNORECASE,
        )
        queries = sorted((ONTOLOGY / "queries").glob("*.rq"))
        self.assertGreaterEqual(len(queries), 13)
        for query in queries:
            text = query.read_text(encoding="utf-8")
            self.assertRegex(text.upper(), r"\bSELECT\b", query.name)
            self.assertIsNone(forbidden.search(text), query.name)

    def test_competency_document_maps_every_query(self):
        questions = (ONTOLOGY / "docs" / "competency-questions.md").read_text(
            encoding="utf-8"
        )
        for query in (ONTOLOGY / "queries").glob("*.rq"):
            self.assertIn(f"`{query.name}`", questions, query.name)

    def test_competency_ids_are_unique(self):
        questions = (ONTOLOGY / "docs" / "competency-questions.md").read_text(
            encoding="utf-8"
        )
        identifiers = re.findall(r"\*\*(CQ-[A-Z]+-[0-9]{3})", questions)
        self.assertGreater(len(identifiers), 50)
        self.assertEqual(len(identifiers), len(set(identifiers)))


class ArchiveManifestTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
        cls.schema = json.loads(SCHEMA_PATH.read_text(encoding="utf-8"))

    def test_schema_and_example_are_valid_json_objects(self):
        self.assertIsInstance(self.schema, dict)
        self.assertIsInstance(self.manifest, dict)
        self.assertEqual(self.schema["$schema"], "https://json-schema.org/draft/2020-12/schema")

    def test_manifest_contains_every_schema_required_field(self):
        self.assertEqual(set(self.schema["required"]) - set(self.manifest), set())

    def test_manifest_id_and_fingerprints_are_sha256(self):
        self.assertRegex(self.manifest["manifest_id"], SHA256)
        self.assertGreaterEqual(len(self.manifest["fingerprints"]), 4)
        for fingerprint in self.manifest["fingerprints"].values():
            self.assertRegex(fingerprint, SHA256)

    def test_object_hashes_and_counts_are_consistent(self):
        objects = self.manifest["objects"]
        self.assertTrue(objects)
        self.assertEqual(sum(item["record_count"] for item in objects), self.manifest["record_count"])
        for item in objects:
            self.assertRegex(item["sha256"], RAW_SHA256)
            self.assertGreaterEqual(item["byte_length"], 0)
            self.assertRegex(item["uri"], r"^(file|s3)://")

    def test_partition_and_time_coverage_are_utc(self):
        partition_date = date.fromisoformat(self.manifest["partition"]["knowledge_date_utc"])
        self.assertEqual(partition_date.isoformat(), "2026-12-16")
        for key, value in self.manifest["time_coverage"].items():
            if value is None:
                continue
            self.assertTrue(value.endswith("Z"), key)
            parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
            self.assertIsNotNone(parsed.tzinfo, key)

    def test_knowledge_partition_matches_first_seen_dates(self):
        expected = self.manifest["partition"]["knowledge_date_utc"]
        coverage = self.manifest["time_coverage"]
        self.assertTrue(coverage["first_seen_min_utc"].startswith(expected))
        self.assertTrue(coverage["first_seen_max_utc"].startswith(expected))

    def test_ordering_contract_is_exact(self):
        self.assertEqual(
            self.manifest["ordering"],
            ["first_seen_at_utc", "source_sequence_or_zero", "canonical_event_id"],
        )

    def test_public_fixture_policy_is_explicit(self):
        policy = self.manifest["policy"]
        self.assertIs(policy["fictional"], True)
        self.assertEqual(policy["confidentiality"], "public")
        self.assertEqual(policy["redistribution"], "allowed")

    def test_manifest_contains_no_secret_shaped_keys(self):
        forbidden = re.compile(
            r"(^|_)(password|secret_value|access_key|private_key|authorization|bearer|session_token)($|_)",
            re.IGNORECASE,
        )
        offenders = [key for key, _ in _walk_json(self.manifest) if forbidden.search(key)]
        self.assertEqual(offenders, [])

    def test_quality_counts_are_nonnegative_integers(self):
        for key, value in self.manifest["quality_counts"].items():
            self.assertIsInstance(value, int, key)
            self.assertGreaterEqual(value, 0, key)


class SemanticAuditBaselineTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.path = ROOT / "audits" / "baselines" / "fictional-demo-semantic-baseline.json"
        cls.baseline = json.loads(cls.path.read_text(encoding="utf-8"))

    def test_baseline_is_explicitly_fictional_and_conformant(self):
        self.assertIs(self.baseline["fictional"], True)
        self.assertIs(self.baseline["shacl_conforms"], True)
        self.assertTrue(self.baseline["limitations"])

    def test_baseline_artifact_hashes_match(self):
        for relative, expected in self.baseline["artifact_sha256"].items():
            actual = hashlib.sha256((ROOT / relative).read_bytes()).hexdigest()
            self.assertEqual(actual, expected, relative)

    def test_baseline_covers_every_query(self):
        expected = {path.name for path in (ONTOLOGY / "queries").glob("*.rq")}
        counts = self.baseline["query_row_counts"]
        self.assertEqual(set(counts), expected)
        self.assertTrue(all(isinstance(value, int) and value > 0 for value in counts.values()))


if __name__ == "__main__":
    unittest.main()
