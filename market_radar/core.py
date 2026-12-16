from __future__ import annotations

import json
import hashlib
import math
import re
import sqlite3
import threading
import uuid
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
from decimal import Decimal, InvalidOperation
from pathlib import Path
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode, quote
from urllib.request import Request, build_opener, HTTPRedirectHandler
from .config import Config

PAPER = "https://paper-api.alpaca.markets"
DATA = "https://data.alpaca.markets"
SYMBOL_RE = re.compile(r"^[A-Z][A-Z0-9.]{0,9}$")
UTC = timezone.utc
DEFAULT_CONFIG = Config(user_dir=False)


class RadarError(Exception):
    pass


def utcnow() -> datetime:
    return datetime.now(UTC)


def stamp() -> str:
    return utcnow().isoformat()


def number(value: Any) -> float | None:
    try:
        x = float(value)
        return x if math.isfinite(x) else None
    except (ValueError, TypeError, OverflowError):
        return None


def decimal(value: Any) -> Decimal:
    try:
        result = Decimal(str(value))
        if not result.is_finite():
            raise InvalidOperation()
        return result
    except (InvalidOperation, ValueError, TypeError):
        raise RadarError("Enter a valid number.") from None


def symbols(text: str, maximum=None) -> list[str]:
    maximum = maximum or DEFAULT_CONFIG.section("scanner")["max_symbols"]
    values = list(dict.fromkeys(re.split(r"[\s,]+", text.strip().upper())))
    if not values or len(values) > maximum or any(not SYMBOL_RE.fullmatch(v) for v in values):
        raise RadarError(f"Enter 1–{maximum} US stock symbols, separated by spaces or commas.")
    return values


def elapsed(timestamp: str | None) -> float | None:
    try:
        return (utcnow() - datetime.fromisoformat(timestamp.replace("Z", "+00:00"))).total_seconds()
    except (AttributeError, TypeError, ValueError):
        return None


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise HTTPError(req.full_url, code, "Redirect rejected", headers, fp)


class Client:
    """Fixed HTTPS destinations. No live-trading order endpoint exists."""
    def __init__(self, key: str, secret: str, config=None):
        self.config = config or DEFAULT_CONFIG
        self.headers = {"APCA-API-KEY-ID": key, "APCA-API-SECRET-KEY": secret,
                        "Accept": "application/json"}

    def request(self, base: str, path: str, params=None, body=None, method="GET"):
        if base not in {PAPER, DATA} or not path.startswith("/"):
            raise RadarError("Unexpected endpoint.")
        url = base + path + ("?" + urlencode(params) if params else "")
        headers = self.headers.copy()
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            headers["Content-Type"] = "application/json"
        try:
            timeout = self.config.section("sources")["alpaca"]["request_timeout_seconds"]
            with build_opener(NoRedirect()).open(Request(url, data=data, headers=headers, method=method), timeout=timeout) as res:
                raw = res.read()
                return json.loads(raw) if raw else {}
        except HTTPError as e:
            if e.code == 401:
                msg = "Credentials rejected. Generate paper-account API keys and reconnect."
            elif e.code == 403:
                msg = "Access denied; this endpoint may require a market-data entitlement."
            elif e.code == 429:
                msg = "Provider rate limit; wait before scanning again."
            else:
                msg = f"Provider returned HTTP {e.code}."
            raise RadarError(msg) from None
        except (URLError, TimeoutError, OSError, ValueError):
            raise RadarError("Provider connection failed or response was invalid. Check connectivity.") from None

    def account(self):
        return self.request(PAPER, "/v2/account")

    def positions(self):
        return self.request(PAPER, "/v2/positions")

    def orders(self, status="all"):
        limit = self.config.section("sources")["alpaca"]["orders_limit"]
        return self.request(PAPER, "/v2/orders", {"status": status, "limit": limit})

    def clock(self):
        return self.request(PAPER, "/v2/clock")

    def asset(self, symbol):
        return self.request(PAPER, "/v2/assets/" + quote(symbol, safe=""))

    def snapshots(self, values, feed):
        return self.request(DATA, "/v2/stocks/snapshots", {"symbols": ",".join(values), "feed": feed})

    def movers(self):
        top = self.config.section("sources")["alpaca"]["movers_limit"]
        return self.request(DATA, "/v1beta1/screener/stocks/movers", {"top": top})

    def news(self, values):
        settings = self.config.section("sources")["alpaca"]
        return self.request(DATA, "/v1beta1/news", {
            "symbols": ",".join(values), "limit": settings["news_limit"], "sort": "desc",
            "start": (utcnow() - timedelta(hours=settings["news_lookback_hours"])).isoformat(),
            "include_content": "false"})

    def order(self, body):
        return self.request(PAPER, "/v2/orders", body=body, method="POST")


