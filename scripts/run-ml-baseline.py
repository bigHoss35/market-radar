#!/usr/bin/env python3
"""Build the versioned fictional Market Radar ML teaching baseline."""

from __future__ import annotations

import argparse
from pathlib import Path
import sys


REPO_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO_ROOT / "ml"))

from market_radar_ml.configuration import MlConfiguration  # noqa: E402
from market_radar_ml.pipeline import (  # noqa: E402
    build_fictional_observations,
    code_fingerprint,
    load_observations_jsonl,
    run_pipeline,
    write_artifacts,
)


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Build a simulation-only, point-in-time-safe ML baseline."
    )
    parser.add_argument(
        "--config",
        type=Path,
        default=REPO_ROOT / "config" / "v2-ml-baseline.conf",
    )
    parser.add_argument(
        "--input",
        type=Path,
        help="Optional canonical fictional observation JSONL; omitted uses the teaching tape.",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=REPO_ROOT / "ml" / "baselines" / "fictional-intraday-v1",
    )
    arguments = parser.parse_args()

    config_text = arguments.config.read_text(encoding="utf-8")
    config = MlConfiguration.parse(config_text)
    observations = (
        load_observations_jsonl(arguments.input, config.input_max_rows)
        if arguments.input
        else build_fictional_observations()
    )
    fingerprint = code_fingerprint(
        REPO_ROOT / "ml" / "market_radar_ml", Path(__file__)
    )
    result = run_pipeline(observations, config, fingerprint)
    written = write_artifacts(arguments.output, result)
    report = result["report"]
    summary = report["summary"]
    print(
        " ".join(
            (
                f"status={summary['status']}",
                f"scope={summary['model_scope']}",
                f"securities={summary['security_count']}",
                f"rows={summary['feature_row_count']}",
                f"holdout={summary['holdout_row_count']}",
                f"report={report['report_fingerprint']}",
            )
        )
    )
    for path in written:
        print(path.relative_to(REPO_ROOT))
    print("Fictional experimental baseline only; no recommendation or order route.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
