import importlib.util
import io
import pathlib
import struct
import sys
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "market_radar_alpaca_stream_helper",
    ROOT / "scripts" / "stream-alpaca-market-data.py",
)
assert SPEC and SPEC.loader
HELPER = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = HELPER
SPEC.loader.exec_module(HELPER)


def field(value: bytes) -> bytes:
    return struct.pack(">I", len(value)) + value


class FakeSocket:
    def __init__(self):
        self.sent = bytearray()

    def sendall(self, value: bytes) -> None:
        self.sent.extend(value)


class AlpacaStreamHelperTests(unittest.TestCase):
    def test_bootstrap_is_strict_and_fixed_to_reviewed_feeds(self):
        stream = io.BytesIO(
            field(b"PKTESTKEY12345678")
            + field(b"TESTSECRET1234567890")
            + field(b'{"feed":"test","symbols":["FAKEPACA"],"timeout_seconds":15}')
        )
        key_id, secret_key, config = HELPER.read_bootstrap(stream)
        self.assertEqual(key_id, bytearray(b"PKTESTKEY12345678"))
        self.assertEqual(secret_key, bytearray(b"TESTSECRET1234567890"))
        self.assertEqual(config.feed, "test")
        self.assertEqual(config.symbols, ("FAKEPACA",))

        bad = io.BytesIO(
            field(b"PKTESTKEY12345678")
            + field(b"TESTSECRET1234567890")
            + field(
                b'{"feed":"test","symbols":["FAKEPACA"],"timeout_seconds":15,'
                b'"host":"example.invalid"}'
            )
        )
        with self.assertRaises(HELPER.StreamError):
            HELPER.read_bootstrap(bad)

    def test_client_frames_are_masked_and_recover_the_original_payload(self):
        connection = FakeSocket()
        HELPER._send_frame(connection, 0x1, b"hello")
        frame = bytes(connection.sent)
        self.assertEqual(frame[0], 0x81)
        self.assertTrue(frame[1] & 0x80)
        length = frame[1] & 0x7F
        self.assertEqual(length, 5)
        mask = frame[2:6]
        payload = bytes(value ^ mask[index % 4] for index, value in enumerate(frame[6:]))
        self.assertEqual(payload, b"hello")

    def test_provider_control_messages_are_recognized_without_echoing_secrets(self):
        self.assertTrue(
            HELPER._contains_message(
                b'[{"T":"success","msg":"authenticated"}]',
                "success",
                "authenticated",
            )
        )
        self.assertFalse(
            HELPER._contains_message(
                b'[{"T":"error","msg":"auth failed"}]',
                "success",
                "authenticated",
            )
        )


if __name__ == "__main__":
    unittest.main()
