"""Validated runtime configuration stored as JSON-compatible YAML 1.2."""
from __future__ import annotations

import copy
import hashlib
import json
import os
import re
import tempfile
import threading
from pathlib import Path
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

SECTIONS = ("app", "scanner", "scoring", "paper_risk", "sources", "demo")
SYMBOL_RE = re.compile(r"^[A-Z][A-Z0-9.]{0,9}$")
SENSITIVE_KEYS = {"api_key", "key", "password", "secret", "token"}


class ConfigError(ValueError):
    pass


def _number(value, label, low, high, *, integer=False):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ConfigError(f"{label} must be a number.")
    if integer and not isinstance(value, int):
        raise ConfigError(f"{label} must be a whole number.")
    if not low <= value <= high:
        raise ConfigError(f"{label} must be between {low} and {high}.")


def _strings(value, label, *, nonempty=True):
    if not isinstance(value, list) or (nonempty and not value) or any(
            not isinstance(item, str) or not item.strip() for item in value):
        raise ConfigError(f"{label} must be a list of non-empty strings.")


def _reject_sensitive(value, path=""):
    if isinstance(value, dict):
        for key, child in value.items():
            if str(key).lower() in SENSITIVE_KEYS:
                raise ConfigError("Credentials and secrets cannot be stored in configuration.")
            _reject_sensitive(child, path + "." + str(key))
    elif isinstance(value, list):
        for child in value:
            _reject_sensitive(child, path)


