import json
from pathlib import Path
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "ml"))

from market_radar_ml.configuration import MlConfiguration  # noqa: E402
from market_radar_ml.dataset import (  # noqa: E402
    FEATURE_NAMES,
    build_feature_rows,
    chronological_split,
)
from market_radar_ml.pipeline import (  # noqa: E402
    build_fictional_observations,
    code_fingerprint,
    run_pipeline,
    write_artifacts,
)


class MlFrameworkTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.config_text = (ROOT / "config" / "v2-ml-baseline.conf").read_text(
            encoding="utf-8"
        )
        cls.config = MlConfiguration.parse(cls.config_text)
        cls.observations = build_fictional_observations()
        cls.code_fingerprint = code_fingerprint(
            ROOT / "ml" / "market_radar_ml", ROOT / "scripts" / "run-ml-baseline.py"
        )

    def test_config_is_strict_pooled_and_cannot_route_predictions(self):
        self.assertEqual(self.config.model_scope, "pooled")
        self.assertFalse(self.config.dedicated_security_models_enabled)
        self.assertFalse(self.config.prediction_to_action_permitted)
        self.assertFalse(self.config.broker_routing_permitted)
        for mutation in (
            self.config_text.replace("random_shuffle=false", "random_shuffle=true"),
            self.config_text.replace(
                "dedicated_security_models_enabled=false",
                "dedicated_security_models_enabled=true",
            ),
            self.config_text.replace(
                "prediction_to_action_permitted=false",
                "prediction_to_action_permitted=true",
            ),
            self.config_text + "unknown_key=value\n",
        ):
            with self.assertRaises(ValueError):
                MlConfiguration.parse(mutation)

    def test_feature_rows_keep_knowledge_and_label_time_separate(self):
        rows = build_feature_rows(self.observations, self.config)
        self.assertEqual(len({row.listing_id for row in rows}), 4)
        self.assertTrue(all(row.as_of_knowledge_time_utc < row.label_matured_at_utc for row in rows))
        self.assertTrue(all(len(row.features) == len(FEATURE_NAMES) for row in rows))
        self.assertTrue(all(row.feature_event_ids for row in rows))
        self.assertTrue(all(row.label_source_event_id not in row.feature_event_ids for row in rows))

    def test_split_is_chronological_purged_and_has_a_sealed_holdout(self):
        rows = build_feature_rows(self.observations, self.config)
        split = chronological_split(rows, self.config)
        self.assertGreater(split.train_purged_rows, 0)
        self.assertGreater(split.validation_purged_rows, 0)
        self.assertTrue(
            all(row.label_matured_at_utc < split.validation_start_utc for row in split.train)
        )
        self.assertTrue(
            all(row.label_matured_at_utc < split.holdout_start_utc for row in split.validation)
        )
        self.assertTrue(
            all(row.as_of_knowledge_time_utc >= split.holdout_start_utc for row in split.holdout)
        )

    def test_autotune_is_bounded_deterministic_and_never_promotes(self):
        first = run_pipeline(self.observations, self.config, self.code_fingerprint)
        second = run_pipeline(self.observations, self.config, self.code_fingerprint)
        self.assertEqual(first["report"], second["report"])
        report = first["report"]
        card = report["model_card"]
        self.assertEqual(card["status"], "experimental-challenger")
        self.assertEqual(len(card["autotune"]["candidates"]), 5)
        self.assertFalse(card["autotune"]["automatic_promotion_permitted"])
        self.assertFalse(report["orders_permitted"])
        self.assertTrue(
            all(
                prediction["status"] == "experimental-unverified-derived-claim"
                and not prediction["prediction_to_action_permitted"]
                for prediction in first["predictions"]
            )
        )

    def test_manifests_are_fingerprinted_and_artifacts_are_immutable(self):
        result = run_pipeline(self.observations, self.config, self.code_fingerprint)
        manifest = result["dataset_manifest"]
        self.assertTrue(manifest["point_in_time_safe"])
        self.assertTrue(manifest["future_labels_separate"])
        self.assertEqual(manifest["security_count"], 4)
        self.assertEqual(
            {item["status"] for item in manifest["leakage_checks"]}, {"pass"}
        )
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            first_paths = write_artifacts(output, result)
            second_paths = write_artifacts(output, result)
            self.assertEqual(first_paths, second_paths)
            loaded = json.loads((output / "report.json").read_text(encoding="utf-8"))
            self.assertEqual(loaded["report_fingerprint"], result["report"]["report_fingerprint"])
            (output / "report.json").write_text("{}\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                write_artifacts(output, result)

    def test_schema_and_model_card_make_security_specific_gate_explicit(self):
        for relative in (
            "ml/schemas/dataset-manifest.schema.json",
            "ml/schemas/model-card.schema.json",
            "ml/schemas/data-materialization.schema.json",
        ):
            schema = json.loads((ROOT / relative).read_text(encoding="utf-8"))
            self.assertEqual(schema["additionalProperties"], False)
        result = run_pipeline(self.observations, self.config, self.code_fingerprint)
        gate = result["model_card"]["security_specific_model_gate"]
        self.assertFalse(gate["enabled"])
        self.assertGreaterEqual(gate["minimum_mature_rows"], 1_000)
        self.assertTrue(gate["requires_human_review"])


if __name__ == "__main__":
    unittest.main()
