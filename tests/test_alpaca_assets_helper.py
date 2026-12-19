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
    "market_radar_alpaca_assets_helper",
    ROOT / "scripts" / "fetch-alpaca-assets.py",
)
assert SPEC and SPEC.loader
HELPER = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = HELPER
SPEC.loader.exec_module(HELPER)


def field(value: bytes) -> bytes:
    return struct.pack(">I", len(value)) + value


def request(**overrides: object) -> io.BytesIO:
    config = {
        "source_url": HELPER.SOURCE_URL,
        "timeout_seconds": 20,
        "max_bytes": 16 * 1024 * 1024,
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
        return b'[{"id":"b0b6dd9d-8b9b-48a9-ba46-b9d54906e415","symbol":"AAPL"}]'

    def getheader(self, name: str, default: str = "") -> str:
        return "application/json" if name == "Content-Type" else default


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


class AlpacaAssetsHelperTests(unittest.TestCase):
    def test_private_request_is_strict_and_fixed_destination(self):
        key_id, secret, timeout, max_bytes = HELPER.read_request(request())
        self.assertEqual(key_id, bytearray(b"PKTESTKEY12345678"))
        self.assertEqual(secret, bytearray(b"TESTSECRET1234567890"))
        self.assertEqual(timeout, 20)
        self.assertEqual(max_bytes, 16 * 1024 * 1024)

        with self.assertRaises(HELPER.AssetFetchError):
            HELPER.read_request(request(source_url="https://api.alpaca.markets/v2/assets"))
        with self.assertRaises(HELPER.AssetFetchError):
            HELPER.read_request(request(extra="unexpected"))
        with self.assertRaises(HELPER.AssetFetchError):
            HELPER.read_request(request(max_bytes=16 * 1024 * 1024 + 1))

    def test_fetch_can_only_read_the_paper_asset_path(self):
        FakeConnection.calls.clear()
        with mock.patch.object(HELPER.http.client, "HTTPSConnection", FakeConnection):
            with mock.patch.object(HELPER.ssl, "create_default_context", return_value=object()):
                payload = HELPER.fetch(
                    bytearray(b"PKTESTKEY12345678"),
                    bytearray(b"TESTSECRET1234567890"),
                    20,
                    16 * 1024 * 1024,
                )
        self.assertIn(b'"symbol":"AAPL"', payload)
        connect = FakeConnection.calls[0]
        self.assertEqual(connect[1], "paper-api.alpaca.markets")
        request_call = next(call for call in FakeConnection.calls if call[0] == "request")
        self.assertEqual(request_call[1], "GET")
        self.assertEqual(
            request_call[2],
            "/v2/assets?status=active&asset_class=us_equity",
        )
        headers = request_call[3]["headers"]
        self.assertEqual(headers["APCA-API-KEY-ID"], "PKTESTKEY12345678")
        self.assertNotIn("PKTESTKEY12345678", str(request_call[2]))
        self.assertNotIn("TESTSECRET1234567890", str(request_call[2]))


if __name__ == "__main__":
    unittest.main()
