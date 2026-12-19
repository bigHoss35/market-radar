"""Deterministic baselines, bounded tuning, and evaluation."""

from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
import hashlib
import json
import math
from typing import Iterable

from .configuration import MlConfiguration
from .dataset import FEATURE_NAMES, DatasetSplit, FeatureRow


@dataclass(frozen=True)
class Standardizer:
    means: tuple[float, ...]
    scales: tuple[float, ...]

    @classmethod
    def fit(cls, rows: Iterable[FeatureRow]) -> "Standardizer":
        values = tuple(rows)
        if not values:
            raise ValueError("cannot fit a standardizer without rows")
        means = tuple(
            sum(row.features[index] for row in values) / len(values)
            for index in range(len(FEATURE_NAMES))
        )
        scales = []
        for index, mean in enumerate(means):
            variance = sum(
                (row.features[index] - mean) ** 2 for row in values
            ) / len(values)
            deviation = math.sqrt(variance)
            scales.append(deviation if deviation > 1e-12 else 1.0)
        return cls(means=means, scales=tuple(scales))

    def transform(self, features: tuple[float, ...]) -> tuple[float, ...]:
        return tuple(
            (value - self.means[index]) / self.scales[index]
            for index, value in enumerate(features)
        )

    def to_mapping(self) -> dict[str, object]:
        return {
            "fit_scope": "development-rows-only",
            "features": [
                {
                    "name": name,
                    "mean": round(self.means[index], 12),
                    "scale": round(self.scales[index], 12),
                }
                for index, name in enumerate(FEATURE_NAMES)
            ],
        }


@dataclass(frozen=True)
class RidgeModel:
    ridge_lambda: float
    intercept: float
    weights: tuple[float, ...]
    standardizer: Standardizer
    fingerprint: str

    def predict(self, row: FeatureRow) -> float:
        transformed = self.standardizer.transform(row.features)
        return self.intercept + sum(
            weight * transformed[index] for index, weight in enumerate(self.weights)
        )

    def to_mapping(self) -> dict[str, object]:
        return {
            "schema_version": "ml-linear-model-v1",
            "algorithm": "ridge-linear-regression",
            "ridge_lambda": self.ridge_lambda,
            "intercept": round(self.intercept, 12),
            "weights": {
                name: round(self.weights[index], 12)
                for index, name in enumerate(FEATURE_NAMES)
            },
            "standardizer": self.standardizer.to_mapping(),
            "model_fingerprint": self.fingerprint,
        }


@dataclass(frozen=True)
class Metrics:
    row_count: int
    mean_absolute_error_basis_points: float
    root_mean_squared_error_basis_points: float
    mean_error_basis_points: float
    directional_accuracy_percent: float

    def to_mapping(self) -> dict[str, object]:
        return {
            "row_count": self.row_count,
            "mean_absolute_error_basis_points": round(
                self.mean_absolute_error_basis_points, 9
            ),
            "root_mean_squared_error_basis_points": round(
                self.root_mean_squared_error_basis_points, 9
            ),
            "mean_error_basis_points": round(self.mean_error_basis_points, 9),
            "directional_accuracy_percent": round(
                self.directional_accuracy_percent, 9
            ),
        }


@dataclass(frozen=True)
class CandidateEvaluation:
    ridge_lambda: float
    fold_metrics: tuple[Metrics, ...]
    mean_absolute_error_basis_points: float

    def to_mapping(self) -> dict[str, object]:
        return {
            "ridge_lambda": self.ridge_lambda,
            "walk_forward_mean_absolute_error_basis_points": round(
                self.mean_absolute_error_basis_points, 9
            ),
            "folds": [metric.to_mapping() for metric in self.fold_metrics],
        }


@dataclass(frozen=True)
class TrainingResult:
    model: RidgeModel
    candidates: tuple[CandidateEvaluation, ...]
    validation_metrics: Metrics
    holdout_metrics: Metrics
    zero_change_holdout_metrics: Metrics
    predictions: tuple[dict[str, object], ...]


