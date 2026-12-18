import importlib.util
import io
import json
import pathlib
import struct
import sys
import unittest
from unittest import mock


ROOT = pathlib.Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "market_radar_alpaca_history_helper",
    ROOT / "scripts" / "fetch-alpaca-market-history.py",
)
assert SPEC and SPEC.loader
HELPER = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = HELPER
SPEC.loader.exec_module(HELPER)


def field(value: bytes) -> bytes:
    return struct.pack(">I", len(value)) + value


def bootstrap(**overrides: object) -> io.BytesIO:
    config = {
        "feed": "iex",
        "symbols": ["AAPL"],
        "start": "2026-12-18T15:51:44.000Z",
        "end": "2026-12-18T15:52:44.000Z",
        "limit": 1000,
        "max_pages_per_kind": 4,
        "timeout_seconds": 15,
        "max_response_bytes": 4 * 1024 * 1024,
    }
    config.update(overrides)
    return io.BytesIO(
        field(b"PKTESTKEY12345678")
        + field(b"TESTSECRET1234567890")
        + field(json.dumps(config, separators=(",", ":")).encode("ascii"))
    )


class FakeResponse:
    status = 200

    def read(self, _limit: int) -> bytes:
        return b'{"symbol":"AAPL","trades":[],"next_page_token":null}'


class FakeConnection:
    calls: list[tuple[object, ...]] = []

    def __init__(self, *args: object, **kwargs: object):
        self.calls.append(("connect", *args, kwargs))

    def request(self, *args: object, **kwargs: object) -> None:
        self.calls.append(("request", *args, kwargs))

    def getresponse(self) -> FakeResponse:
        return FakeResponse()

    def close(self) -> None:
        self.calls.append(("close",))


class AlpacaHistoryHelperTests(unittest.TestCase):
    def test_bootstrap_is_strict_bounded_and_compares_real_timestamps(self):
        key_id, secret, config = HELPER.read_bootstrap(bootstrap())
        self.assertEqual(key_id, bytearray(b"PKTESTKEY12345678"))
        self.assertEqual(secret, bytearray(b"TESTSECRET1234567890"))
        self.assertEqual(config.symbols, ("AAPL",))
        self.assertEqual(config.feed, "iex")

        with self.assertRaises(HELPER.RecoveryError):
            HELPER.read_bootstrap(bootstrap(host="example.invalid"))
        with self.assertRaises(HELPER.RecoveryError):
            HELPER.read_bootstrap(
                bootstrap(
                    start="2026-12-18T15:52:44.100Z",
                    end="2026-12-18T15:52:44Z",
                )
            )
        with self.assertRaises(HELPER.RecoveryError):
            HELPER.read_bootstrap(bootstrap(max_pages_per_kind=21))

    def test_request_uses_only_fixed_host_path_and_secret_headers(self):
        FakeConnection.calls.clear()
        _, _, config = HELPER.read_bootstrap(bootstrap())
        with mock.patch.object(HELPER.http.client, "HTTPSConnection", FakeConnection):
            with mock.patch.object(HELPER.ssl, "create_default_context", return_value=object()):
                status, body, token = HELPER._request(
                    "PKTESTKEY12345678",
                    "TESTSECRET1234567890",
                    config,
                    "AAPL",
                    "trades",
                    1,
                    None,
                )
        self.assertEqual(status, 200)
        self.assertIsNone(token)
        self.assertIn(b'"trades":[]', body)
        connect = FakeConnection.calls[0]
        self.assertEqual(connect[1], "data.alpaca.markets")
        request = next(call for call in FakeConnection.calls if call[0] == "request")
        self.assertEqual(request[1], "GET")
        self.assertTrue(str(request[2]).startswith("/v2/stocks/AAPL/trades?"))
        headers = request[3]["headers"]
        self.assertEqual(headers["APCA-API-KEY-ID"], "PKTESTKEY12345678")
        self.assertNotIn("PKTESTKEY12345678", str(request[2]))
        self.assertNotIn("TESTSECRET1234567890", str(request[2]))


if __name__ == "__main__":
    unittest.main()
