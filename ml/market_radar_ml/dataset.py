"""Knowledge-time-safe feature and label construction."""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
import hashlib
import json
from typing import Iterable

from .configuration import MlConfiguration


FEATURE_NAMES = (
    "return_1_basis_points",
    "return_3_basis_points",
    "moving_mean_gap_basis_points",
    "mean_absolute_move_basis_points",
    "spread_basis_points",
    "volume_gap_basis_points",
    "semantic_state_code",
)

SEMANTIC_STATE_CODES = {
    "Unknown": 0.0,
    "Range-bound": 1.0,
    "Rising trend": 2.0,
    "Downward slide": 3.0,
    "Expanded volatility": 4.0,
}

OBSERVATION_FIELDS = {
    "entity_id",
    "security_id",
    "listing_id",
    "observed_at_utc",
    "known_at_utc",
    "price_micros",
    "bid_micros",
    "ask_micros",
    "volume",
    "semantic_state",
    "source_event_id",
    "fictional",
}


@dataclass(frozen=True)
class Observation:
    entity_id: str
    security_id: str
    listing_id: str
    observed_at_utc: str
    known_at_utc: str
    price_micros: int
    bid_micros: int
    ask_micros: int
    volume: int
    semantic_state: str
    source_event_id: str
    fictional: bool

    @classmethod
    def from_mapping(cls, value: dict[str, object]) -> "Observation":
        unknown = value.keys() - OBSERVATION_FIELDS
        missing = OBSERVATION_FIELDS - value.keys()
        if unknown or missing:
            raise ValueError(
                f"observation fields differ; missing={sorted(missing)} unknown={sorted(unknown)}"
            )
        observation = cls(
            entity_id=_text(value["entity_id"], "entity_id"),
            security_id=_text(value["security_id"], "security_id"),
            listing_id=_text(value["listing_id"], "listing_id"),
            observed_at_utc=_timestamp(value["observed_at_utc"], "observed_at_utc"),
            known_at_utc=_timestamp(value["known_at_utc"], "known_at_utc"),
            price_micros=_positive_integer(value["price_micros"], "price_micros"),
            bid_micros=_positive_integer(value["bid_micros"], "bid_micros"),
            ask_micros=_positive_integer(value["ask_micros"], "ask_micros"),
            volume=_positive_integer(value["volume"], "volume"),
            semantic_state=_text(value["semantic_state"], "semantic_state"),
            source_event_id=_text(value["source_event_id"], "source_event_id"),
            fictional=value["fictional"] if isinstance(value["fictional"], bool) else False,
        )
        observation.validate()
        return observation

    def validate(self) -> None:
        if not self.fictional:
            raise ValueError("the initial ML baseline accepts fictional observations only")
        if self.bid_micros > self.ask_micros:
            raise ValueError("observation has a crossed market")
        if self.semantic_state not in SEMANTIC_STATE_CODES:
            raise ValueError(f"unsupported semantic state: {self.semantic_state}")
        if _parse_timestamp(self.known_at_utc) < _parse_timestamp(self.observed_at_utc):
            raise ValueError("known_at_utc cannot precede observed_at_utc in the fixture")

    def to_mapping(self) -> dict[str, object]:
        return {
            "entity_id": self.entity_id,
            "security_id": self.security_id,
            "listing_id": self.listing_id,
            "observed_at_utc": self.observed_at_utc,
            "known_at_utc": self.known_at_utc,
            "price_micros": self.price_micros,
            "bid_micros": self.bid_micros,
            "ask_micros": self.ask_micros,
            "volume": self.volume,
            "semantic_state": self.semantic_state,
            "source_event_id": self.source_event_id,
            "fictional": self.fictional,
        }


