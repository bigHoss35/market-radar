#!/usr/bin/env python3
"""Bounded, fixed-host Alpaca historical market-data recovery helper.

Credentials and a strict request arrive through a private length-prefixed stdin
pipe. Each response page is emitted as length-prefixed metadata followed by the
exact HTTP body. The parent receipts the body before parsing it.
"""

from __future__ import annotations

import http.client
import json
import re
import ssl
import struct
import sys
import urllib.parse
from dataclasses import dataclass
from datetime import datetime


HOST = "data.alpaca.markets"
CREDENTIAL = re.compile(rb"^[A-Za-z0-9_-]{8,256}$")
SYMBOL = re.compile(r"^[A-Z0-9.-]{1,15}$")
RFC3339_UTC = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?Z$")
MAX_BOOTSTRAP_BYTES = 16 * 1024
MAX_METADATA_BYTES = 4 * 1024


class RecoveryError(RuntimeError):
    """A sanitized recovery failure."""


@dataclass(frozen=True)
class RecoveryConfig:
    feed: str
    symbols: tuple[str, ...]
    start: str
    end: str
    limit: int
    max_pages_per_kind: int
    timeout_seconds: int
    max_response_bytes: int


def _read_exact(stream: object, size: int) -> bytes:
    if size < 0 or size > MAX_BOOTSTRAP_BYTES:
        raise RecoveryError("bootstrap field is outside reviewed bounds")
    value = bytearray()
    while len(value) < size:
        block = stream.read(size - len(value))  # type: ignore[attr-defined]
        if not block:
            raise RecoveryError("bootstrap input ended early")
        value.extend(block)
    return bytes(value)


def _read_field(stream: object, maximum: int) -> bytearray:
    length = struct.unpack(">I", _read_exact(stream, 4))[0]
    if length == 0 or length > maximum:
        raise RecoveryError("bootstrap field is outside reviewed bounds")
    return bytearray(_read_exact(stream, length))


