import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


class RustWorkspaceContractTests(unittest.TestCase):
    def test_workspace_contains_expected_dependency_free_crates(self):
        cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        for crate in ("domain", "ontology", "archive", "cdc", "config", "connectors", "intake", "fusion", "replay", "secrets", "simulation", "api"):
            self.assertIn(f'"crates/{crate}"', cargo)
        lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
        self.assertNotIn("source =", lock)
        package_names = re.findall(r'^name = "([^"]+)"$', lock, re.MULTILINE)
        self.assertTrue(package_names)
        self.assertTrue(all(name.startswith("market-radar-") for name in package_names))

    def test_toolchain_and_safety_lints_are_pinned(self):
        toolchain = (ROOT / "rust-toolchain.toml").read_text(encoding="utf-8")
        workspace = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        self.assertIn('channel = "1.100.1"', toolchain)
        self.assertIn('unsafe_code = "forbid"', workspace)
        self.assertIn('all = "deny"', workspace)

    def test_fictional_inputs_are_non_resolving_and_labeled(self):
        fixtures = sorted((ROOT / "archives" / "fixtures" / "fictional-day").glob("*.mrf"))
        self.assertGreaterEqual(len(fixtures), 3)
        for fixture in fixtures:
            text = fixture.read_text(encoding="utf-8")
            self.assertIn("fictional=true", text, fixture.name)
            urls = re.findall(r"https://[^\s|]+", text)
            self.assertTrue(urls, fixture.name)
            self.assertTrue(all(".example.invalid/" in url for url in urls), fixture.name)

    def test_full_day_lab_is_seeded_bounded_and_fictional(self):
        scenario = (ROOT / "archives" / "fixtures" / "fictional-stream" / "intraday-session.mrscenario").read_text(encoding="utf-8")
        state_config = (ROOT / "config" / "v2-market-states.conf").read_text(encoding="utf-8")
        strategy_config = (ROOT / "config" / "v2-strategy-lab.conf").read_text(encoding="utf-8")
        self.assertIn("MARKET-RADAR-FICTIONAL-SESSION/1", scenario)
        self.assertIn("fictional=true", scenario)
        self.assertIn(".example.invalid/", scenario)
        self.assertIn("points=27", scenario)
        self.assertRegex(scenario, r"seed=\d+")
        self.assertEqual(scenario.count("\ninstrument="), 4)
        for boundary in ("bull_return_basis_points", "bear_return_basis_points", "downward_slide_steps", "allowed_transitions"):
            self.assertIn(boundary, state_config)
        for role in ("momentum_entry_basis_points", "mean_reversion_entry_basis_points", "volatility_veto_basis_points"):
            self.assertIn(role, strategy_config)

    def test_v2_has_no_broker_or_order_execution_capability(self):
        source = "\n".join(
            path.read_text(encoding="utf-8")
            for path in sorted((ROOT / "crates").glob("**/*.rs"))
        ).lower()
        for forbidden in ("submit_order", "broker adapter", "live order", "/v2/orders"):
            self.assertNotIn(forbidden, source)
        self.assertIn(r'\"orders_created\":0', source)

    def test_quality_and_transition_controls_are_explicit(self):
        intake = (ROOT / "crates" / "intake" / "src" / "lib.rs").read_text(encoding="utf-8")
        ontology = (ROOT / "crates" / "ontology" / "src" / "lib.rs").read_text(encoding="utf-8")
        for control in ("MR-DATA-001", "MR-DATA-002", "MR-SEC-INPUT-001", "MR-SEM-INGEST-000"):
            self.assertIn(control, intake)
        for control in ("MR-SEM-STATE-001", "MR-SEM-STATE-007"):
            self.assertIn(control, ontology)

    def test_provider_adapters_preserve_claim_and_time_boundaries(self):
        connectors = (ROOT / "crates" / "connectors" / "src" / "lib.rs").read_text(
            encoding="utf-8"
        )
        for contract in (
            "trait SecurityMasterAdapter",
            "unverified-provider-claim",
            "provider_timestamp_raw",
            "received_at_utc",
            "raw_frame_sha256",
            "LiveMarketSupervisor",
            "write_gap_marker",
            "store_raw_with_media_type",
            "ChangeEnvelope::new_external",
            "orders_permitted",
        ):
            self.assertIn(contract, connectors if contract != "orders_permitted" else (ROOT / "crates" / "api" / "src" / "lib.rs").read_text(encoding="utf-8"))
        config = (ROOT / "config" / "v2-security-master.conf").read_text(
            encoding="utf-8"
        )
        self.assertIn(
            "sec.source_url=https://www.sec.gov/files/company_tickers_exchange.json",
            config,
        )
        self.assertIn(
            "alpaca.source_url=https://paper-api.alpaca.markets/v2/assets?status=active&asset_class=us_equity",
            config,
        )
        self.assertIn("scripts/fetch-alpaca-assets.py", (ROOT / "crates" / "api" / "src" / "lib.rs").read_text(encoding="utf-8"))
        identity_policy = (
            ROOT / "config" / "v2-identity-resolution.conf"
        ).read_text(encoding="utf-8")
        for boundary in (
            "symbol_match=exact-case-sensitive",
            "identity_join=exact-symbol-and-normalized-venue",
            "knowledge_time_rule=snapshot-received-at-or-before-cutoff",
            "conflict_action=retain-all-claims-and-project-by-policy",
            "ambiguity_action=retain-provider-subject",
            "unmatched_action=retain-provider-subject",
        ):
            self.assertIn(boundary, identity_policy)
        self.assertIn("IdentityResolutionPolicy", connectors)
        self.assertIn("observation_subject_rewritten", connectors)
        self.assertIn("resolve_symbol_across_snapshots", connectors)

    def test_daily_ingestion_is_identity_first_and_cannot_execute(self):
        config = (ROOT / "config" / "v2-daily-ingestion.conf").read_text(
            encoding="utf-8"
        )
        for boundary in (
            "identity_provider=alpaca-paper-assets",
            "require_identity_before_recording=true",
            "require_all_symbols=true",
            "automatic_materialization_after_seal=true",
            "automatic_model_training_permitted=false",
            "prediction_to_action_permitted=false",
            "broker_routing_permitted=false",
            "orders_permitted=false",
        ):
            self.assertIn(boundary, config)
        coordinator = (
            ROOT / "crates" / "api" / "src" / "daily_ingestion.rs"
        ).read_text(encoding="utf-8")
        recorder = (
            ROOT / "crates" / "api" / "src" / "market_recorder.rs"
        ).read_text(encoding="utf-8")
        self.assertIn("identity_readiness", coordinator)
        self.assertIn("identity_snapshot_id", recorder)
        self.assertIn("notify_session_completion", recorder)

    def test_session_operations_is_private_audited_and_observation_only(self):
        config = (ROOT / "config" / "v2-session-operations.conf").read_text(
            encoding="utf-8"
        )
        for boundary in (
            "rehearsal_feed=test",
            "rehearsal_symbol=FAKEPACA",
            "maximum_unresolved_gaps=0",
            "maximum_quarantined_frames=0",
            "automatic_model_training_permitted=false",
            "prediction_to_action_permitted=false",
            "broker_routing_permitted=false",
            "orders_permitted=false",
        ):
            self.assertIn(boundary, config)
        operations = (
            ROOT / "crates" / "api" / "src" / "session_operations.rs"
        ).read_text(encoding="utf-8")
        self.assertIn("audits/session-preflight/utc_date=", operations)
        self.assertIn("put_immutable_object", operations)
        self.assertIn("does_not_prove", operations)
        self.assertNotIn("secret_key", operations.lower())

    def test_fusion_policy_is_field_specific_and_auditable(self):
        policy = (ROOT / "config" / "v2-fusion-policy.conf").read_text(encoding="utf-8")
        self.assertIn("field.issuer_status=FilingObservation>BroadcastObservation", policy)
        core = (ROOT / "ontology" / "market-radar-core.ttl").read_text(encoding="utf-8")
        shapes = (ROOT / "ontology" / "market-radar-shapes.ttl").read_text(encoding="utf-8")
        self.assertIn("mr:FusedFieldProjection", core)
        self.assertIn("mrs:FusedFieldProjectionShape", shapes)

    def test_jenkins_runs_regression_lint_integration_and_audit(self):
        jenkins = (ROOT / "Jenkinsfile").read_text(encoding="utf-8")
        for command in (
            "python3 -m unittest discover -s tests -v",
            "scripts/validate-ontology.sh",
            "cargo fmt --all -- --check",
            "cargo clippy --locked --workspace --all-targets",
            "cargo test --locked --workspace",
            "market-radar-v2 -- run",
            "market-radar-v2 -- verify",
        ):
            self.assertIn(command, jenkins)

    def test_semantic_validator_is_pinned_and_uses_full_shapes(self):
        script = (ROOT / "scripts" / "validate-ontology.sh").read_text(encoding="utf-8")
        self.assertIn("pyshacl==0.40.2", script)
        self.assertIn("market-radar-shapes.ttl", script)
        self.assertIn("market-radar-core.ttl", script)
        self.assertIn("fictional-demo.trig", script)


if __name__ == "__main__":
    unittest.main()
