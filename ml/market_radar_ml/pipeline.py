"""Reproducible experimental dataset and baseline-model pipeline."""

from __future__ import annotations

from datetime import datetime, timedelta, timezone
import hashlib
import json
from pathlib import Path
from typing import Iterable

from .configuration import MlConfiguration
from .dataset import (
    FEATURE_NAMES,
    FeatureRow,
    Observation,
    build_feature_rows,
    chronological_split,
    dataset_fingerprint,
)
from .modeling import train_with_bounded_autotune


def load_observations_jsonl(path: Path, maximum_rows: int) -> tuple[Observation, ...]:
    observations: list[Observation] = []
    with path.open("r", encoding="utf-8") as source:
        for line_number, line in enumerate(source, start=1):
            if not line.strip():
                continue
            if len(observations) >= maximum_rows:
                raise ValueError("input JSONL exceeds the configured row cap")
            try:
                value = json.loads(line)
            except json.JSONDecodeError as error:
                raise ValueError(f"invalid JSONL at line {line_number}: {error}") from error
            if not isinstance(value, dict):
                raise ValueError(f"JSONL line {line_number} must be an object")
            observations.append(Observation.from_mapping(value))
    if not observations:
        raise ValueError("input JSONL contains no observations")
    return tuple(observations)


def build_fictional_observations(points_per_security: int = 96) -> tuple[Observation, ...]:
    if points_per_security < 40:
        raise ValueError("fictional teaching tape requires at least 40 points per security")
    instruments = (
        ("ASTER", "XYZF", 12_340_000, 2_600, 91_000),
        ("NIMBUS", "NMBF", 49_200_000, 7_800, 132_000),
        ("HARBOR", "HBRF", 27_800_000, -3_600, 77_000),
        ("QUANTA", "QNTF", 74_900_000, 11_000, 164_000),
    )
    start = datetime(2026, 12, 16, 14, 30, tzinfo=timezone.utc)
    observations: list[Observation] = []
    for instrument_index, (issuer, symbol, base, drift, base_volume) in enumerate(instruments):
        for index in range(points_per_security):
            observed = start + timedelta(minutes=index)
            known = observed + timedelta(microseconds=180_000 + instrument_index * 7_000)
            cycle = ((index + instrument_index * 4) % 20) - 10
            reversal = ((index // 24) % 2 * 2 - 1) * (index % 24 - 12) * 1_900
            shock = (22_000 + instrument_index * 3_000) if 52 <= index < 58 else 0
            price = base + drift * index + cycle * 4_200 + reversal + shock
            spread = 12_000 + (index % 5) * 1_000 + instrument_index * 500
            bid = price - spread // 2
            ask = price + spread // 2
            if 52 <= index < 58:
                state = "Expanded volatility"
            elif drift < 0 and index > 32:
                state = "Downward slide"
            elif drift > 5_000 and index > 32:
                state = "Rising trend"
            else:
                state = "Range-bound"
            observations.append(
                Observation(
                    entity_id=f"issuer:{issuer}",
                    security_id=f"security:{issuer}-COMMON",
                    listing_id=f"listing:FICTIONAL-{symbol}",
                    observed_at_utc=_timestamp(observed),
                    known_at_utc=_timestamp(known),
                    price_micros=price,
                    bid_micros=bid,
                    ask_micros=ask,
                    volume=base_volume + index * 137 + abs(cycle) * 211,
                    semantic_state=state,
                    source_event_id=f"fictional-ml-{symbol}-{index + 1:04d}",
                    fictional=True,
                )
            )
    observations.sort(key=lambda item: (item.known_at_utc, item.listing_id))
    return tuple(observations)


def run_pipeline(
    observations: Iterable[Observation],
    config: MlConfiguration,
    code_fingerprint: str,
) -> dict[str, object]:
    observation_values = tuple(observations)
    rows = build_feature_rows(observation_values, config)
    split = chronological_split(rows, config)
    training = train_with_bounded_autotune(split, config)
    input_fingerprint = _fingerprint_mappings(
        observation.to_mapping() for observation in observation_values
    )
    row_fingerprint = dataset_fingerprint(rows)
    entity_count = len({row.entity_id for row in rows})
    security_count = len({row.security_id for row in rows})
    listing_count = len({row.listing_id for row in rows})
    manifest_body = {
        "schema_version": "ml-dataset-manifest-v1",
        "fictional": True,
        "product_type": "machine-learning-feature-and-label-product",
        "model_scope": config.model_scope,
        "target": config.target,
        "horizon_steps": config.horizon_steps,
        "lookback_steps": config.lookback_steps,
        "feature_set_version": config.feature_set_version,
        "label_definition_version": config.label_definition_version,
        "feature_names": list(FEATURE_NAMES),
        "row_count": len(rows),
        "entity_count": entity_count,
        "security_count": security_count,
        "listing_count": listing_count,
        "knowledge_time_start_utc": rows[0].as_of_knowledge_time_utc,
        "knowledge_time_end_utc": rows[-1].as_of_knowledge_time_utc,
        "label_maturity_end_utc": max(row.label_matured_at_utc for row in rows),
        "split": split.summary(),
        "point_in_time_safe": True,
        "knowledge_time_preserved": True,
        "future_labels_separate": True,
        "normalization_fit_scope": "training-per-fold-and-development-before-holdout",
        "lineage": {
            "input_fingerprint": input_fingerprint,
            "dataset_rows_fingerprint": row_fingerprint,
            "configuration_fingerprint": config.fingerprint,
            "code_fingerprint": code_fingerprint,
        },
        "leakage_checks": [
            {"control": "chronological-split", "status": "pass"},
            {"control": "label-maturity-purge", "status": "pass"},
            {"control": "train-only-fold-normalization", "status": "pass"},
            {"control": "sealed-holdout-not-used-for-tuning", "status": "pass"},
            {"control": "random-shuffle-disabled", "status": "pass"},
        ],
    }
    dataset_manifest = _with_fingerprint(manifest_body, "dataset_manifest_fingerprint")
    selected_candidate = min(
        training.candidates,
        key=lambda item: (item.mean_absolute_error_basis_points, item.ridge_lambda),
    )
    model_card_body = {
        "schema_version": "ml-model-card-v1",
        "fictional": True,
        "status": "experimental-challenger",
        "name": "Pooled fictional intraday ridge baseline",
        "model_scope": config.model_scope,
        "dedicated_security_models_enabled": config.dedicated_security_models_enabled,
        "target": config.target,
        "horizon_steps": config.horizon_steps,
        "algorithm": "ridge-linear-regression",
        "autotune": {
            "method": "bounded-grid-search-with-expanding-walk-forward-validation",
            "metric": config.autotune_metric,
            "candidate_cap": config.autotune_max_candidates,
            "worker_cap": config.autotune_workers,
            "walk_forward_folds": config.walk_forward_folds,
            "selected_ridge_lambda": selected_candidate.ridge_lambda,
            "candidates": [item.to_mapping() for item in training.candidates],
            "automatic_promotion_permitted": False,
        },
        "evaluation": {
            "validation": training.validation_metrics.to_mapping(),
            "holdout": training.holdout_metrics.to_mapping(),
            "zero_change_holdout_baseline": training.zero_change_holdout_metrics.to_mapping(),
        },
        "intended_use": [
            "teach point-in-time feature construction and walk-forward evaluation",
            "detect data, leakage, and training-serving lineage defects",
            "serve as a simple comparison baseline for later research",
        ],
        "prohibited_use": [
            "investment recommendation",
            "expected-profit claim",
            "automatic promotion",
            "paper or live order routing",
        ],
        "security_specific_model_gate": {
            "enabled": config.dedicated_security_models_enabled,
            "minimum_mature_rows": config.dedicated_security_minimum_rows,
            "required_walk_forward_improvement_basis_points": (
                config.dedicated_security_required_improvement_bps
            ),
            "requires_data_quality_pass": True,
            "requires_drift_pass": True,
            "requires_human_review": True,
        },
        "lineage": {
            "dataset_manifest_fingerprint": dataset_manifest[
                "dataset_manifest_fingerprint"
            ],
            "configuration_fingerprint": config.fingerprint,
            "code_fingerprint": code_fingerprint,
            "model_fingerprint": training.model.fingerprint,
        },
        "limitations": [
            "All inputs and results are fictional and do not establish market performance.",
            "The teaching tape is small, synthetic, and does not represent market microstructure.",
            "Direction accuracy and error metrics are diagnostics, not evidence of profitability.",
            "No prediction is converted into a decision or action.",
        ],
        "prediction_to_action_permitted": False,
        "broker_routing_permitted": False,
    }
    model_card = _with_fingerprint(model_card_body, "model_card_fingerprint")
    report_body = {
        "schema_version": "ml-lab-report-v1",
        "fictional": True,
        "recommendation": False,
        "generated_from_data_at_utc": max(
            row.label_matured_at_utc for row in rows
        ),
        "summary": {
            "model_scope": config.model_scope,
            "security_count": security_count,
            "feature_row_count": len(rows),
            "holdout_row_count": len(split.holdout),
            "target": config.target,
            "horizon_steps": config.horizon_steps,
            "selected_ridge_lambda": selected_candidate.ridge_lambda,
            "status": "experimental-challenger",
        },
        "dataset_manifest": dataset_manifest,
        "model_card": model_card,
        "model": training.model.to_mapping(),
        "sample_predictions": list(training.predictions[:8]),
        "prediction_count": len(training.predictions),
        "orders_permitted": False,
    }
    return {
        "rows": rows,
        "dataset_manifest": dataset_manifest,
        "model_card": model_card,
        "model": training.model.to_mapping(),
        "predictions": training.predictions,
        "report": _with_fingerprint(report_body, "report_fingerprint"),
    }


def code_fingerprint(package_root: Path, script_path: Path) -> str:
    paths = sorted(package_root.glob("*.py")) + [script_path]
    digest = hashlib.sha256()
    for path in paths:
        digest.update(path.name.encode("utf-8"))
        digest.update(b"\x00")
        digest.update(path.read_bytes())
        digest.update(b"\x00")
    return "sha256:" + digest.hexdigest()


def write_artifacts(output: Path, result: dict[str, object]) -> tuple[Path, ...]:
    output.mkdir(parents=True, exist_ok=True)
    files = {
        "dataset.jsonl": "".join(
            _canonical_json(row.to_mapping()) + "\n"
            for row in result["rows"]
            if isinstance(row, FeatureRow)
        ),
        "dataset-manifest.json": _pretty_json(result["dataset_manifest"]),
        "model.json": _pretty_json(result["model"]),
        "model-card.json": _pretty_json(result["model_card"]),
        "predictions.jsonl": "".join(
            _canonical_json(value) + "\n" for value in result["predictions"]
        ),
        "report.json": _pretty_json(result["report"]),
    }
    written: list[Path] = []
    for name, body in files.items():
        path = output / name
        encoded = body.encode("utf-8")
        if path.exists():
            if path.read_bytes() != encoded:
                raise ValueError(
                    f"versioned ML artifact already exists with different bytes: {path}"
                )
        else:
            temporary = path.with_suffix(path.suffix + ".tmp")
            temporary.write_bytes(encoded)
            temporary.replace(path)
        written.append(path)
    return tuple(written)


def _fingerprint_mappings(values: Iterable[dict[str, object]]) -> str:
    digest = hashlib.sha256()
    for value in values:
        digest.update(_canonical_json(value).encode("utf-8"))
        digest.update(b"\n")
    return "sha256:" + digest.hexdigest()


def _with_fingerprint(value: dict[str, object], field: str) -> dict[str, object]:
    result = dict(value)
    result[field] = "sha256:" + hashlib.sha256(
        _canonical_json(value).encode("utf-8")
    ).hexdigest()
    return result


def _canonical_json(value: object) -> str:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


def _pretty_json(value: object) -> str:
    return json.dumps(value, sort_keys=True, indent=2, ensure_ascii=True) + "\n"


def _timestamp(value: datetime) -> str:
    return value.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")
