#!/usr/bin/env python3
"""Fetch Alpaca's read-only paper asset catalog through a private pipe.

The fixed host and path deliberately exclude every broker mutation, account,
position, and order endpoint. Exact response bytes go to Rust, which archives
them with a receipt before the adapter parses any claim.
"""

from __future__ import annotations

import http.client
import json
import re
import ssl
import struct
import sys


HOST = "paper-api.alpaca.markets"
PATH = "/v2/assets?status=active&asset_class=us_equity"
SOURCE_URL = f"https://{HOST}{PATH}"
CREDENTIAL = re.compile(rb"^[A-Za-z0-9_-]{8,256}$")
MAX_CONFIG_BYTES = 4096


class AssetFetchError(RuntimeError):
    """A sanitized, non-secret-bearing fetch failure."""


def _read_exact(stream: object, size: int) -> bytes:
    if size < 0 or size > MAX_CONFIG_BYTES:
        raise AssetFetchError("credential field is outside reviewed bounds")
    value = bytearray()
    while len(value) < size:
        block = stream.read(size - len(value))  # type: ignore[attr-defined]
        if not block:
            raise AssetFetchError("private input ended early")
        value.extend(block)
    return bytes(value)


def _read_field(stream: object, maximum: int) -> bytearray:
    raw_length = stream.read(4)  # type: ignore[attr-defined]
    if len(raw_length) != 4:
        raise AssetFetchError("private input ended early")
    length = struct.unpack(">I", raw_length)[0]
    if length == 0 or length > maximum:
        raise AssetFetchError("private field is outside reviewed bounds")
    return bytearray(_read_exact(stream, length))


def read_request(stream: object) -> tuple[bytearray, bytearray, int, int]:
    key_id = _read_field(stream, 256)
    secret_key = _read_field(stream, 256)
    if not CREDENTIAL.fullmatch(key_id) or not CREDENTIAL.fullmatch(secret_key):
        key_id[:] = b"\0" * len(key_id)
        secret_key[:] = b"\0" * len(secret_key)
        raise AssetFetchError("credentials are invalid")
    config_bytes = _read_field(stream, MAX_CONFIG_BYTES)
    try:
        raw = json.loads(config_bytes.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise AssetFetchError("request configuration is invalid") from error
    finally:
        config_bytes[:] = b"\0" * len(config_bytes)
    if not isinstance(raw, dict) or set(raw) != {
        "source_url",
        "timeout_seconds",
        "max_bytes",
    }:
        raise AssetFetchError("request configuration has unexpected fields")
    if raw["source_url"] != SOURCE_URL:
        raise AssetFetchError("source URL is not allowlisted")
    timeout = raw["timeout_seconds"]
    max_bytes = raw["max_bytes"]
    if not isinstance(timeout, int) or not 5 <= timeout <= 60:
        raise AssetFetchError("timeout is outside reviewed bounds")
    if not isinstance(max_bytes, int) or not 1024 <= max_bytes <= 16 * 1024 * 1024:
        raise AssetFetchError("byte cap is outside reviewed bounds")
    return key_id, secret_key, timeout, max_bytes


def fetch(
    key_id: bytearray,
    secret_key: bytearray,
    timeout: int,
    max_bytes: int,
) -> bytes:
    connection = http.client.HTTPSConnection(
        HOST,
        443,
        timeout=timeout,
        context=ssl.create_default_context(),
    )
    try:
        connection.request(
            "GET",
            PATH,
            headers={
                "Accept": "application/json",
                "APCA-API-KEY-ID": key_id.decode("ascii"),
                "APCA-API-SECRET-KEY": secret_key.decode("ascii"),
                "User-Agent": "MarketRadar/0.2",
            },
        )
        response = connection.getresponse()
        payload = response.read(max_bytes + 1)
        if response.status != 200:
            raise AssetFetchError("Alpaca returned a non-success status")
        content_type = response.getheader("Content-Type", "").split(";", 1)[0].strip()
        if content_type not in {"application/json", "text/json", ""}:
            raise AssetFetchError("Alpaca returned an unexpected content type")
        if not payload or len(payload) > max_bytes:
            raise AssetFetchError("Alpaca payload violates the reviewed byte cap")
        return payload
    finally:
        connection.close()


def main() -> int:
    key_id = bytearray()
    secret_key = bytearray()
    try:
        key_id, secret_key, timeout, max_bytes = read_request(sys.stdin.buffer)
        sys.stdout.buffer.write(fetch(key_id, secret_key, timeout, max_bytes))
        return 0
    except (AssetFetchError, OSError, UnicodeError):
        print("Alpaca asset refresh failed safely", file=sys.stderr)
        return 1
    finally:
        key_id[:] = b"\0" * len(key_id)
        secret_key[:] = b"\0" * len(secret_key)


if __name__ == "__main__":
    raise SystemExit(main())