class Store:
    def __init__(self, path: Path):
        self.path = path
        path.parent.mkdir(parents=True, exist_ok=True)
        with self.open() as c:
            c.execute("CREATE TABLE IF NOT EXISTS events "
                      "(id INTEGER PRIMARY KEY, at TEXT NOT NULL, kind TEXT NOT NULL, payload TEXT NOT NULL)")
            c.execute("CREATE TABLE IF NOT EXISTS observations ("
                      "id INTEGER PRIMARY KEY, observation_key TEXT NOT NULL UNIQUE, "
                      "source TEXT NOT NULL, kind TEXT NOT NULL, subject_type TEXT NOT NULL, "
                      "subject_id TEXT NOT NULL, symbol TEXT, occurred_at TEXT, published_at TEXT, "
                      "first_seen_at TEXT NOT NULL, source_url TEXT, payload TEXT NOT NULL)")
            c.execute("CREATE TABLE IF NOT EXISTS observation_receipts ("
                      "id INTEGER PRIMARY KEY, observation_id INTEGER NOT NULL, fetched_at TEXT NOT NULL, "
                      "FOREIGN KEY(observation_id) REFERENCES observations(id), "
                      "UNIQUE(observation_id, fetched_at))")
            c.execute("CREATE TABLE IF NOT EXISTS derived_claims ("
                      "id INTEGER PRIMARY KEY, claim_key TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, "
                      "subject_type TEXT NOT NULL, subject_id TEXT NOT NULL, symbol TEXT, "
                      "computed_at TEXT NOT NULL, method TEXT NOT NULL, observation_ids TEXT NOT NULL, "
                      "payload TEXT NOT NULL)")
            c.execute("CREATE INDEX IF NOT EXISTS observations_first_seen "
                      "ON observations(first_seen_at, id)")
            c.execute("CREATE INDEX IF NOT EXISTS receipts_fetched "
                      "ON observation_receipts(fetched_at, id)")
            c.execute("CREATE INDEX IF NOT EXISTS claims_computed "
                      "ON derived_claims(computed_at, id)")
            for table in ("observations", "observation_receipts", "derived_claims"):
                c.execute(f"CREATE TRIGGER IF NOT EXISTS {table}_no_update BEFORE UPDATE ON {table} "
                          f"BEGIN SELECT RAISE(ABORT, '{table} are immutable'); END")
                c.execute(f"CREATE TRIGGER IF NOT EXISTS {table}_no_delete BEFORE DELETE ON {table} "
                          f"BEGIN SELECT RAISE(ABORT, '{table} are immutable'); END")

    @contextmanager
    def open(self):
        connection = sqlite3.connect(self.path, timeout=10)
        connection.row_factory = sqlite3.Row
        connection.execute("PRAGMA foreign_keys=ON")
        try:
            yield connection
            connection.commit()
        except Exception:
            connection.rollback()
            raise
        finally:
            connection.close()

    def record(self, kind, payload):
        with self.open() as c:
            return c.execute("INSERT INTO events(at,kind,payload) VALUES (?,?,?)",
                             (stamp(), kind, json.dumps(payload, allow_nan=False))).lastrowid

    def history(self, limit=60):
        with self.open() as c:
            rows = c.execute("SELECT * FROM events ORDER BY id DESC LIMIT ?", (limit,)).fetchall()
        return [{"id": r["id"], "at": r["at"], "kind": r["kind"], "payload": json.loads(r["payload"])}
                for r in rows]

    def latest(self, kind):
        with self.open() as c:
            row = c.execute("SELECT payload FROM events WHERE kind=? ORDER BY id DESC LIMIT 1", (kind,)).fetchone()
        return json.loads(row["payload"]) if row else None

    def has_order(self, client_id):
        with self.open() as c:
            rows = c.execute("SELECT payload FROM events WHERE kind='paper_order_intent'").fetchall()
        return any(json.loads(r["payload"]).get("client_order_id") == client_id for r in rows)

    @staticmethod
    def _json(value):
        return json.dumps(value, allow_nan=False, sort_keys=True, separators=(",", ":"))

    @classmethod
    def _key(cls, *values):
        return hashlib.sha256(cls._json(values).encode()).hexdigest()

    def record_observation(self, *, source, kind, subject_type, subject_id, payload,
                           fetched_at, symbol=None, occurred_at=None, published_at=None,
                           source_url=None):
        """Store immutable evidence and a receipt for every time it was fetched."""
        payload_json = self._json(payload)
        observation_key = self._key(source, kind, subject_type, subject_id, symbol,
                                    occurred_at, published_at, source_url, payload)
        with self.open() as c:
            c.execute("INSERT OR IGNORE INTO observations("
                      "observation_key,source,kind,subject_type,subject_id,symbol,occurred_at,"
                      "published_at,first_seen_at,source_url,payload) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                      (observation_key, source, kind, subject_type, subject_id, symbol,
                       occurred_at, published_at, fetched_at, source_url, payload_json))
            row = c.execute("SELECT id FROM observations WHERE observation_key=?",
                            (observation_key,)).fetchone()
            c.execute("INSERT OR IGNORE INTO observation_receipts(observation_id,fetched_at) "
                      "VALUES (?,?)", (row["id"], fetched_at))
            return row["id"]

    def record_claim(self, *, kind, subject_type, subject_id, computed_at, method,
                     observation_ids, payload, symbol=None):
        """Store a derived claim separately from the source observations supporting it."""
        inputs = sorted(set(int(value) for value in observation_ids))
        payload_json = self._json(payload)
        claim_key = self._key(kind, subject_type, subject_id, symbol, computed_at,
                              method, inputs, payload)
        with self.open() as c:
            c.execute("INSERT OR IGNORE INTO derived_claims("
                      "claim_key,kind,subject_type,subject_id,symbol,computed_at,method,"
                      "observation_ids,payload) VALUES (?,?,?,?,?,?,?,?,?)",
                      (claim_key, kind, subject_type, subject_id, symbol, computed_at, method,
                       self._json(inputs), payload_json))
            return c.execute("SELECT id FROM derived_claims WHERE claim_key=?",
                             (claim_key,)).fetchone()["id"]

    def record_scan_evidence(self, result):
        """Split a provider scan into observations and versioned priority claims."""
        if result.get("mode") == "demo":
            return
        fetched_at = result["at"]
        for row in result.get("rows", []):
            symbol = row["symbol"]
            subject_id = "ticker:" + symbol
            input_ids = [self.record_observation(
                source=row.get("source", "Alpaca"), kind="equity_trade",
                subject_type="security", subject_id=subject_id, symbol=symbol,
                occurred_at=row.get("trade_at"), fetched_at=fetched_at,
                payload={"price": row.get("price"), "feed": row.get("feed")}),
                self.record_observation(
                source=row.get("source", "Alpaca"), kind="equity_quote",
                subject_type="security", subject_id=subject_id, symbol=symbol,
                occurred_at=row.get("quote_at"), fetched_at=fetched_at,
                payload={"bid": row.get("bid"), "ask": row.get("ask"),
                         "feed": row.get("feed")}),
                self.record_observation(
                source=row.get("source", "Alpaca"), kind="equity_snapshot",
                subject_type="security", subject_id=subject_id, symbol=symbol,
                fetched_at=fetched_at,
                payload={"prior_close": row.get("prior_close"), "volume": row.get("volume"),
                         "prior_volume": row.get("prior_volume"), "feed": row.get("feed")})]
            for article in row.get("articles", []):
                input_ids.append(self.record_observation(
                    source=article.get("source") or "Unknown news source", kind="news_article",
                    subject_type="security", subject_id=subject_id, symbol=symbol,
                    published_at=article.get("created_at"), fetched_at=fetched_at,
                    source_url=article.get("url") or None,
                    payload={"headline": article.get("headline", "")}))
            self.record_claim(
                kind="investigation_priority", subject_type="security",
                subject_id=subject_id, symbol=symbol, computed_at=fetched_at,
                method=row.get("priority_method", "transparent-priority-v1"), observation_ids=input_ids,
                payload={"score": row.get("score"), "reasons": row.get("reasons", []),
                         "flags": row.get("flags", []), "tags": row.get("tags", []),
                         "change": row.get("change"),
                         "volume_fraction": row.get("volume_fraction"),
                         "spread": row.get("spread"),
                         "scoring_config": result.get("scoring_config"),
                         "paper_risk_config": result.get("paper_risk_config")})

    def record_sec_evidence(self, result):
        """Preserve SEC filings and facts as issuer observations with source links."""
        fetched_at = result["at"]
        subject_id = f"cik:{int(result['cik']):010d}"
        symbol = result.get("symbol")
        for filing in result.get("filings", []):
            self.record_observation(
                source="SEC EDGAR", kind="filing", subject_type="issuer",
                subject_id=subject_id, symbol=symbol,
                occurred_at=filing.get("report_date"),
                published_at=filing.get("accepted_at") or filing.get("filed"),
                fetched_at=fetched_at, source_url=filing.get("url"), payload=filing)
        for fact in result.get("financials", []):
            self.record_observation(
                source="SEC Company Facts", kind="annual_financial_fact",
                subject_type="issuer", subject_id=subject_id, symbol=symbol,
                occurred_at=fact.get("end"), published_at=fact.get("filed"),
                fetched_at=fetched_at, source_url=fact.get("url"), payload=fact)

    @staticmethod
    def _as_of(value):
        if value is None:
            return stamp()
        try:
            parsed = datetime.fromisoformat(str(value).replace("Z", "+00:00"))
            if parsed.tzinfo is None:
                raise ValueError()
            return parsed.astimezone(UTC).isoformat()
        except (TypeError, ValueError):
            raise RadarError("Replay time must be an ISO 8601 timestamp with a timezone.") from None

    def replay(self, as_of=None, limit=250):
        """Return only evidence first seen and claims computed by the cutoff time."""
        cutoff = self._as_of(as_of)
        limit = max(1, min(int(limit), 1000))
        with self.open() as c:
            observation_count = c.execute(
                "SELECT count(*) AS n FROM observations WHERE first_seen_at<=?", (cutoff,)).fetchone()["n"]
            claim_count = c.execute(
                "SELECT count(*) AS n FROM derived_claims WHERE computed_at<=?", (cutoff,)).fetchone()["n"]
            observations = c.execute(
                "SELECT o.*, (SELECT max(fetched_at) FROM observation_receipts r "
                "WHERE r.observation_id=o.id AND r.fetched_at<=?) AS last_fetched_at "
                "FROM observations o WHERE o.first_seen_at<=? "
                "ORDER BY o.first_seen_at DESC,o.id DESC LIMIT ?", (cutoff, cutoff, limit)).fetchall()
            claims = c.execute(
                "SELECT * FROM derived_claims WHERE computed_at<=? "
                "ORDER BY computed_at DESC,id DESC LIMIT ?", (cutoff, limit)).fetchall()
        observation_fields = ("id", "source", "kind", "subject_type", "subject_id", "symbol",
                              "occurred_at", "published_at", "first_seen_at", "last_fetched_at",
                              "source_url")
        return {
            "as_of": cutoff, "generated_at": stamp(),
            "semantics": "Includes only observations first seen and claims computed by as_of.",
            "observation_count": observation_count, "claim_count": claim_count,
            "observations": [{**{key: row[key] for key in observation_fields},
                              "payload": json.loads(row["payload"])} for row in observations],
            "claims": [{**{key: row[key] for key in ("id", "kind", "subject_type", "subject_id",
                         "symbol", "computed_at", "method")},
                        "observation_ids": json.loads(row["observation_ids"]),
                        "payload": json.loads(row["payload"])} for row in claims]}