@dataclass(frozen=True)
class FeatureRow:
    row_id: str
    entity_id: str
    security_id: str
    listing_id: str
    as_of_knowledge_time_utc: str
    label_matured_at_utc: str
    feature_set_version: str
    label_definition_version: str
    features: tuple[float, ...]
    target_basis_points: float
    feature_event_ids: tuple[str, ...]
    label_source_event_id: str

    def to_mapping(self) -> dict[str, object]:
        return {
            "row_id": self.row_id,
            "entity_id": self.entity_id,
            "security_id": self.security_id,
            "listing_id": self.listing_id,
            "as_of_knowledge_time_utc": self.as_of_knowledge_time_utc,
            "label_matured_at_utc": self.label_matured_at_utc,
            "feature_set_version": self.feature_set_version,
            "label_definition_version": self.label_definition_version,
            "features": {
                name: round(self.features[index], 9)
                for index, name in enumerate(FEATURE_NAMES)
            },
            "target_basis_points": round(self.target_basis_points, 9),
            "feature_event_ids": list(self.feature_event_ids),
            "label_source_event_id": self.label_source_event_id,
        }


@dataclass(frozen=True)
class DatasetSplit:
    train: tuple[FeatureRow, ...]
    validation: tuple[FeatureRow, ...]
    holdout: tuple[FeatureRow, ...]
    train_purged_rows: int
    validation_purged_rows: int
    validation_start_utc: str
    holdout_start_utc: str

    def summary(self) -> dict[str, object]:
        return {
            "method": "chronological-purged",
            "random_shuffle": False,
            "train_rows": len(self.train),
            "validation_rows": len(self.validation),
            "holdout_rows": len(self.holdout),
            "train_purged_rows": self.train_purged_rows,
            "validation_purged_rows": self.validation_purged_rows,
            "validation_start_utc": self.validation_start_utc,
            "holdout_start_utc": self.holdout_start_utc,
        }


def build_feature_rows(
    observations: Iterable[Observation], config: MlConfiguration
) -> tuple[FeatureRow, ...]:
    values = tuple(observations)
    if len(values) > config.input_max_rows:
        raise ValueError("ML input exceeds input_max_rows")
    if len({item.source_event_id for item in values}) != len(values):
        raise ValueError("source event identifiers must be unique")

    grouped: dict[str, list[Observation]] = {}
    for observation in values:
        observation.validate()
        grouped.setdefault(observation.listing_id, []).append(observation)

    rows: list[FeatureRow] = []
    for listing_id, series in sorted(grouped.items()):
        series.sort(key=lambda item: (item.known_at_utc, item.source_event_id))
        for previous, current in zip(series, series[1:]):
            if current.known_at_utc <= previous.known_at_utc:
                raise ValueError(f"knowledge times must strictly increase for {listing_id}")
        first_index = max(config.lookback_steps - 1, 3)
        stop_index = len(series) - config.horizon_steps
        for index in range(first_index, stop_index):
            current = series[index]
            future = series[index + config.horizon_steps]
            window = series[index - config.lookback_steps + 1 : index + 1]
            prices = [item.price_micros for item in window]
            moves = [
                _basis_points(prices[position], prices[position - 1])
                for position in range(1, len(prices))
            ]
            mean_price = sum(prices) / len(prices)
            mean_volume = sum(item.volume for item in window) / len(window)
            midpoint = (current.bid_micros + current.ask_micros) / 2.0
            future_midpoint = (future.bid_micros + future.ask_micros) / 2.0
            features = (
                _basis_points(current.price_micros, series[index - 1].price_micros),
                _basis_points(current.price_micros, series[index - 3].price_micros),
                _basis_points(current.price_micros, mean_price),
                sum(abs(value) for value in moves) / len(moves),
                (current.ask_micros - current.bid_micros) / midpoint * 10_000.0,
                (current.volume - mean_volume) / mean_volume * 10_000.0,
                SEMANTIC_STATE_CODES[current.semantic_state],
            )
            target = (future_midpoint - midpoint) / midpoint * 10_000.0
            identity = {
                "listing_id": current.listing_id,
                "as_of": current.known_at_utc,
                "label_matured_at": future.known_at_utc,
                "feature_set_version": config.feature_set_version,
                "label_definition_version": config.label_definition_version,
                "feature_event_ids": [item.source_event_id for item in window],
                "label_source_event_id": future.source_event_id,
            }
            row_id = "sha256:" + hashlib.sha256(
                _canonical_json(identity).encode("utf-8")
            ).hexdigest()
            rows.append(
                FeatureRow(
                    row_id=row_id,
                    entity_id=current.entity_id,
                    security_id=current.security_id,
                    listing_id=current.listing_id,
                    as_of_knowledge_time_utc=current.known_at_utc,
                    label_matured_at_utc=future.known_at_utc,
                    feature_set_version=config.feature_set_version,
                    label_definition_version=config.label_definition_version,
                    features=features,
                    target_basis_points=target,
                    feature_event_ids=tuple(item.source_event_id for item in window),
                    label_source_event_id=future.source_event_id,
                )
            )
    rows.sort(key=lambda item: (item.as_of_knowledge_time_utc, item.listing_id, item.row_id))
    if not rows:
        raise ValueError("no ML rows could be built from the observations")
    return tuple(rows)


