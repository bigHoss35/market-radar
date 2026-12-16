"""Manual EDGAR issuer lookup with declared contact and point-in-time metadata."""
from __future__ import annotations

import json
import re
import threading
import time
from datetime import date
from urllib.error import HTTPError, URLError
from urllib.parse import quote
from urllib.request import Request, build_opener
from .core import DEFAULT_CONFIG, NoRedirect, RadarError, stamp, symbols

_TICKERS = "https://www.sec.gov/files/company_tickers.json"
_DATA = "https://data.sec.gov"
_CONTACT = re.compile(r"^[^\s@]+@[^\s@]+\.[^\s@]+$")
_ACCESSION = re.compile(r"^\d{10}-\d{2}-\d{6}$")


def filed_url(cik, accession, document):
    if not _ACCESSION.fullmatch(str(accession)) or not document or not isinstance(document, str):
        return None
    return f"https://www.sec.gov/Archives/edgar/data/{int(cik)}/{accession.replace('-', '')}/{quote(document, safe='')}"


def parse_filings(cik, submission, config=None):
    settings = (config or DEFAULT_CONFIG).section("sources")["sec"]
    forms = set(settings["forms"])
    recent = submission.get("filings", {}).get("recent", {})
    result = []
    for i, form in enumerate(recent.get("form", [])):
        if form not in forms:
            continue
        def at(k):
            vals = recent.get(k, [])
            return vals[i] if i < len(vals) else None
        accession = at("accessionNumber")
        result.append({"form": form, "filed": at("filingDate"), "accepted_at": at("acceptanceDateTime"),
                       "report_date": at("reportDate"), "accession": accession,
                       "items": at("items"), "url": filed_url(cik, accession, at("primaryDocument"))})
    return result[:settings["filings_limit"]]


def parse_annual(cik, companyfacts, config=None):
    settings = (config or DEFAULT_CONFIG).section("sources")["sec"]
    metrics = settings["metrics"]
    gaap = companyfacts.get("facts", {}).get("us-gaap", {})
    result = []
    for metric in metrics:
        label, tags, duration = metric["label"], metric["tags"], metric["duration"]
        candidates = []
        for tag in tags:
            for fact in gaap.get(tag, {}).get("units", {}).get("USD", []):
                if fact.get("form") not in {"10-K", "10-K/A"} or not fact.get("filed") or not fact.get("end") or not isinstance(fact.get("val"), (int, float)):
                    continue
                if duration:
                    try:
                        days = (date.fromisoformat(fact["end"]) - date.fromisoformat(fact["start"])).days
                        if not settings["annual_duration_min_days"] <= days <= settings["annual_duration_max_days"]:
                            continue
                    except (KeyError, ValueError, TypeError):
                        continue
                if not duration and fact.get("start"):
                    continue
                if not _ACCESSION.fullmatch(str(fact.get("accn"))):
                    continue
                candidates.append((fact, tag))
        if not candidates:
            continue
        # Actual fiscal period first, most recently filed representation second;
        # never use the resulting "latest" series as historical first-known data.
        fact, tag = max(candidates, key=lambda x: (x[0]["end"], x[0]["filed"], -tags.index(x[1])))
        result.append({"label": label, "tag": tag, "value": fact["val"], "unit": "USD",
                       "start": fact.get("start"), "end": fact["end"], "filed": fact["filed"],
                       "accession": fact["accn"], "url": f"https://www.sec.gov/Archives/edgar/data/{int(cik)}/{fact['accn'].replace('-', '')}/{fact['accn']}-index.html"})
    return result


class Edgar:
    def __init__(self, config=None):
        self.config = config or DEFAULT_CONFIG
        self.lock = threading.RLock()
        self.last_request = 0.0
        self.cached_tickers = None
        self.cached_at = 0.0

    def request(self, url, contact):
        # All URLs originate from fixed app constants and numeric CIK.
        settings = self.config.section("sources")["sec"]
        with self.lock:
            time.sleep(max(0, settings["request_interval_seconds"] - (time.monotonic()-self.last_request)))
            self.last_request = time.monotonic()
            req = Request(url, headers={"User-Agent": "Market Radar Personal Research " + contact,
                                        "Accept": "application/json"})
            try:
                with build_opener(NoRedirect()).open(req, timeout=settings["request_timeout_seconds"]) as response:
                    data = response.read(settings["max_response_bytes"] + 1)
                    if len(data) > settings["max_response_bytes"]:
                        raise RadarError("SEC response exceeded the local safety limit.")
                    return json.loads(data)
            except HTTPError as exc:
                raise RadarError(f"SEC returned HTTP {exc.code}. Check contact and network; retry later, not repeatedly.") from None
            except (URLError, TimeoutError, OSError, ValueError):
                raise RadarError("SEC connection failed or response was invalid.") from None

    def lookup(self, ticker, contact):
        values = symbols(ticker)
        contact = contact.strip()
        if len(values) != 1 or not _CONTACT.fullmatch(contact) or len(contact) > 200:
            raise RadarError("Enter one ticker and a valid contact email for the SEC declared user agent.")
        with self.lock:
            cache_seconds = self.config.section("sources")["sec"]["ticker_cache_seconds"]
            if self.cached_tickers is None or time.monotonic()-self.cached_at > cache_seconds:
                self.cached_tickers = self.request(_TICKERS, contact)
                self.cached_at = time.monotonic()
            target = next((entry for entry in self.cached_tickers.values() if entry.get("ticker") == values[0]), None)
            if not target:
                raise RadarError("Ticker not found in the SEC's current mapping. Use the issuer's current ticker.")
            cik = int(target["cik_str"])
            submit = self.request(f"{_DATA}/submissions/CIK{cik:010d}.json", contact)
            warnings = []
            try:
                facts = self.request(f"{_DATA}/api/xbrl/companyfacts/CIK{cik:010d}.json", contact)
                financials = parse_annual(cik, facts, self.config)
            except RadarError as exc:
                financials = []
                warnings.append(f"Company Facts unavailable: {exc}")
            return {"symbol": values[0], "cik": cik, "company": submit.get("name", target.get("title", "")), "at": stamp(),
                    "filings": parse_filings(cik, submit, self.config), "financials": financials, "warnings": warnings}