def train_with_bounded_autotune(
    split: DatasetSplit, config: MlConfiguration
) -> TrainingResult:
    candidate_values = tuple(sorted(config.autotune_ridge_lambdas))
    workers = min(config.autotune_workers, len(candidate_values))
    with ThreadPoolExecutor(max_workers=workers, thread_name_prefix="mr-ml-tune") as executor:
        evaluations = tuple(
            executor.map(
                lambda ridge_lambda: _evaluate_candidate(
                    ridge_lambda, split.train, split.validation, config.walk_forward_folds
                ),
                candidate_values,
            )
        )
    candidates = tuple(sorted(evaluations, key=lambda item: item.ridge_lambda))
    selected = min(
        candidates,
        key=lambda item: (item.mean_absolute_error_basis_points, item.ridge_lambda),
    )

    validation_model = fit_ridge(split.train, selected.ridge_lambda)
    validation_predictions = tuple(
        validation_model.predict(row) for row in split.validation
    )
    validation_metrics = evaluate(split.validation, validation_predictions)

    development_rows = tuple(
        sorted(
            split.train + split.validation,
            key=lambda row: (row.as_of_knowledge_time_utc, row.listing_id, row.row_id),
        )
    )
    model = fit_ridge(development_rows, selected.ridge_lambda)
    holdout_predictions = tuple(model.predict(row) for row in split.holdout)
    holdout_metrics = evaluate(split.holdout, holdout_predictions)
    zero_metrics = evaluate(split.holdout, (0.0 for _ in split.holdout))
    predictions = tuple(
        {
            "prediction_id": _prediction_id(model.fingerprint, row),
            "row_id": row.row_id,
            "listing_id": row.listing_id,
            "as_of_knowledge_time_utc": row.as_of_knowledge_time_utc,
            "label_matured_at_utc": row.label_matured_at_utc,
            "predicted_return_basis_points": round(prediction, 9),
            "observed_future_return_basis_points": round(row.target_basis_points, 9),
            "status": "experimental-unverified-derived-claim",
            "model_fingerprint": model.fingerprint,
            "feature_row_id": row.row_id,
            "prediction_to_action_permitted": False,
        }
        for row, prediction in zip(split.holdout, holdout_predictions)
    )
    return TrainingResult(
        model=model,
        candidates=candidates,
        validation_metrics=validation_metrics,
        holdout_metrics=holdout_metrics,
        zero_change_holdout_metrics=zero_metrics,
        predictions=predictions,
    )


def fit_ridge(rows: tuple[FeatureRow, ...], ridge_lambda: float) -> RidgeModel:
    if not rows:
        raise ValueError("cannot train a model without rows")
    standardizer = Standardizer.fit(rows)
    matrix = [
        (1.0,) + standardizer.transform(row.features)
        for row in rows
    ]
    targets = [row.target_basis_points for row in rows]
    width = len(FEATURE_NAMES) + 1
    normal = [[0.0 for _ in range(width)] for _ in range(width)]
    right = [0.0 for _ in range(width)]
    for values, target in zip(matrix, targets):
        for row_index in range(width):
            right[row_index] += values[row_index] * target
            for column_index in range(width):
                normal[row_index][column_index] += (
                    values[row_index] * values[column_index]
                )
    for index in range(1, width):
        normal[index][index] += ridge_lambda
    coefficients = _solve_linear_system(normal, right)
    payload = {
        "algorithm": "ridge-linear-regression",
        "ridge_lambda": ridge_lambda,
        "intercept": round(coefficients[0], 12),
        "weights": [round(value, 12) for value in coefficients[1:]],
        "standardizer": standardizer.to_mapping(),
    }
    fingerprint = "sha256:" + hashlib.sha256(
        _canonical_json(payload).encode("utf-8")
    ).hexdigest()
    return RidgeModel(
        ridge_lambda=ridge_lambda,
        intercept=coefficients[0],
        weights=tuple(coefficients[1:]),
        standardizer=standardizer,
        fingerprint=fingerprint,
    )


