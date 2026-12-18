#!/usr/bin/env python3
"""Fetch one reviewed SEC security-master resource for the local Rust API.

The caller sends a small JSON request on stdin. Raw provider bytes are written
to stdout and are archived by Rust before parsing. The contact is used only in
the SEC User-Agent header and is never written by this helper.
"""

from __future__ import annotations

import json
import re
import sys
import urllib.error
import urllib.request


SOURCE_URL = "https://www.sec.gov/files/company_tickers_exchange.json"
EMAIL = re.compile(r"^[^\s@]+@[^\s@]+\.[^\s@]+$")


def main() -> int:
    try:
        request = json.load(sys.stdin)
        if not isinstance(request, dict):
            raise ValueError("request must be an object")
        source_url = request.get("source_url")
        contact = request.get("contact")
        timeout = request.get("timeout_seconds")
        max_bytes = request.get("max_bytes")
        if source_url != SOURCE_URL:
            raise ValueError("source URL is not allowlisted")
        if not isinstance(contact, str) or len(contact) > 254 or not EMAIL.fullmatch(contact):
            raise ValueError("a valid SEC fair-access contact email is required")
        if not isinstance(timeout, int) or not 5 <= timeout <= 60:
            raise ValueError("timeout is outside reviewed bounds")
        if not isinstance(max_bytes, int) or not 1 <= max_bytes <= 4 * 1024 * 1024:
            raise ValueError("byte cap is outside reviewed bounds")

        provider_request = urllib.request.Request(
            SOURCE_URL,
            headers={
                "Accept": "application/json",
                "User-Agent": f"MarketRadar/0.2 ({contact})",
            },
            method="GET",
        )
        with urllib.request.urlopen(provider_request, timeout=timeout) as response:
            if response.status != 200:
                raise ValueError("SEC returned a non-success status")
            content_type = response.headers.get_content_type()
            if content_type not in {"application/json", "text/plain"}:
                raise ValueError("SEC returned an unexpected content type")
            payload = response.read(max_bytes + 1)
        if not payload or len(payload) > max_bytes:
            raise ValueError("SEC payload is empty or exceeds the configured cap")
        sys.stdout.buffer.write(payload)
        return 0
    except (ValueError, json.JSONDecodeError, urllib.error.URLError, TimeoutError):
        print("SEC security-master refresh failed safely", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
