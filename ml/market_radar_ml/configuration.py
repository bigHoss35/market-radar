"""Strict, fingerprinted configuration for the experimental ML plane."""

from __future__ import annotations

from dataclasses import dataclass
from decimal import Decimal, InvalidOperation
import hashlib


EXPECTED_KEYS = {
    "framework_version",
    "feature_set_version",
    "label_definition_version",
    "model_scope",
    "target",
    "lookback_steps",
    "horizon_steps",
    "train_percent",
    "validation_percent",
    "holdout_percent",
    "minimum_train_rows",
    "minimum_validation_rows",
    "minimum_holdout_rows",
    "autotune_enabled",
    "autotune_metric",
    "autotune_ridge_lambdas",
    "autotune_max_candidates",
    "autotune_workers",
    "walk_forward_folds",
    "random_shuffle",
    "dedicated_security_models_enabled",
    "dedicated_security_minimum_rows",
    "dedicated_security_required_improvement_bps",
    "prediction_to_action_permitted",
    "broker_routing_permitted",
    "input_max_rows",
}


@dataclass(frozen=True)
class MlConfiguration:
    framework_version: str
    feature_set_version: str
    label_definition_version: str
    model_scope: str
    target: str
    lookback_steps: int
    horizon_steps: int
    train_percent: int
    validation_percent: int
    holdout_percent: int
    minimum_train_rows: int
    minimum_validation_rows: int
    minimum_holdout_rows: int
    autotune_enabled: bool
    autotune_metric: str
    autotune_ridge_lambdas: tuple[float, ...]
    autotune_max_candidates: int
    autotune_workers: int
    walk_forward_folds: int
    random_shuffle: bool
    dedicated_security_models_enabled: bool
    dedicated_security_minimum_rows: int
    dedicated_security_required_improvement_bps: float
    prediction_to_action_permitted: bool
    broker_routing_permitted: bool
    input_max_rows: int
    fingerprint: str

    @classmethod
    def parse(cls, text: str) -> "MlConfiguration":
        values: dict[str, str] = {}
        for line_number, raw_line in enumerate(text.splitlines(), start=1):
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            if "=" not in line:
                raise ValueError(f"line {line_number} must use key=value")
            key, value = (part.strip() for part in line.split("=", 1))
            if not key or not value:
                raise ValueError(f"line {line_number} has an empty key or value")
            if key in values:
                raise ValueError(f"duplicate ML configuration key: {key}")
            values[key] = value

        missing = EXPECTED_KEYS - values.keys()
        unknown = values.keys() - EXPECTED_KEYS
        if missing:
            raise ValueError(f"missing ML configuration keys: {', '.join(sorted(missing))}")
        if unknown:
            raise ValueError(f"unknown ML configuration keys: {', '.join(sorted(unknown))}")

        lambdas = tuple(
            _decimal(item.strip(), "autotune_ridge_lambdas")
            for item in values["autotune_ridge_lambdas"].split(",")
            if item.strip()
        )
        if not lambdas:
            raise ValueError("autotune_ridge_lambdas must contain at least one candidate")
        if len(set(lambdas)) != len(lambdas):
            raise ValueError("autotune_ridge_lambdas must not contain duplicates")
        if any(value < 0.0 or value > 1_000_000.0 for value in lambdas):
            raise ValueError("autotune ridge lambdas must be between 0 and 1000000")

        config = cls(
            framework_version=values["framework_version"],
            feature_set_version=values["feature_set_version"],
            label_definition_version=values["label_definition_version"],
            model_scope=values["model_scope"],
            target=values["target"],
            lookback_steps=_integer(values["lookback_steps"], "lookback_steps"),
            horizon_steps=_integer(values["horizon_steps"], "horizon_steps"),
            train_percent=_integer(values["train_percent"], "train_percent"),
            validation_percent=_integer(values["validation_percent"], "validation_percent"),
            holdout_percent=_integer(values["holdout_percent"], "holdout_percent"),
            minimum_train_rows=_integer(values["minimum_train_rows"], "minimum_train_rows"),
            minimum_validation_rows=_integer(
                values["minimum_validation_rows"], "minimum_validation_rows"
            ),
            minimum_holdout_rows=_integer(
                values["minimum_holdout_rows"], "minimum_holdout_rows"
            ),
            autotune_enabled=_boolean(values["autotune_enabled"], "autotune_enabled"),
            autotune_metric=values["autotune_metric"],
            autotune_ridge_lambdas=lambdas,
            autotune_max_candidates=_integer(
                values["autotune_max_candidates"], "autotune_max_candidates"
            ),
            autotune_workers=_integer(values["autotune_workers"], "autotune_workers"),
            walk_forward_folds=_integer(
                values["walk_forward_folds"], "walk_forward_folds"
            ),
            random_shuffle=_boolean(values["random_shuffle"], "random_shuffle"),
            dedicated_security_models_enabled=_boolean(
                values["dedicated_security_models_enabled"],
                "dedicated_security_models_enabled",
            ),
            dedicated_security_minimum_rows=_integer(
                values["dedicated_security_minimum_rows"],
                "dedicated_security_minimum_rows",
            ),
            dedicated_security_required_improvement_bps=_decimal(
                values["dedicated_security_required_improvement_bps"],
                "dedicated_security_required_improvement_bps",
            ),
            prediction_to_action_permitted=_boolean(
                values["prediction_to_action_permitted"],
                "prediction_to_action_permitted",
            ),
            broker_routing_permitted=_boolean(
                values["broker_routing_permitted"], "broker_routing_permitted"
            ),
            input_max_rows=_integer(values["input_max_rows"], "input_max_rows"),
            fingerprint="sha256:" + hashlib.sha256(text.encode("utf-8")).hexdigest(),
        )
        config.validate()
        return config

    def validate(self) -> None:
        if self.model_scope != "pooled":
            raise ValueError("the initial ML framework requires model_scope=pooled")
        if self.target != "future_mid_return_basis_points":
            raise ValueError("unsupported ML target")
        if not 5 <= self.lookback_steps <= 240:
            raise ValueError("lookback_steps must be between 5 and 240")
        if not 1 <= self.horizon_steps <= 120:
            raise ValueError("horizon_steps must be between 1 and 120")
        if self.train_percent + self.validation_percent + self.holdout_percent != 100:
            raise ValueError("chronological split percentages must sum to 100")
        if min(self.train_percent, self.validation_percent, self.holdout_percent) < 10:
            raise ValueError("every chronological split must receive at least 10 percent")
        if min(
            self.minimum_train_rows,
            self.minimum_validation_rows,
            self.minimum_holdout_rows,
        ) < 1:
            raise ValueError("minimum split row counts must be positive")
        if not self.autotune_enabled:
            raise ValueError("the baseline framework requires bounded autotuning")
        if self.autotune_metric != "walk_forward_mean_absolute_error_basis_points":
            raise ValueError("unsupported autotune metric")
        if not 1 <= self.autotune_max_candidates <= 32:
            raise ValueError("autotune_max_candidates must be between 1 and 32")
        if len(self.autotune_ridge_lambdas) > self.autotune_max_candidates:
            raise ValueError("autotune candidate list exceeds its reviewed cap")
        if not 1 <= self.autotune_workers <= 16:
            raise ValueError("autotune_workers must be between 1 and 16")
        if not 2 <= self.walk_forward_folds <= 10:
            raise ValueError("walk_forward_folds must be between 2 and 10")
        if self.random_shuffle:
            raise ValueError("random_shuffle must remain false for time-series evaluation")
        if self.dedicated_security_models_enabled:
            raise ValueError("dedicated security models are gated off in the initial framework")
        if self.dedicated_security_minimum_rows < 1_000:
            raise ValueError("dedicated security model minimum must be at least 1000 rows")
        if self.dedicated_security_required_improvement_bps < 0.0:
            raise ValueError("dedicated security improvement threshold cannot be negative")
        if self.prediction_to_action_permitted or self.broker_routing_permitted:
            raise ValueError("ML predictions cannot route or authorize actions")
        if not 100 <= self.input_max_rows <= 5_000_000:
            raise ValueError("input_max_rows must be between 100 and 5000000")


def _integer(value: str, label: str) -> int:
    if not value.isdigit():
        raise ValueError(f"{label} must be a non-negative integer")
    return int(value)


def _boolean(value: str, label: str) -> bool:
    if value == "true":
        return True
    if value == "false":
        return False
    raise ValueError(f"{label} must be true or false")


def _decimal(value: str, label: str) -> float:
    try:
        parsed = Decimal(value)
    except InvalidOperation as error:
        raise ValueError(f"{label} must contain decimal values") from error
    if not parsed.is_finite():
        raise ValueError(f"{label} must contain finite values")
    return float(parsed)
