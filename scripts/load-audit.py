#!/usr/bin/env python3
"""Run a bounded HTTP concurrency audit against the fictional local API."""

from __future__ import annotations

import argparse
import concurrent.futures
import datetime as dt
import json
import pathlib
import time
import urllib.error
import urllib.request


DEFAULT_ENDPOINTS = (
    "/v1/market-dashboard",
    "/v1/market-replay?entity=issuer%3AASTER&limit=240",
    "/v1/paper-lab",
)


def percentile(values: list[float], percentile_value: int) -> float:
    ordered = sorted(values)
    if not ordered:
        return 0.0
    index = (len(ordered) - 1) * percentile_value // 100
    return ordered[index]


def request_once(base_url: str, endpoint: str, timeout: float) -> dict[str, object]:
    started = time.perf_counter()
    status = 0
    size = 0
    error = None
    try:
        request = urllib.request.Request(
            base_url + endpoint,
            headers={"Accept": "application/json", "User-Agent": "market-radar-load-audit/1"},
        )
        with urllib.request.urlopen(request, timeout=timeout) as response:
            status = response.status
            size = len(response.read())
    except urllib.error.HTTPError as failure:
        status = failure.code
        size = len(failure.read())
        error = str(failure)
    except Exception as failure:  # Audit captures transport failures as evidence.
        error = f"{type(failure).__name__}: {failure}"
    elapsed_ms = (time.perf_counter() - started) * 1_000
    return {
        "endpoint": endpoint,
        "status": status,
        "bytes": size,
        "elapsed_ms": round(elapsed_ms, 3),
        "error": error,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base-url", default="http://127.0.0.1:8787")
    parser.add_argument("--concurrency", type=int, default=32)
    parser.add_argument("--requests", type=int, default=96)
    parser.add_argument("--timeout-seconds", type=float, default=10.0)
    parser.add_argument("--max-p95-ms", type=float, default=1_000.0)
    parser.add_argument(
        "--output",
        type=pathlib.Path,
        default=pathlib.Path("audits/generated/latest-load-audit.json"),
    )
    arguments = parser.parse_args()
    if not 1 <= arguments.concurrency <= 128:
        parser.error("concurrency must stay between 1 and 128")
    if arguments.requests < arguments.concurrency:
        parser.error("requests must be at least concurrency")

    for endpoint in DEFAULT_ENDPOINTS:
        warm = request_once(arguments.base_url, endpoint, arguments.timeout_seconds)
        if warm["status"] != 200:
            raise SystemExit(f"warm-up failed for {endpoint}: {warm}")

    endpoints = [DEFAULT_ENDPOINTS[index % len(DEFAULT_ENDPOINTS)] for index in range(arguments.requests)]
    started = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=arguments.concurrency) as executor:
        futures = [
            executor.submit(request_once, arguments.base_url, endpoint, arguments.timeout_seconds)
            for endpoint in endpoints
        ]
        results = [future.result() for future in futures]
    wall_ms = (time.perf_counter() - started) * 1_000
    timings = [float(result["elapsed_ms"]) for result in results]
    successes = sum(result["status"] == 200 and result["error"] is None for result in results)
    p95_ms = percentile(timings, 95)
    passed = successes == len(results) and p95_ms <= arguments.max_p95_ms
    report = {
        "audit_schema_version": "1.0.0",
        "control_ids": ["MR-OPS-LOAD-001", "MR-REP-BOUNDED-001"],
        "fictional": True,
        "generated_at_utc": dt.datetime.now(dt.timezone.utc).isoformat().replace("+00:00", "Z"),
        "target": arguments.base_url,
        "workload": {
            "concurrency": arguments.concurrency,
            "request_count": arguments.requests,
            "endpoints": list(DEFAULT_ENDPOINTS),
            "max_p95_ms": arguments.max_p95_ms,
        },
        "result": {
            "status": "pass" if passed else "fail",
            "successful_requests": successes,
            "failed_requests": len(results) - successes,
            "wall_ms": round(wall_ms, 3),
            "requests_per_second": round(len(results) / (wall_ms / 1_000), 3),
            "latency_ms": {
                "min": round(min(timings), 3),
                "p50": round(percentile(timings, 50), 3),
                "p95": round(p95_ms, 3),
                "max": round(max(timings), 3),
            },
            "status_counts": {
                str(status): sum(result["status"] == status for result in results)
                for status in sorted({int(result["status"]) for result in results})
            },
        },
        "failures": [result for result in results if result["status"] != 200 or result["error"]],
        "limitations": [
            "This measures a local fictional workload, not exchange traffic or production capacity.",
            "A passing result is not a trading-performance or profitability claim.",
        ],
    }
    arguments.output.parent.mkdir(parents=True, exist_ok=True)
    arguments.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report["result"], indent=2))
    print(f"audit={arguments.output}")
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