def validate(section, data):
    if section not in SECTIONS or not isinstance(data, dict):
        raise ConfigError("Unknown or invalid configuration section.")
    _reject_sensitive(data)
    if data.get("version") != 1:
        raise ConfigError(f"{section}.version must be 1.")
    if section == "app":
        _number(data.get("server", {}).get("default_port"), "app.server.default_port", 1024, 65535, integer=True)
        _number(data.get("server", {}).get("max_request_bytes"), "app.server.max_request_bytes", 10000, 50000, integer=True)
        _number(data.get("storage", {}).get("history_limit"), "app.storage.history_limit", 1, 1000, integer=True)
        _number(data.get("storage", {}).get("replay_limit"), "app.storage.replay_limit", 1, 1000, integer=True)
        _number(data.get("notes", {}).get("max_characters"), "app.notes.max_characters", 1, 4000, integer=True)
        _number(data.get("ui", {}).get("refresh_seconds"), "app.ui.refresh_seconds", 15, 3600, integer=True)
        _number(data.get("ui", {}).get("display_item_limit"), "app.ui.display_item_limit", 1, 100, integer=True)
        timezone = data.get("ui", {}).get("timezone")
        try:
            ZoneInfo(timezone)
        except (TypeError, ZoneInfoNotFoundError):
            raise ConfigError("app.ui.timezone must be an installed IANA timezone.") from None
    elif section == "scanner":
        values = data.get("default_symbols")
        maximum = data.get("max_symbols")
        _strings(values, "scanner.default_symbols")
        _number(maximum, "scanner.max_symbols", 1, 50, integer=True)
        if len(values) > maximum or len(set(values)) != len(values) or any(
                value != value.upper() or not SYMBOL_RE.fullmatch(value) for value in values):
            raise ConfigError("scanner.default_symbols must contain unique uppercase US ticker symbols within max_symbols.")
        if not isinstance(data.get("include_movers_by_default"), bool):
            raise ConfigError("scanner.include_movers_by_default must be true or false.")
    elif section == "scoring":
        _number(data.get("move_threshold_percent"), "scoring.move_threshold_percent", 0.1, 100)
        _number(data.get("large_move_threshold_percent"), "scoring.large_move_threshold_percent", 0.1, 200)
        if data["large_move_threshold_percent"] < data["move_threshold_percent"]:
            raise ConfigError("The large-move threshold cannot be below the move threshold.")
        _number(data.get("volume_ratio_threshold"), "scoring.volume_ratio_threshold", 0.01, 100)
        points = data.get("points", {})
        expected = {"move", "large_move", "recent_news", "volume", "catalyst"}
        if set(points) != expected:
            raise ConfigError("scoring.points must define move, large_move, recent_news, volume and catalyst.")
        for key, value in points.items():
            _number(value, "scoring.points." + key, 0, 100, integer=True)
        if sum(points.values()) > 100:
            raise ConfigError("Configured investigation-priority points cannot total more than 100.")
        keywords = data.get("keywords")
        if not isinstance(keywords, dict) or not keywords:
            raise ConfigError("scoring.keywords must be a non-empty mapping.")
        for label, terms in keywords.items():
            if not isinstance(label, str) or not label.strip():
                raise ConfigError("Scoring keyword labels must be non-empty strings.")
            _strings(terms, "scoring.keywords." + label)
        _strings(data.get("catalyst_tags"), "scoring.catalyst_tags")
        if any(tag not in keywords for tag in data["catalyst_tags"]):
            raise ConfigError("Every scoring catalyst tag must have a keyword list.")
    elif section == "paper_risk":
        limits = {
            "max_ticket_usd": (0.01, 100),
            "max_symbol_exposure_usd": (0.01, 150),
            "max_total_exposure_usd": (0.01, 500),
            "minimum_price_usd": (2, 1000),
            "maximum_spread_percent": (0.01, 1),
            "maximum_quote_age_seconds": (1, 60),
            "maximum_future_skew_seconds": (0, 10),
            "maximum_limit_over_ask_percent": (0, 1),
            "stale_trade_seconds": (1, 120),
        }
        for key, bounds in limits.items():
            _number(data.get(key), "paper_risk." + key, *bounds)
        if not data["max_ticket_usd"] <= data["max_symbol_exposure_usd"] <= data["max_total_exposure_usd"]:
            raise ConfigError("Paper ticket, symbol and total exposure caps must be ordered from smallest to largest.")
    elif section == "sources":
        alpaca = data.get("alpaca", {})
        _strings(alpaca.get("allowed_feeds"), "sources.alpaca.allowed_feeds")
        if not set(alpaca["allowed_feeds"]) <= {"iex", "sip", "delayed_sip"}:
            raise ConfigError("Only iex, sip and delayed_sip Alpaca feeds are supported.")
        if alpaca.get("default_feed") not in alpaca["allowed_feeds"]:
            raise ConfigError("The default Alpaca feed must be allowed.")
        for key, low, high in (("request_timeout_seconds", 1, 30), ("news_lookback_hours", 1, 168),
                               ("news_limit", 1, 50), ("movers_limit", 1, 50),
                               ("orders_limit", 1, 100), ("articles_per_symbol_limit", 1, 20)):
            _number(alpaca.get(key), "sources.alpaca." + key, low, high, integer=True)
        sec = data.get("sec", {})
        _strings(sec.get("forms"), "sources.sec.forms")
        _number(sec.get("request_interval_seconds"), "sources.sec.request_interval_seconds", 1.05, 60)
        _number(sec.get("ticker_cache_seconds"), "sources.sec.ticker_cache_seconds", 60, 604800, integer=True)
        _number(sec.get("request_timeout_seconds"), "sources.sec.request_timeout_seconds", 1, 60, integer=True)
        _number(sec.get("max_response_bytes"), "sources.sec.max_response_bytes", 1000, 40000000, integer=True)
        _number(sec.get("filings_limit"), "sources.sec.filings_limit", 1, 100, integer=True)
        _number(sec.get("annual_duration_min_days"), "sources.sec.annual_duration_min_days", 250, 365, integer=True)
        _number(sec.get("annual_duration_max_days"), "sources.sec.annual_duration_max_days", 365, 450, integer=True)
        if sec["annual_duration_min_days"] >= sec["annual_duration_max_days"]:
            raise ConfigError("The SEC annual-duration minimum must be below the maximum.")
        metrics = sec.get("metrics")
        if not isinstance(metrics, list) or not metrics:
            raise ConfigError("sources.sec.metrics must be a non-empty list.")
        for metric in metrics:
            if not isinstance(metric, dict) or not isinstance(metric.get("label"), str) or not metric["label"].strip():
                raise ConfigError("Each SEC metric needs a label.")
            _strings(metric.get("tags"), "sources.sec.metrics.tags")
            if not isinstance(metric.get("duration"), bool):
                raise ConfigError("Each SEC metric duration must be true or false.")
    elif section == "demo":
        if not isinstance(data.get("warning"), str) or "fictional" not in data["warning"].lower():
            raise ConfigError("Demo warning must explicitly say the data is fictional.")
        examples = data.get("examples")
        if not isinstance(examples, list) or not examples:
            raise ConfigError("demo.examples must be a non-empty list.")
        for example in examples:
            symbol = example.get("symbol") if isinstance(example, dict) else None
            if not isinstance(symbol, str) or not symbol.startswith("DEMO") or not SYMBOL_RE.fullmatch(symbol):
                raise ConfigError("Every fictional demo symbol must start with DEMO.")
            for key in ("price", "prior_close", "volume", "prior_volume"):
                _number(example.get(key), f"demo.examples.{symbol}.{key}", 0.01, 1_000_000_000)
            if not isinstance(example.get("headline"), str):
                raise ConfigError("Every demo headline must be text.")
    return data


