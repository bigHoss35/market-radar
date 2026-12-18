#!/usr/bin/env python3
"""Bounded standard-library Alpaca market-data WebSocket transport.

The parent process supplies credentials over a private stdin pipe using a
length-prefixed bootstrap protocol. This helper writes only length-prefixed
provider text frames to stdout. It never logs credentials or accepts an
arbitrary destination.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import re
import socket
import ssl
import struct
import sys
from dataclasses import dataclass


HOST = "stream.data.alpaca.markets"
ALLOWED_FEEDS = {"iex", "sip", "delayed_sip", "test"}
SYMBOL = re.compile(r"^[A-Z0-9.-]{1,15}$")
CREDENTIAL = re.compile(rb"^[A-Za-z0-9_-]{8,256}$")
MAX_FRAME_BYTES = 2 * 1024 * 1024
MAX_BOOTSTRAP_BYTES = 8 * 1024
WEBSOCKET_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


class StreamError(RuntimeError):
    """A sanitized transport failure."""


@dataclass(frozen=True)
class StreamConfig:
    feed: str
    symbols: tuple[str, ...]
    timeout_seconds: int


class BufferedSocket:
    def __init__(self, connection: ssl.SSLSocket, initial: bytes = b"") -> None:
        self.connection = connection
        self.buffer = bytearray(initial)

    def read_exact(self, size: int) -> bytes:
        while len(self.buffer) < size:
            block = self.connection.recv(min(65_536, size - len(self.buffer)))
            if not block:
                raise StreamError("provider closed the WebSocket")
            self.buffer.extend(block)
        result = bytes(self.buffer[:size])
        del self.buffer[:size]
        return result


def _read_exact(stream: object, size: int) -> bytes:
    if size < 0 or size > MAX_BOOTSTRAP_BYTES:
        raise StreamError("bootstrap field is outside reviewed bounds")
    result = bytearray()
    while len(result) < size:
        block = stream.read(size - len(result))  # type: ignore[attr-defined]
        if not block:
            raise StreamError("bootstrap input ended early")
        result.extend(block)
    return bytes(result)


def _read_field(stream: object, maximum: int) -> bytearray:
    length = struct.unpack(">I", _read_exact(stream, 4))[0]
    if length == 0 or length > maximum:
        raise StreamError("bootstrap field is outside reviewed bounds")
    return bytearray(_read_exact(stream, length))


def read_bootstrap(stream: object) -> tuple[bytearray, bytearray, StreamConfig]:
    key_id = _read_field(stream, 256)
    secret_key = _read_field(stream, 256)
    if not CREDENTIAL.fullmatch(key_id) or not CREDENTIAL.fullmatch(secret_key):
        key_id[:] = b"\0" * len(key_id)
        secret_key[:] = b"\0" * len(secret_key)
        raise StreamError("bootstrap credentials are invalid")
    config_bytes = _read_field(stream, MAX_BOOTSTRAP_BYTES)
    try:
        raw_config = json.loads(config_bytes.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise StreamError("bootstrap configuration is invalid") from error
    finally:
        config_bytes[:] = b"\0" * len(config_bytes)
    if not isinstance(raw_config, dict) or set(raw_config) != {
        "feed",
        "symbols",
        "timeout_seconds",
    }:
        raise StreamError("bootstrap configuration has unexpected fields")
    feed = raw_config["feed"]
    symbols = raw_config["symbols"]
    timeout_seconds = raw_config["timeout_seconds"]
    if feed not in ALLOWED_FEEDS:
        raise StreamError("market-data feed is not allowlisted")
    if (
        not isinstance(symbols, list)
        or not 1 <= len(symbols) <= 30
        or not all(isinstance(value, str) and SYMBOL.fullmatch(value) for value in symbols)
        or len(set(symbols)) != len(symbols)
    ):
        raise StreamError("market-data symbols violate reviewed bounds")
    if not isinstance(timeout_seconds, int) or not 5 <= timeout_seconds <= 60:
        raise StreamError("transport timeout violates reviewed bounds")
    return key_id, secret_key, StreamConfig(feed, tuple(symbols), timeout_seconds)


def _open(config: StreamConfig) -> BufferedSocket:
    raw = socket.create_connection((HOST, 443), timeout=config.timeout_seconds)
    tls = ssl.create_default_context().wrap_socket(raw, server_hostname=HOST)
    tls.settimeout(config.timeout_seconds)
    path = f"/v2/{config.feed}"
    websocket_key = base64.b64encode(os.urandom(16)).decode("ascii")
    request = (
        f"GET {path} HTTP/1.1\r\n"
        f"Host: {HOST}\r\n"
        "Upgrade: websocket\r\n"
        "Connection: Upgrade\r\n"
        f"Sec-WebSocket-Key: {websocket_key}\r\n"
        "Sec-WebSocket-Version: 13\r\n"
        "User-Agent: Market-Radar/0.1 read-only-market-observer\r\n"
        "\r\n"
    ).encode("ascii")
    tls.sendall(request)
    response = bytearray()
    while b"\r\n\r\n" not in response:
        block = tls.recv(4_096)
        if not block:
            raise StreamError("provider ended the WebSocket handshake")
        response.extend(block)
        if len(response) > 16_384:
            raise StreamError("provider WebSocket headers are too large")
    header_end = response.index(b"\r\n\r\n") + 4
    try:
        header_text = response[:header_end].decode("ascii")
    except UnicodeDecodeError as error:
        raise StreamError("provider WebSocket headers are invalid") from error
    lines = header_text.split("\r\n")
    if not lines or " 101 " not in lines[0]:
        raise StreamError("provider rejected the WebSocket upgrade")
    headers: dict[str, str] = {}
    for line in lines[1:]:
        if not line:
            continue
        name, separator, value = line.partition(":")
        if not separator:
            raise StreamError("provider WebSocket header is malformed")
        headers[name.strip().lower()] = value.strip()
    expected = base64.b64encode(
        hashlib.sha1((websocket_key + WEBSOCKET_GUID).encode("ascii")).digest()
    ).decode("ascii")
    if headers.get("sec-websocket-accept") != expected:
        raise StreamError("provider WebSocket handshake fingerprint is invalid")
    return BufferedSocket(tls, bytes(response[header_end:]))


def _send_frame(
    connection: ssl.SSLSocket, opcode: int, payload: bytes | bytearray
) -> None:
    if len(payload) > MAX_FRAME_BYTES:
        raise StreamError("outbound WebSocket frame is too large")
    first = 0x80 | opcode
    length = len(payload)
    if length <= 125:
        header = bytes((first, 0x80 | length))
    elif length <= 65_535:
        header = bytes((first, 0x80 | 126)) + struct.pack(">H", length)
    else:
        header = bytes((first, 0x80 | 127)) + struct.pack(">Q", length)
    mask = os.urandom(4)
    masked = bytes(value ^ mask[index % 4] for index, value in enumerate(payload))
    connection.sendall(header + mask + masked)


def _send_json(connection: ssl.SSLSocket, value: dict[str, object]) -> None:
    _send_frame(
        connection,
        0x1,
        json.dumps(value, separators=(",", ":"), ensure_ascii=True).encode("ascii"),
    )


def _send_auth(
    connection: ssl.SSLSocket, key_id: bytearray, secret_key: bytearray
) -> None:
    # Credential characters are restricted above, so direct JSON assembly is
    # safe and avoids creating long-lived immutable plaintext strings.
    payload = bytearray(b'{"action":"auth","key":"')
    payload.extend(key_id)
    payload.extend(b'","secret":"')
    payload.extend(secret_key)
    payload.extend(b'"}')
    try:
        _send_frame(connection, 0x1, payload)
    finally:
        payload[:] = b"\0" * len(payload)


def _read_frame(stream: BufferedSocket) -> tuple[bool, int, bytes]:
    first, second = stream.read_exact(2)
    final = bool(first & 0x80)
    opcode = first & 0x0F
    if first & 0x70:
        raise StreamError("provider used an unsupported WebSocket extension")
    if second & 0x80:
        raise StreamError("provider sent an invalid masked frame")
    length = second & 0x7F
    if length == 126:
        length = struct.unpack(">H", stream.read_exact(2))[0]
    elif length == 127:
        length = struct.unpack(">Q", stream.read_exact(8))[0]
    if length > MAX_FRAME_BYTES:
        raise StreamError("provider WebSocket frame exceeds the reviewed limit")
    if opcode >= 0x8 and (not final or length > 125):
        raise StreamError("provider sent an invalid control frame")
    return final, opcode, stream.read_exact(length)


def _read_text(stream: BufferedSocket) -> bytes:
    fragments = bytearray()
    active = False
    while True:
        final, opcode, payload = _read_frame(stream)
        if opcode == 0x8:
            raise StreamError("provider closed the WebSocket")
        if opcode == 0x9:
            _send_frame(stream.connection, 0xA, payload)
            continue
        if opcode == 0xA:
            continue
        if opcode == 0x1 and not active:
            fragments.extend(payload)
            active = not final
        elif opcode == 0x0 and active:
            fragments.extend(payload)
            active = not final
        else:
            raise StreamError("provider sent an unsupported WebSocket frame")
        if len(fragments) > MAX_FRAME_BYTES:
            raise StreamError("provider message exceeds the reviewed limit")
        if not active:
            try:
                fragments.decode("utf-8")
            except UnicodeDecodeError as error:
                raise StreamError("provider text frame is not UTF-8") from error
            return bytes(fragments)


def _emit(payload: bytes) -> None:
    sys.stdout.buffer.write(struct.pack(">I", len(payload)))
    sys.stdout.buffer.write(payload)
    sys.stdout.buffer.flush()


def _contains_message(payload: bytes, message_type: str, message: str) -> bool:
    try:
        decoded = json.loads(payload)
    except (UnicodeDecodeError, json.JSONDecodeError):
        return False
    return isinstance(decoded, list) and any(
        isinstance(item, dict)
        and item.get("T") == message_type
        and item.get("msg") == message
        for item in decoded
    )


def run() -> None:
    key_id, secret_key, config = read_bootstrap(sys.stdin.buffer)
    try:
        stream = _open(config)
        welcome = _read_text(stream)
        _emit(welcome)
        if not _contains_message(welcome, "success", "connected"):
            raise StreamError("provider did not confirm the connection")
        _send_auth(stream.connection, key_id, secret_key)
    finally:
        key_id[:] = b"\0" * len(key_id)
        secret_key[:] = b"\0" * len(secret_key)
    authenticated = _read_text(stream)
    _emit(authenticated)
    if not _contains_message(authenticated, "success", "authenticated"):
        raise StreamError("provider rejected market-data authentication")
    subscription: dict[str, object] = {
        "action": "subscribe",
        "trades": list(config.symbols),
        "quotes": list(config.symbols),
    }
    if config.feed != "test":
        subscription["statuses"] = ["*"]
    _send_json(stream.connection, subscription)
    subscribed = _read_text(stream)
    _emit(subscribed)
    while True:
        _emit(_read_text(stream))


def main() -> int:
    try:
        run()
    except (OSError, StreamError, ValueError):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