def classify(headline, config=None):
    keywords = (config or DEFAULT_CONFIG).section("scoring")["keywords"]
    lower = headline.lower()
    return [label for label, terms in keywords.items() if any(t in lower for t in terms)]


def normalize(symbol, snap, articles, feed, source="Alpaca", config=None):
    config = config or DEFAULT_CONFIG
    scoring = config.section("scoring")
    risk = config.section("paper_risk")
    trade = snap.get("latestTrade") or {}
    daily = snap.get("dailyBar") or {}
    previous = snap.get("prevDailyBar") or {}
    q = snap.get("latestQuote") or {}
    p = number(trade.get("p"))
    prev = number(previous.get("c"))
    vol, prev_vol = number(daily.get("v")), number(previous.get("v"))
    bp, ap = number(q.get("bp")), number(q.get("ap"))
    move = 100*(p/prev-1) if p is not None and prev and prev > 0 else None
    vol_fraction = vol/prev_vol if vol is not None and prev_vol and prev_vol > 0 else None
    spread = 100*(ap-bp)/((ap+bp)/2) if ap and bp and ap >= bp > 0 else None
    tags = list(dict.fromkeys(tag for n in articles for tag in classify(n.get("headline", ""), config)))
    flags = []
    if p is not None and p < risk["minimum_price_usd"]:
        flags.append(f"Below ${risk['minimum_price_usd']:g}")
    if spread is None or spread > risk["maximum_spread_percent"]:
        flags.append("Wide/unavailable spread")
    if source != "Demo" and feed != "sip":
        flags.append("Limited or delayed feed")
    age = elapsed(trade.get("t"))
    if source != "Demo" and (age is None or age > risk["stale_trade_seconds"]
                             or age < -risk["maximum_future_skew_seconds"]):
        flags.append("Stale/unavailable trade")
    if "Capital / dilution" in tags:
        flags.append("Review dilution / financing")
    # A transparent investigation priority, not a prediction or a buy signal.
    reasons = []
    score = 0
    points = scoring["points"]
    if move is not None and abs(move) >= scoring["move_threshold_percent"]:
        score += points["move"]
        reasons.append(f"Day move ≥ {scoring['move_threshold_percent']:g}% (absolute)")
    if move is not None and abs(move) >= scoring["large_move_threshold_percent"]:
        score += points["large_move"]
        reasons.append(f"Day move ≥ {scoring['large_move_threshold_percent']:g}% (absolute)")
    if vol_fraction is not None and vol_fraction >= scoring["volume_ratio_threshold"]:
        score += points["volume"]
        reasons.append(f"Cumulative / prior full-day volume ≥ {scoring['volume_ratio_threshold']:g}×")
    if articles:
        score += points["recent_news"]
        reasons.append("Recent news")
    if any(t in tags for t in scoring["catalyst_tags"]):
        score += points["catalyst"]
        reasons.append("Headline matches a catalyst keyword")
    return {"symbol": symbol, "price": p, "prior_close": prev, "change": move,
            "volume": vol, "prior_volume": prev_vol, "volume_fraction": vol_fraction,
            "spread": spread, "trade_at": trade.get("t"), "quote_at": q.get("t"),
            "bid": bp, "ask": ap, "score": score, "reasons": reasons, "flags": flags,
            "articles": articles[:config.section("sources")["alpaca"]["articles_per_symbol_limit"]],
            "tags": tags, "source": source, "feed": feed,
            "priority_method": ("transparent-priority-v1:score-" + config.fingerprint("scoring")
                                + ":risk-" + config.fingerprint("paper_risk"))}