def read_bootstrap(stream: object) -> tuple[bytearray, bytearray, RecoveryConfig]:
    key_id = _read_field(stream, 256)
    secret_key = _read_field(stream, 256)
    if not CREDENTIAL.fullmatch(key_id) or not CREDENTIAL.fullmatch(secret_key):
        key_id[:] = b"\0" * len(key_id)
        secret_key[:] = b"\0" * len(secret_key)
        raise RecoveryError("bootstrap credentials are invalid")
    config_bytes = _read_field(stream, MAX_BOOTSTRAP_BYTES)
    try:
        raw = json.loads(config_bytes.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise RecoveryError("recovery configuration is invalid") from error
    finally:
        config_bytes[:] = b"\0" * len(config_bytes)
    expected = {
        "feed",
        "symbols",
        "start",
        "end",
        "limit",
        "max_pages_per_kind",
        "timeout_seconds",
        "max_response_bytes",
    }
    if not isinstance(raw, dict) or set(raw) != expected:
        raise RecoveryError("recovery configuration has unexpected fields")
    feed = raw["feed"]
    symbols = raw["symbols"]
    start = raw["start"]
    end = raw["end"]
    limit = raw["limit"]
    max_pages = raw["max_pages_per_kind"]
    timeout = raw["timeout_seconds"]
    max_bytes = raw["max_response_bytes"]
    if feed not in {"iex", "sip"}:
        raise RecoveryError("historical feed is not allowlisted")
    if (
        not isinstance(symbols, list)
        or not 1 <= len(symbols) <= 5
        or not all(isinstance(value, str) and SYMBOL.fullmatch(value) for value in symbols)
        or len(set(symbols)) != len(symbols)
    ):
        raise RecoveryError("recovery symbols violate reviewed bounds")
    if (
        not isinstance(start, str)
        or not isinstance(end, str)
        or not RFC3339_UTC.fullmatch(start)
        or not RFC3339_UTC.fullmatch(end)
    ):
        raise RecoveryError("recovery interval is invalid")
    try:
        start_at = datetime.fromisoformat(start.replace("Z", "+00:00"))
        end_at = datetime.fromisoformat(end.replace("Z", "+00:00"))
    except ValueError as error:
        raise RecoveryError("recovery interval is invalid") from error
    if start_at >= end_at:
        raise RecoveryError("recovery interval is invalid")
    if not isinstance(limit, int) or not 1 <= limit <= 10_000:
        raise RecoveryError("recovery page limit violates reviewed bounds")
    if not isinstance(max_pages, int) or not 1 <= max_pages <= 20:
        raise RecoveryError("recovery page cap violates reviewed bounds")
    if not isinstance(timeout, int) or not 5 <= timeout <= 60:
        raise RecoveryError("recovery timeout violates reviewed bounds")
    if not isinstance(max_bytes, int) or not 1_024 <= max_bytes <= 4 * 1024 * 1024:
        raise RecoveryError("recovery response cap violates reviewed bounds")
    return key_id, secret_key, RecoveryConfig(
        feed,
        tuple(symbols),
        start,
        end,
        limit,
        max_pages,
        timeout,
        max_bytes,
    )


def _emit(metadata: dict[str, object], body: bytes) -> None:
    metadata_bytes = json.dumps(
        metadata, separators=(",", ":"), ensure_ascii=True
    ).encode("ascii")
    if len(metadata_bytes) > MAX_METADATA_BYTES:
        raise RecoveryError("recovery metadata exceeds reviewed bounds")
    sys.stdout.buffer.write(struct.pack(">I", len(metadata_bytes)))
    sys.stdout.buffer.write(metadata_bytes)
    sys.stdout.buffer.write(struct.pack(">I", len(body)))
    sys.stdout.buffer.write(body)
    sys.stdout.buffer.flush()


def _request(
    key_id: str,
    secret_key: str,
    config: RecoveryConfig,
    symbol: str,
    kind: str,
    page: int,
    page_token: str | None,
) -> tuple[int, bytes, str | None]:
    parameters = {
        "start": config.start,
        "end": config.end,
        "feed": config.feed,
        "limit": str(config.limit),
        "sort": "asc",
    }
    if page_token:
        parameters["page_token"] = page_token
    path = f"/v2/stocks/{symbol}/{kind}?{urllib.parse.urlencode(parameters)}"
    connection = http.client.HTTPSConnection(
        HOST,
        443,
        timeout=config.timeout_seconds,
        context=ssl.create_default_context(),
    )
    try:
        connection.request(
            "GET",
            path,
            headers={
                "Accept": "application/json",
                "APCA-API-KEY-ID": key_id,
                "APCA-API-SECRET-KEY": secret_key,
                "User-Agent": "Market-Radar/0.2 read-only-gap-recovery",
            },
        )
        response = connection.getresponse()
        body = response.read(config.max_response_bytes + 1)
        if len(body) > config.max_response_bytes:
            raise RecoveryError("historical response exceeds reviewed byte limit")
        next_token = None
        if response.status == 200:
            try:
                decoded = json.loads(body)
            except (UnicodeDecodeError, json.JSONDecodeError):
                decoded = None
            if isinstance(decoded, dict):
                candidate = decoded.get("next_page_token")
                if candidate is not None:
                    if not isinstance(candidate, str) or len(candidate) > 4_096:
                        raise RecoveryError("historical pagination token is invalid")
                    next_token = candidate or None
        return response.status, body, next_token
    finally:
        connection.close()


def run() -> None:
    key_id_bytes, secret_key_bytes, config = read_bootstrap(sys.stdin.buffer)
    try:
        key_id = key_id_bytes.decode("ascii")
        secret_key = secret_key_bytes.decode("ascii")
    finally:
        key_id_bytes[:] = b"\0" * len(key_id_bytes)
        secret_key_bytes[:] = b"\0" * len(secret_key_bytes)
    for symbol in config.symbols:
        for kind in ("trades", "quotes"):
            token = None
            for page in range(1, config.max_pages_per_kind + 1):
                status, body, token = _request(
                    key_id, secret_key, config, symbol, kind, page, token
                )
                has_more = bool(token) and status == 200
                _emit(
                    {
                        "schema_version": "alpaca-history-page-v1",
                        "status": status,
                        "kind": kind,
                        "symbol": symbol,
                        "page": page,
                        "has_more": has_more,
                        "truncated": has_more and page == config.max_pages_per_kind,
                    },
                    body,
                )
                if status != 200 or not token:
                    break


def main() -> int:
    try:
        run()
    except (OSError, RecoveryError, ValueError):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
