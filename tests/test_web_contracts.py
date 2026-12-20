import json
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
WEB = ROOT / "web"


def config_entries(path):
    entries = {}
    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        key, value = line.split("=", 1)
        entries[key] = value
    return entries


class WebContractTests(unittest.TestCase):
    def test_node_dependencies_are_exactly_pinned(self):
        package = json.loads((WEB / "package.json").read_text(encoding="utf-8"))
        self.assertEqual(package["engines"]["node"], ">=24.0.0")
        for group in ("dependencies", "devDependencies"):
            for name, version in package[group].items():
                self.assertRegex(version, r"^\d+\.\d+\.\d+$", name)

    def test_presentation_labels_cover_every_runtime_state(self):
        presentation = json.loads(
            (WEB / "src" / "config" / "presentation.json").read_text(encoding="utf-8")
        )
        machine = config_entries(ROOT / "config" / "v2-state-machine.conf")
        runtime_states = {
            value for key, value in machine.items() if key != "state_machine_version"
        }
        self.assertEqual(runtime_states, set(presentation["stateLabels"]))

    def test_public_client_only_calls_bounded_versioned_routes(self):
        api = (WEB / "src" / "api.ts").read_text(encoding="utf-8")
        for route in (
            "/v1/explanation",
            "/v1/fusion",
            "/v1/manifest",
            "/v1/config",
            "/v1/intake",
            "/v1/market-dashboard",
            "/v1/market-replay",
            "/v1/paper-lab",
            "/v1/live-market",
            "/v1/live-market/recorder",
            "/v1/live-market/credentials",
            "/v1/live-market/replay/publish",
            "/v1/session-operations",
        ):
            self.assertIn(route, api)
        for forbidden in ("/orders", "/broker", "localstorage", "sessionstorage"):
            self.assertNotIn(forbidden, api.lower())
        live_panel = (WEB / "src" / "components" / "LiveDataPanel.tsx").read_text(
            encoding="utf-8"
        )
        self.assertIn("macOS Keychain", live_panel)
        self.assertIn("setSecretKey(\"\")", live_panel)
        self.assertIn("no broker endpoint, order route", live_panel)
        self.assertIn("Seal replay snapshot", live_panel)
        self.assertIn("Semantic market state remains deliberately unclassified", live_panel)
        operations_panel = (
            WEB / "src" / "components" / "SessionOperationsPanel.tsx"
        ).read_text(encoding="utf-8")
        self.assertIn("FAKEPACA", operations_panel)
        self.assertIn("does not prove IEX entitlement", operations_panel)
        self.assertIn("Observation only · no orders", operations_panel)

    def test_spoofed_market_view_is_labeled_and_replayable(self):
        dashboard = (WEB / "src" / "components" / "MarketDashboard.tsx").read_text(
            encoding="utf-8"
        )
        self.assertIn("Spoofed live feed", dashboard)
        self.assertIn("Replay playhead", dashboard)
        self.assertIn("Jump to live edge", dashboard)
        self.assertIn("not exchange data", dashboard)
        self.assertIn("Simulation only", dashboard)
        self.assertIn("Review the day", dashboard)
        self.assertIn("State transition", dashboard)
        self.assertIn("Candidate rejected", dashboard)
        self.assertIn("broker connection", dashboard)
        self.assertNotIn("Connected feed", dashboard)

    def test_runtime_editor_has_review_and_optimistic_concurrency(self):
        panel = (WEB / "src" / "components" / "SettingsPanel.tsx").read_text(
            encoding="utf-8"
        )
        api = (WEB / "src" / "api.ts").read_text(encoding="utf-8")
        self.assertIn("Review changes", panel)
        self.assertIn("Activate for this session", panel)
        self.assertIn("baseFingerprint", api)
        self.assertIn("/validate", api)
        self.assertIn("base: baseFingerprint", api)

    def test_server_runtime_mutation_is_opt_in_and_loopback_only(self):
        server = (ROOT / "crates" / "api" / "src" / "lib.rs").read_text(
            encoding="utf-8"
        )
        main = (ROOT / "crates" / "api" / "src" / "main.rs").read_text(
            encoding="utf-8"
        )
        self.assertIn("Self::load_with_config_edits(repo_root, archive_root, false)", server)
        self.assertIn("address.ip().is_loopback()", server)
        self.assertIn("configuration changed after review", server)
        self.assertIn('get("allow-config-edits")', main)

    def test_ingestion_is_receipt_first_and_keeps_replay_sealed(self):
        intake = (WEB / "src" / "components" / "IntakePanel.tsx").read_text(
            encoding="utf-8"
        )
        server = (ROOT / "crates" / "api" / "src" / "lib.rs").read_text(
            encoding="utf-8"
        )
        self.assertIn("Raw bytes and a server-timestamped receipt", intake)
        self.assertIn("Failures are preserved in quarantine", intake)
        self.assertIn('\\"sealed_replay_updated\\":false', server)
        self.assertIn("intake is disabled on the public read-only service", server)

    def test_ci_runs_frontend_and_browser_checks(self):
        jenkins = (ROOT / "Jenkinsfile").read_text(encoding="utf-8")
        for command in (
            "npm ci",
            "npm run typecheck",
            "npm test",
            "npm run build",
            "npm run test:e2e",
        ):
            self.assertIn(command, jenkins)


if __name__ == "__main__":
    unittest.main()