def demo_scan(config=None):
    config = config or DEFAULT_CONFIG
    # Fictional symbols/prices, intentionally not mapped to securities.
    demo = config.section("demo")
    rows = []
    for example in demo["examples"]:
        sym, price, prior = example["symbol"], example["price"], example["prior_close"]
        v, pv, headline = example["volume"], example["prior_volume"], example["headline"]
        snapshot = {"latestTrade": {"p": price, "t": stamp()},
                    "latestQuote": {"bp": price*.997, "ap": price*1.003, "t": stamp()},
                    "dailyBar": {"v": v}, "prevDailyBar": {"c": prior, "v": pv}}
        articles = [{"headline": headline, "source": "Fictional demo", "created_at": stamp(), "url": ""}] if headline else []
        rows.append(normalize(sym, snapshot, articles, "synthetic", "Demo", config))
    return {"at": stamp(), "mode": "demo", "feed": "synthetic",
            "scoring_config": config.section("scoring"),
            "paper_risk_config": config.section("paper_risk"),
            "rows": sorted(rows, key=lambda x: -x["score"]),
            "warnings": [demo["warning"]]}


class Radar:
    def __init__(self, store, config=None):
        self.store = store
        self.config = config or DEFAULT_CONFIG
        self.client = None
        self.feed = self.config.section("sources")["alpaca"]["default_feed"]
        self.lock = threading.RLock()

    def connect(self, key, secret, feed):
        allowed_feeds = self.config.section("sources")["alpaca"]["allowed_feeds"]
        if not key or not secret or feed not in allowed_feeds:
            raise RadarError("Provide paper API credentials and a valid feed.")
        candidate = Client(key.strip(), secret.strip(), self.config)
        account = candidate.account()  # paper endpoint verification before activation
        with self.lock:
            self.client, self.feed = candidate, feed
        return {"connected": True, "status": account.get("status"), "feed": feed}

    def disconnect(self):
        with self.lock:
            self.client = None

    def scan(self, watchlist, include_movers):
        with self.lock:
            if not self.client:
                return demo_scan(self.config)
            client, feed = self.client, self.feed
            scanner = self.config.section("scanner")
            values = symbols(watchlist, scanner["max_symbols"])
            warnings = []
            movers = None
            if include_movers:
                try:
                    movers = client.movers()
                    values = list(dict.fromkeys(values + [m["symbol"] for m in movers.get("gainers", [])
                              if SYMBOL_RE.fullmatch(m.get("symbol", ""))]))[:scanner["max_symbols"]]
                    warnings.append("Market movers use SIP leaderboard data; the snapshots below use the selected feed.")
                except RadarError as e:
                    warnings.append(f"Market-wide movers unavailable: {e} Scanning watchlist only.")
            snapshots = client.snapshots(values, feed)
            try:
                news = client.news(values)
                articles = news.get("news", [])
                if news.get("next_page_token"):
                    limit = self.config.section("sources")["alpaca"]["news_limit"]
                    warnings.append(f"News is limited to the first {limit} articles; there may be more.")
            except RadarError as e:
                warnings.append(f"News unavailable: {e}")
                articles = []
            rows = []
            for symbol in values:
                if not snapshots.get(symbol):
                    warnings.append(f"No snapshot returned for {symbol}.")
                    continue
                relevant = [{"headline": n.get("headline", ""), "source": n.get("source", ""),
                             "created_at": n.get("created_at"), "url": n.get("url", "")}
                            for n in articles if symbol in (n.get("symbols") or [])]
                rows.append(normalize(symbol, snapshots[symbol], relevant, feed, config=self.config))
            result = {"at": stamp(), "mode": "paper-connected", "feed": feed,
                      "scoring_config": self.config.section("scoring"),
                      "paper_risk_config": self.config.section("paper_risk"),
                      "rows": sorted(rows, key=lambda x: -x["score"]), "warnings": warnings,
                      "watchlist": values}
            self.store.record("scan", result)
            self.store.record_scan_evidence(result)
            return result

    def portfolio(self):
        if not self.client:
            return {"connected": False, "positions": [], "orders": []}
        with self.lock:
            account = self.client.account()
            return {"connected": True,
                    "account": {k: account.get(k) for k in ("status", "cash", "equity", "buying_power")},
                    "positions": [{k: p.get(k) for k in ("symbol", "qty", "market_value", "avg_entry_price", "current_price", "unrealized_pl")} for p in self.client.positions()],
                    "orders": [{k: o.get(k) for k in ("id", "symbol", "side", "qty", "limit_price", "status", "filled_qty", "filled_avg_price", "submitted_at")} for o in self.client.orders()]}

    def submit(self, payload):
        # Explicit, per-order approval; no automatic orders or retry on uncertain outcomes.
        risk = self.config.section("paper_risk")
        max_ticket = Decimal(str(risk["max_ticket_usd"]))
        max_exposure = Decimal(str(risk["max_total_exposure_usd"]))
        max_symbol = Decimal(str(risk["max_symbol_exposure_usd"]))
        if payload.get("confirm") != "PAPER":
            raise RadarError("Type PAPER to confirm this simulated order.")
        sym = symbols(str(payload.get("symbol", "")), self.config.section("scanner")["max_symbols"])
        if len(sym) != 1:
            raise RadarError("One symbol per order.")
        symbol = sym[0]
        side = payload.get("side")
        if side not in {"buy", "sell"}:
            raise RadarError("Choose buy or sell.")
        qty, limit = decimal(payload.get("qty")), decimal(payload.get("limit"))
        if qty <= 0 or qty != qty.quantize(Decimal("1")) or limit < Decimal("0.01") or limit != limit.quantize(Decimal(".01")):
            raise RadarError("Use a positive whole-share quantity and a cent-denominated limit price.")
        if side == "buy" and qty * limit > max_ticket:
            raise RadarError(f"Paper buy limit is ${max_ticket:g} per order.")
        client_id = str(payload.get("client_id", ""))
        try:
            client_id = "radar-" + str(uuid.UUID(client_id))
        except (ValueError, AttributeError):
            raise RadarError("Invalid order request ID.") from None
        with self.lock:
            if not self.client:
                raise RadarError("Connect an Alpaca paper account first. Demo mode cannot place orders.")
            if self.store.has_order(client_id):
                raise RadarError("This request was already attempted. Check the paper order history before trying again.")
            c = self.client
            if not c.clock().get("is_open"):
                raise RadarError("Paper orders are enabled only during regular market hours.")
            account = c.account()
            if account.get("status") != "ACTIVE" or account.get("trading_blocked") or account.get("account_blocked"):
                raise RadarError("Paper account is not ready for orders.")
            asset = c.asset(symbol)
            if asset.get("class") != "us_equity" or not asset.get("tradable"):
                raise RadarError("Only tradable US equities are enabled.")
            positions = c.positions()
            opened = c.orders("open")
            if opened:
                raise RadarError("An open paper order exists. Wait for it to resolve or cancel it in Alpaca.")
            held = next((p for p in positions if p.get("symbol") == symbol), None)
            if side == "sell":
                if not held or qty > decimal(held.get("qty", 0)):
                    raise RadarError("Sell quantity exceeds long shares held. Shorting is disabled.")
            else:
                if any(decimal(p.get("qty", 0)) < 0 for p in positions):
                    raise RadarError("Existing short positions must be closed before buying.")
                # Count all account exposure, not just this app's own orders.
                exposure = sum(abs(decimal(p.get("market_value", 0))) for p in positions)
                same = abs(decimal(held.get("market_value", 0))) if held else Decimal(0)
                if exposure + qty*limit > max_exposure or same + qty*limit > max_symbol:
                    raise RadarError(f"Paper exposure cap exceeded (${max_exposure:g} total, "
                                     f"${max_symbol:g} per symbol).")
                if qty*limit > decimal(account.get("cash", 0)):
                    raise RadarError("Insufficient paper cash; margin is disabled.")
                snapshot = c.snapshots([symbol], self.feed).get(symbol, {})
                row = normalize(symbol, snapshot, [], self.feed, config=self.config)
                age = elapsed(row["quote_at"])
                if (self.feed == "delayed_sip" or age is None
                        or not -risk["maximum_future_skew_seconds"] <= age <= risk["maximum_quote_age_seconds"]):
                    raise RadarError("Fresh non-delayed quote required for paper buys.")
                if (row["price"] is None or row["price"] < risk["minimum_price_usd"]
                        or row["spread"] is None or row["spread"] > risk["maximum_spread_percent"]):
                    raise RadarError(f"Paper buy blocked: price below ${risk['minimum_price_usd']:g} "
                                     f"or spread unavailable/above {risk['maximum_spread_percent']:g}%.")
                multiplier = Decimal(1) + Decimal(str(risk["maximum_limit_over_ask_percent"])) / Decimal(100)
                if limit > Decimal(str(row["ask"])) * multiplier:
                    raise RadarError("Limit exceeds the configured maximum above the observed ask.")
            body = {"symbol": symbol, "side": side, "qty": str(qty), "type": "limit",
                    "time_in_force": "day", "limit_price": str(limit), "extended_hours": False,
                    "client_order_id": client_id}
            self.store.record("paper_order_intent", body)
            try:
                result = c.order(body)
            except RadarError as exc:
                self.store.record("paper_order_uncertain", {"client_order_id": client_id, "message": str(exc)})
                raise RadarError("Order outcome not confirmed. Do not retry blindly; inspect Alpaca paper orders.") from exc
            receipt = {k: result.get(k) for k in ("id", "client_order_id", "symbol", "status", "qty", "filled_qty", "limit_price", "side")}
            self.store.record("paper_order_receipt", receipt)
            return receipt