class Config:
    def __init__(self, bundled_dir=None, user_dir=None):
        root = Path(__file__).resolve().parent.parent
        self.bundled_dir = Path(bundled_dir or root / "config")
        self.user_dir = None if user_dir is False else Path(user_dir or root / ".radar" / "config")
        self.lock = threading.RLock()
        self._sections = {}
        self.reload()

    @staticmethod
    def _read(path):
        try:
            value = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            raise ConfigError(f"Invalid JSON-compatible YAML in {path.name}: {exc}") from None
        if not isinstance(value, dict):
            raise ConfigError(f"{path.name} must contain a configuration object.")
        return value

    def reload(self):
        loaded = {}
        with self.lock:
            for section in SECTIONS:
                bundled = self._read(self.bundled_dir / f"{section}.yaml")
                override_path = self.user_dir / f"{section}.yaml" if self.user_dir else None
                merged = self._read(override_path) if override_path and override_path.exists() else bundled
                loaded[section] = validate(section, merged)
            self._sections = loaded
        return self.all()

    def section(self, name):
        with self.lock:
            if name not in self._sections:
                raise ConfigError("Unknown configuration section.")
            return copy.deepcopy(self._sections[name])

    def all(self):
        with self.lock:
            return copy.deepcopy(self._sections)

    def fingerprint(self, section):
        value = self.section(section)
        encoded = json.dumps(value, sort_keys=True, separators=(",", ":")).encode()
        return hashlib.sha256(encoded).hexdigest()[:12]

    def update(self, section, values):
        if section not in SECTIONS or not isinstance(values, dict):
            raise ConfigError("Choose a valid configuration section and object.")
        if self.user_dir is None:
            raise ConfigError("This configuration instance is read-only.")
        with self.lock:
            candidate = copy.deepcopy(values)
            validate(section, candidate)
            self.user_dir.mkdir(parents=True, exist_ok=True, mode=0o700)
            handle = tempfile.NamedTemporaryFile(
                mode="w", encoding="utf-8", dir=self.user_dir, prefix=section + ".", delete=False)
            try:
                with handle:
                    json.dump(candidate, handle, indent=2, sort_keys=True, allow_nan=False)
                    handle.write("\n")
                os.chmod(handle.name, 0o600)
                os.replace(handle.name, self.user_dir / f"{section}.yaml")
            except Exception:
                try:
                    os.unlink(handle.name)
                except OSError:
                    pass
                raise
            self._sections[section] = candidate
            return copy.deepcopy(candidate)

    @staticmethod
    def invariants():
        return {
            "trading_mode": "Alpaca paper only",
            "provider_destinations": "Fixed in source to prevent endpoint substitution",
            "credentials": "Process memory only; prohibited from YAML, SQLite and logs",
            "orders": "Manual whole-share US-equity limit orders; no margin, shorting, options or extended hours",
            "risk_configuration": "May tighten but cannot exceed reviewed safety ceilings"
        }
