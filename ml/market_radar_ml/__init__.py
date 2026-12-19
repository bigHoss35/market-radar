"""Point-in-time-safe research primitives for Market Radar.

This package is deliberately standard-library-only.  It creates experimental
model artifacts for retrospective evaluation; it has no broker or order path.
"""

from .configuration import MlConfiguration
from .dataset import FeatureRow, Observation, build_feature_rows, chronological_split
from .pipeline import build_fictional_observations, run_pipeline

__all__ = [
    "FeatureRow",
    "MlConfiguration",
    "Observation",
    "build_feature_rows",
    "build_fictional_observations",
    "chronological_split",
    "run_pipeline",
]
