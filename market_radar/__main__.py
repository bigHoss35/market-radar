from __future__ import annotations

import argparse
import json
import os
import secrets
import webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from .config import Config, ConfigError
from .core import Radar, RadarError, Store
from .sec import Edgar

STATIC = Path(__file__).parent / "static"
ROOT = Path(__file__).resolve().parent.parent


def make_handler(radar, token):
    config = radar.config
    edgar = Edgar(config)
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):
            # Do not log inputs or request headers.
            pass

        def respond(self, data, status=200, ctype="application/json"):
            if not isinstance(data, bytes):
                data = json.dumps(data, allow_nan=False).encode()
            self.send_response(status)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Referrer-Policy", "no-referrer")
            self.send_header("Content-Security-Policy", "default-src 'self'; style-src 'self'; script-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'")
            self.end_headers()
            self.wfile.write(data)

        def allowed(self):
            # Prevent DNS rebinding from a remote page to loopback.
            host = self.headers.get("Host", "")
            return host == f"127.0.0.1:{self.server.server_port}"

        def do_GET(self):
            if not self.allowed():
                return self.respond({"error": "Local host only."}, 403)
            request = urlsplit(self.path)
            route = request.path
            static = {"/": ("index.html", "text/html; charset=utf-8"),
                      "/app.js": ("app.js", "text/javascript; charset=utf-8"),
                      "/style.css": ("style.css", "text/css; charset=utf-8")}
            if route in static:
                file, ctype = static[route]
                data = (STATIC / file).read_bytes()
                if route == "/":
                    data = data.replace(b"__TOKEN__", token.encode())
                return self.respond(data, ctype=ctype)
            try:
                if route == "/api/state":
                    scanner = config.section("scanner")
                    sources = config.section("sources")["alpaca"]
                    scoring = config.section("scoring")
                    return self.respond({"connected": radar.client is not None, "feed": radar.feed,
                                         "watchlist": " ".join(scanner["default_symbols"]),
                                         "include_movers": scanner["include_movers_by_default"],
                                         "ui": config.section("app")["ui"],
                                         "feeds": sources["allowed_feeds"],
                                         "large_move_threshold": scoring["large_move_threshold_percent"],
                                         "paper_risk": config.section("paper_risk"),
                                         "latest": radar.store.latest("scan")})
                if route == "/api/history":
                    return self.respond(radar.store.history(config.section("app")["storage"]["history_limit"]))
                if route == "/api/config":
                    if self.headers.get("X-Radar-Token") != token:
                        return self.respond({"error": "Forbidden."}, 403)
                    return self.respond({"sections": config.all(), "invariants": config.invariants()})
                if route == "/api/replay":
                    if self.headers.get("X-Radar-Token") != token:
                        return self.respond({"error": "Forbidden."}, 403)
                    query = parse_qs(request.query)
                    as_of = query.get("as_of", [None])[0]
                    limit = config.section("app")["storage"]["replay_limit"]
                    return self.respond(radar.store.replay(as_of, limit))
                if route == "/api/portfolio":
                    if self.headers.get("X-Radar-Token") != token:
                        return self.respond({"error": "Forbidden."}, 403)
                    return self.respond(radar.portfolio())
                return self.respond({"error": "Not found."}, 404)
            except (RadarError, ConfigError) as e:
                return self.respond({"error": str(e)}, 400)

        def do_POST(self):
            if not self.allowed() or self.headers.get("X-Radar-Token") != token:
                return self.respond({"error": "Forbidden."}, 403)
            origin = self.headers.get("Origin")
            if origin and origin != f"http://127.0.0.1:{self.server.server_port}":
                return self.respond({"error": "Cross-origin requests are prohibited."}, 403)
            try:
                length = int(self.headers.get("Content-Length", 0))
                maximum = config.section("app")["server"]["max_request_bytes"]
                if not 0 < length <= maximum:
                    raise RadarError("Invalid request size.")
                body = json.loads(self.rfile.read(length))
                if not isinstance(body, dict):
                    raise RadarError("Invalid request.")
                route = urlsplit(self.path).path
                if route == "/api/connect":
                    result = radar.connect(str(body.get("key", "")), str(body.get("secret", "")), body.get("feed"))
                elif route == "/api/disconnect":
                    radar.disconnect()
                    result = {"connected": False}
                elif route == "/api/scan":
                    default_symbols = " ".join(config.section("scanner")["default_symbols"])
                    result = radar.scan(str(body.get("watchlist", default_symbols)), bool(body.get("movers")))
                elif route == "/api/order":
                    result = radar.submit(body)
                elif route == "/api/sec":
                    result = edgar.lookup(str(body.get("symbol", "")), str(body.get("contact", "")))
                    radar.store.record("sec_lookup", result)
                    radar.store.record_sec_evidence(result)
                elif route == "/api/note":
                    message = str(body.get("note", "")).strip()
                    max_note = config.section("app")["notes"]["max_characters"]
                    if not message or len(message) > max_note:
                        raise RadarError(f"Enter a note of 1–{max_note:,} characters.")
                    symbol = str(body.get("symbol", "")).strip().upper()[:10]
                    result = {"id": radar.store.record("research_note", {"symbol": symbol, "note": message})}
                elif route == "/api/config":
                    section = str(body.get("section", ""))
                    if (section == "sources" and radar.client is not None
                            and radar.feed not in body.get("values", {}).get("alpaca", {}).get("allowed_feeds", [])):
                        raise ConfigError("Disconnect the paper account before removing its active market feed.")
                    result = {"section": section, "values": config.update(section, body.get("values")),
                              "restart_required": section == "app"}
                else:
                    return self.respond({"error": "Not found."}, 404)
                return self.respond(result)
            except (ValueError, RadarError, ArithmeticError) as e:
                message = str(e) if isinstance(e, (RadarError, ConfigError)) else "Invalid input."
                return self.respond({"error": message}, 400)
            except Exception:
                return self.respond({"error": "Unexpected failure. No retry was performed."}, 500)

    return Handler


def main():
    folder = ROOT / ".radar"
    folder.mkdir(mode=0o700, exist_ok=True)
    try:
        config = Config(user_dir=folder / "config")
    except ConfigError as exc:
        raise SystemExit(f"Configuration error: {exc}") from None
    parser = argparse.ArgumentParser(description="Local-only market research and paper-trading radar")
    parser.add_argument("--port", type=int, default=config.section("app")["server"]["default_port"])
    parser.add_argument("--no-browser", action="store_true")
    args = parser.parse_args()
    token = secrets.token_urlsafe(32)
    radar = Radar(Store(folder / "radar.sqlite3"), config)
    key, secret = os.environ.get("APCA_API_KEY_ID"), os.environ.get("APCA_API_SECRET_KEY")
    if key and secret:
        try:
            default_feed = config.section("sources")["alpaca"]["default_feed"]
            radar.connect(key, secret, os.environ.get("RADAR_FEED", default_feed))
        except RadarError as e:
            print(f"Paper credentials not connected: {e}")
    server = ThreadingHTTPServer(("127.0.0.1", args.port), make_handler(radar, token))
    url = f"http://127.0.0.1:{server.server_port}"
    print(f"Market Radar running at {url}. Press Ctrl-C to stop. Real-money trading unavailable.", flush=True)
    if not args.no_browser:
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\nMarket Radar stopped.")
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
