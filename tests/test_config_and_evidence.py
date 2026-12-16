import json
import sqlite3
import tempfile
import unittest
from pathlib import Path

from market_radar.config import Config, ConfigError, SECTIONS
from market_radar.core import RadarError, Store, normalize


class ConfigTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.user_dir = Path(self.tmp.name) / "config"
        self.config = Config(user_dir=self.user_dir)

    def tearDown(self):
        self.tmp.cleanup()

    def test_all_bundled_yaml_is_json_compatible_and_validated(self):
        self.assertEqual(set(self.config.all()), set(SECTIONS))
        for section in SECTIONS:
            path = self.config.bundled_dir / f"{section}.yaml"
            self.assertIsInstance(json.loads(path.read_text()), dict)

    def test_update_persists_and_reloads_whole_section(self):
        scanner = self.config.section("scanner")
        scanner["default_symbols"] = ["ABC", "XYZ"]
        self.config.update("scanner", scanner)
        saved = self.user_dir / "scanner.yaml"
        self.assertEqual(json.loads(saved.read_text())["default_symbols"], ["ABC", "XYZ"])
        reloaded = Config(user_dir=self.user_dir)
        self.assertEqual(reloaded.section("scanner")["default_symbols"], ["ABC", "XYZ"])

    def test_credentials_and_looser_risk_are_rejected(self):
        app = self.config.section("app")
        app["secret"] = "do-not-store"
        with self.assertRaisesRegex(ConfigError, "Credentials"):
            self.config.update("app", app)
        risk = self.config.section("paper_risk")
        risk["max_ticket_usd"] = 101
        with self.assertRaises(ConfigError):
            self.config.update("paper_risk", risk)

    def test_scoring_and_risk_are_runtime_config_driven(self):
        scoring = self.config.section("scoring")
        scoring["move_threshold_percent"] = 50
        scoring["large_move_threshold_percent"] = 60
        scoring["volume_ratio_threshold"] = 10
        self.config.update("scoring", scoring)
        risk = self.config.section("paper_risk")
        risk["minimum_price_usd"] = 5
        self.config.update("paper_risk", risk)
        snapshot = {"latestTrade": {"p": 4, "t": "2026-12-16T15:00:00Z"},
                    "latestQuote": {"bp": 3.99, "ap": 4.01, "t": "2026-12-16T15:00:00Z"},
                    "dailyBar": {"v": 1200}, "prevDailyBar": {"c": 3.5, "v": 1000}}
        row = normalize("ABC", snapshot, [], "sip", config=self.config)
        self.assertEqual(row["score"], 0)
        self.assertIn("Below $5", row["flags"])
        self.assertTrue(row["priority_method"].startswith("transparent-priority-v1:"))


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.store = Store(Path(self.tmp.name) / "evidence.sqlite3")

    def tearDown(self):
        self.tmp.cleanup()

    def test_duplicate_observation_keeps_first_seen_and_adds_receipt(self):
        first = "2026-12-16T14:00:00+00:00"
        second = "2026-12-16T14:05:00+00:00"
        args = {"source": "Test", "kind": "headline", "subject_type": "security",
                "subject_id": "ticker:ABC", "symbol": "ABC", "published_at": first,
                "source_url": "https://example.com/story", "payload": {"headline": "Evidence"}}
        first_id = self.store.record_observation(fetched_at=first, **args)
        second_id = self.store.record_observation(fetched_at=second, **args)
        self.assertEqual(first_id, second_id)
        with self.store.open() as connection:
            receipts = connection.execute("SELECT count(*) AS n FROM observation_receipts").fetchone()["n"]
        self.assertEqual(receipts, 2)
        self.assertEqual(self.store.replay("2026-12-16T13:59:59Z")["observation_count"], 0)
        at_first = self.store.replay(first)
        self.assertEqual(at_first["observation_count"], 1)
        self.assertEqual(at_first["observations"][0]["first_seen_at"], first)
        self.assertEqual(at_first["observations"][0]["last_fetched_at"], first)
        self.assertEqual(self.store.replay(second)["observations"][0]["last_fetched_at"], second)

    def test_observations_are_database_immutable(self):
        observation_id = self.store.record_observation(
            source="Test", kind="quote", subject_type="security", subject_id="ticker:ABC",
            symbol="ABC", fetched_at="2026-12-16T14:00:00+00:00", payload={"bid": 10})
        with self.assertRaises(sqlite3.IntegrityError):
            with self.store.open() as connection:
                connection.execute("UPDATE observations SET payload='{}' WHERE id=?", (observation_id,))

    def test_scan_evidence_separates_observations_from_claim(self):
        at = "2026-12-16T14:00:00+00:00"
        result = {"at": at, "mode": "paper-connected", "rows": [{
            "symbol": "ABC", "source": "Alpaca", "feed": "iex", "price": 10,
            "prior_close": 9, "change": 11.1, "volume": 1200, "prior_volume": 1000,
            "volume_fraction": 1.2, "bid": 9.99, "ask": 10.01, "spread": .2,
            "trade_at": at, "quote_at": at, "score": 100,
            "reasons": ["Rule matched"], "flags": [], "tags": ["Commercial"],
            "priority_method": "transparent-priority-v1:test",
            "articles": [{"headline": "New contract", "source": "Wire",
                          "created_at": at, "url": "https://example.com/news"}]}]}
        self.store.record_scan_evidence(result)
        replay = self.store.replay(at)
        self.assertEqual(replay["observation_count"], 4)
        self.assertEqual(replay["claim_count"], 1)
        self.assertEqual(len(replay["claims"][0]["observation_ids"]), 4)
        self.assertEqual(replay["claims"][0]["payload"]["score"], 100)
        self.assertEqual(replay["claims"][0]["method"], "transparent-priority-v1:test")

    def test_demo_is_never_saved_as_evidence(self):
        self.store.record_scan_evidence({"at": "2026-12-16T14:00:00+00:00", "mode": "demo", "rows": []})
        self.assertEqual(self.store.replay()["observation_count"], 0)

    def test_replay_requires_timezone(self):
        with self.assertRaisesRegex(RadarError, "timezone"):
            self.store.replay("2026-12-16T14:00:00")


if __name__ == "__main__":
    unittest.main()