def evaluate(rows: Iterable[FeatureRow], predictions: Iterable[float]) -> Metrics:
    row_values = tuple(rows)
    prediction_values = tuple(predictions)
    if not row_values or len(row_values) != len(prediction_values):
        raise ValueError("evaluation rows and predictions must be non-empty and aligned")
    errors = tuple(
        prediction - row.target_basis_points
        for row, prediction in zip(row_values, prediction_values)
    )
    directional = sum(
        _direction(prediction) == _direction(row.target_basis_points)
        for row, prediction in zip(row_values, prediction_values)
    )
    return Metrics(
        row_count=len(row_values),
        mean_absolute_error_basis_points=sum(abs(error) for error in errors) / len(errors),
        root_mean_squared_error_basis_points=math.sqrt(
            sum(error * error for error in errors) / len(errors)
        ),
        mean_error_basis_points=sum(errors) / len(errors),
        directional_accuracy_percent=directional / len(errors) * 100.0,
    )


def _evaluate_candidate(
    ridge_lambda: float,
    train: tuple[FeatureRow, ...],
    validation: tuple[FeatureRow, ...],
    fold_count: int,
) -> CandidateEvaluation:
    distinct_times = sorted({row.as_of_knowledge_time_utc for row in validation})
    if len(distinct_times) < fold_count:
        raise ValueError("validation period has fewer knowledge times than tuning folds")
    fold_metrics: list[Metrics] = []
    for fold_index in range(fold_count):
        start_index = len(distinct_times) * fold_index // fold_count
        end_index = len(distinct_times) * (fold_index + 1) // fold_count
        start_time = distinct_times[start_index]
        fold_times = set(distinct_times[start_index:end_index])
        fold_rows = tuple(
            row for row in validation if row.as_of_knowledge_time_utc in fold_times
        )
        prior_validation = tuple(
            row
            for row in validation
            if row.as_of_knowledge_time_utc < start_time
            and row.label_matured_at_utc < start_time
        )
        fit_rows = tuple(
            row for row in train if row.label_matured_at_utc < start_time
        ) + prior_validation
        model = fit_ridge(fit_rows, ridge_lambda)
        fold_metrics.append(
            evaluate(fold_rows, (model.predict(row) for row in fold_rows))
        )
    mean_error = sum(
        metric.mean_absolute_error_basis_points for metric in fold_metrics
    ) / len(fold_metrics)
    return CandidateEvaluation(
        ridge_lambda=ridge_lambda,
        fold_metrics=tuple(fold_metrics),
        mean_absolute_error_basis_points=mean_error,
    )


def _solve_linear_system(matrix: list[list[float]], values: list[float]) -> list[float]:
    size = len(values)
    augmented = [matrix[index][:] + [values[index]] for index in range(size)]
    for column in range(size):
        pivot = max(range(column, size), key=lambda row: abs(augmented[row][column]))
        if abs(augmented[pivot][column]) < 1e-12:
            raise ValueError("ridge system is singular")
        augmented[column], augmented[pivot] = augmented[pivot], augmented[column]
        divisor = augmented[column][column]
        augmented[column] = [value / divisor for value in augmented[column]]
        for row in range(size):
            if row == column:
                continue
            factor = augmented[row][column]
            augmented[row] = [
                value - factor * augmented[column][index]
                for index, value in enumerate(augmented[row])
            ]
    return [augmented[index][-1] for index in range(size)]


def _direction(value: float) -> int:
    if value > 0:
        return 1
    if value < 0:
        return -1
    return 0


def _prediction_id(model_fingerprint: str, row: FeatureRow) -> str:
    return "sha256:" + hashlib.sha256(
        f"{model_fingerprint}\x1f{row.row_id}".encode("utf-8")
    ).hexdigest()


def _canonical_json(value: object) -> str:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
