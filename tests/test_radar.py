import tempfile
import unittest
import uuid
from pathlib import Path

from market_radar.core import Radar, RadarError, Store, demo_scan, normalize, stamp, symbols, classify


class FakeClient:
    def __init__(self):
        self.submissions = []
        self.open = True
        self.held = []
        self.pending = []
        self.ask = 10.0
        self.stale = False
        self.fail = False

    def account(self):
        return {"status": "ACTIVE", "cash": "1000", "equity": "1000"}

    def clock(self):
        return {"is_open": self.open}

    def asset(self, symbol):
        return {"class": "us_equity", "tradable": True}

    def positions(self):
        return self.held

    def orders(self, status="all"):
        return self.pending

    def movers(self):
        return {"gainers": [{"symbol": "ABC"}]}

    def news(self, symbols):
        return {"news": [{"symbols": ["ABC"], "headline": "New contract", "source": "Test", "url": "https://example.com", "created_at": stamp()}]}

    def snapshots(self, symbols, feed):
        return {s: {"latestTrade":{"p": self.ask, "t": stamp()},
                    "latestQuote": {"bp":self.ask-.02, "ap":self.ask, "t":"2000-01-01T00:00:00Z" if self.stale else stamp()},
                    "dailyBar": {"v": 1200}, "prevDailyBar": {"c": 8, "v": 1000}} for s in symbols}

    def order(self, body):
        self.submissions.append(body)
        if self.fail:
            raise RadarError("Network error")
        return {**body, "id": "paper-test-id", "status": "accepted"}


class RadarTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.store = Store(Path(self.tmp.name)/"test.sqlite3")
        self.radar = Radar(self.store)
        self.client = FakeClient()

    def tearDown(self):
        self.tmp.cleanup()

    def payload(self, **kwargs):
        return {"symbol":"ABC", "side":"buy", "qty":"2", "limit":"10.00",
                "confirm":"PAPER", "client_id":str(uuid.uuid4()),**kwargs}

    def test_demo_non_persistent(self):
        d = self.radar.scan("ABC", True)
        self.assertEqual(d["mode"], "demo")
        self.assertTrue(all(r["source"] == "Demo" for r in d["rows"]))
        self.assertEqual(self.store.history(), [])
        with self.assertRaises(RadarError):
            self.radar.submit(self.payload())

    def test_scan_and_restore(self):
        self.radar.client = self.client
        result = self.radar.scan("XYZ", True)
        self.assertEqual(result["rows"][0]["symbol"], "ABC")
        self.assertIn("Commercial", result["rows"][0]["tags"])
        self.assertEqual(result["rows"][0]["volume_fraction"], 1.2)
        self.assertEqual(self.store.latest("scan"), result)

    def test_risk_and_tags(self):
        self.assertIn("Capital / dilution", classify("New warrant offering"))
        self.assertIn("Commercial", classify("Supply agreement"))
        row = normalize("ABC", {}, [], "iex")
        self.assertIsNone(row["change"])
        self.assertIn("Wide/unavailable spread", row["flags"])

    def test_validation(self):
        self.assertEqual(symbols("ABC, abc XYZ"), ["ABC","XYZ"])
        with self.assertRaises(RadarError):
            symbols("ABC/<script>")

    def test_valid_paper_order_and_duplicate(self):
        self.radar.client = self.client
        payload = self.payload()
        result = self.radar.submit(payload)
        self.assertEqual(result["status"], "accepted")
        self.assertEqual(self.client.submissions[0]["type"], "limit")
        self.assertFalse(self.client.submissions[0]["extended_hours"])
        self.assertEqual(len(self.store.history()), 2)
        with self.assertRaises(RadarError):
            self.radar.submit(payload)
        self.assertEqual(len(self.client.submissions), 1)

    def test_no_approval_no_order(self):
        self.radar.client = self.client
        with self.assertRaises(RadarError):
            self.radar.submit(self.payload(confirm="yes"))
        self.assertEqual(self.client.submissions, [])

    def test_guards(self):
        self.radar.client = self.client
        for payload in [self.payload(qty="11"), self.payload(qty=".5"),
                        self.payload(limit="11"), self.payload(side="sell"), self.payload(qty="NaN")]:
            with self.assertRaises(RadarError):
                self.radar.submit(payload)
        self.client.open = False
        with self.assertRaises(RadarError):
            self.radar.submit(self.payload())
        self.client.open = True
        self.client.stale = True
        with self.assertRaises(RadarError):
            self.radar.submit(self.payload())
        self.client.stale = False
        self.client.pending = [{"id":"pending"}]
        with self.assertRaises(RadarError):
            self.radar.submit(self.payload())
        self.assertEqual(self.client.submissions, [])

    def test_exposure_guard(self):
        self.radar.client = self.client
        self.client.held = [{"symbol":"OTHER", "qty":"8", "market_value":"495"}]
        with self.assertRaises(RadarError):
            self.radar.submit(self.payload())
        self.assertEqual(self.client.submissions, [])

    def test_no_retry_uncertain_order(self):
        self.radar.client = self.client
        self.client.fail = True
        payload = self.payload()
        with self.assertRaisesRegex(RadarError, "not confirmed"):
            self.radar.submit(payload)
        with self.assertRaises(RadarError):
            self.radar.submit(payload)
        self.assertEqual(len(self.client.submissions), 1)
        self.assertEqual(self.store.history()[0]["kind"], "paper_order_uncertain")

    def test_sell_only_owned(self):
        self.radar.client = self.client
        self.client.held = [{"symbol":"ABC", "qty":"2", "market_value":"20"}]
        self.assertEqual(self.radar.submit(self.payload(side="sell"))["status"], "accepted")

if __name__ == "__main__":
    unittest.main()