def chronological_split(
    rows: tuple[FeatureRow, ...], config: MlConfiguration
) -> DatasetSplit:
    times = sorted({row.as_of_knowledge_time_utc for row in rows})
    if len(times) < 5:
        raise ValueError("not enough distinct knowledge times for chronological splitting")
    train_time_count = max(1, len(times) * config.train_percent // 100)
    validation_time_count = max(1, len(times) * config.validation_percent // 100)
    if train_time_count + validation_time_count >= len(times):
        raise ValueError("chronological split leaves no holdout times")
    validation_start = times[train_time_count]
    holdout_start = times[train_time_count + validation_time_count]

    raw_train = tuple(row for row in rows if row.as_of_knowledge_time_utc < validation_start)
    raw_validation = tuple(
        row
        for row in rows
        if validation_start <= row.as_of_knowledge_time_utc < holdout_start
    )
    holdout = tuple(row for row in rows if row.as_of_knowledge_time_utc >= holdout_start)
    train = tuple(
        row for row in raw_train if row.label_matured_at_utc < validation_start
    )
    validation = tuple(
        row for row in raw_validation if row.label_matured_at_utc < holdout_start
    )
    split = DatasetSplit(
        train=train,
        validation=validation,
        holdout=holdout,
        train_purged_rows=len(raw_train) - len(train),
        validation_purged_rows=len(raw_validation) - len(validation),
        validation_start_utc=validation_start,
        holdout_start_utc=holdout_start,
    )
    if len(train) < config.minimum_train_rows:
        raise ValueError("training split is below minimum_train_rows")
    if len(validation) < config.minimum_validation_rows:
        raise ValueError("validation split is below minimum_validation_rows")
    if len(holdout) < config.minimum_holdout_rows:
        raise ValueError("holdout split is below minimum_holdout_rows")
    if any(row.label_matured_at_utc >= validation_start for row in train):
        raise AssertionError("training labels overlap the validation period")
    if any(row.label_matured_at_utc >= holdout_start for row in validation):
        raise AssertionError("validation labels overlap the holdout period")
    return split


def dataset_fingerprint(rows: Iterable[FeatureRow]) -> str:
    digest = hashlib.sha256()
    for row in rows:
        digest.update(_canonical_json(row.to_mapping()).encode("utf-8"))
        digest.update(b"\n")
    return "sha256:" + digest.hexdigest()


def _basis_points(current: float, prior: float) -> float:
    if prior <= 0:
        raise ValueError("basis-point denominator must be positive")
    return (current - prior) / prior * 10_000.0


def _canonical_json(value: object) -> str:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


def _parse_timestamp(value: str) -> datetime:
    return datetime.fromisoformat(value.replace("Z", "+00:00"))


def _timestamp(value: object, label: str) -> str:
    text = _text(value, label)
    if not text.endswith("Z") or "." not in text:
        raise ValueError(f"{label} must be a fractional UTC timestamp ending in Z")
    parsed = _parse_timestamp(text)
    if parsed.utcoffset() is None or parsed.utcoffset().total_seconds() != 0:
        raise ValueError(f"{label} must be UTC")
    return text


def _text(value: object, label: str) -> str:
    if not isinstance(value, str) or not value or len(value) > 512:
        raise ValueError(f"{label} must be a non-empty bounded string")
    if any(ord(character) < 32 for character in value):
        raise ValueError(f"{label} cannot contain control characters")
    return value


def _positive_integer(value: object, label: str) -> int:
    if not isinstance(value, int) or isinstance(value, bool) or value <= 0:
        raise ValueError(f"{label} must be a positive integer")
    return value
