import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


class SecretBoundaryContractTests(unittest.TestCase):
    def test_connector_config_contains_references_not_values(self):
        config = (ROOT / "config" / "v2-connectors.conf").read_text(encoding="utf-8")
        self.assertIn("alpaca.enabled=false", config)
        self.assertIn("file:/run/secrets/market-radar/", config)
        self.assertIn("alpaca.allow_environment_secrets=false", config)
        self.assertNotRegex(config, r"(?m)^[^#\n]*(api[_-]?key|secret[_-]?key)\s*=\s*(?!file:).+$")

    def test_secret_wrapper_is_redacted_bounded_and_zeroed(self):
        source = (ROOT / "crates" / "secrets" / "src" / "lib.rs").read_text(
            encoding="utf-8"
        )
        for required in (
            "SecretValue([REDACTED])",
            "self.bytes.fill(0)",
            "MAX_SECRET_BYTES",
            "environment secrets are disabled in production mode",
            "resolves outside the allowed root",
            "MacOsKeychainVault",
            '"-w",',
            ".stdin(Stdio::piped())",
            "encoded.fill(0)",
        ):
            self.assertIn(required, source)
        self.assertNotIn("impl Clone for SecretValue", source)
        self.assertNotIn("impl std::fmt::Display for SecretValue", source)
        self.assertNotIn("derive(Debug, Clone)\npub struct AlpacaCredentialPair", source)

    def test_repository_has_no_common_private_key_or_aws_key_material(self):
        ignored_parts = {".git", "target", "node_modules", "dist", "generated"}
        findings = []
        for path in ROOT.rglob("*"):
            if not path.is_file() or any(part in ignored_parts for part in path.parts):
                continue
            try:
                text = path.read_text(encoding="utf-8")
            except (UnicodeDecodeError, OSError):
                continue
            if "BEGIN " + "PRIVATE KEY" in text:
                findings.append(str(path.relative_to(ROOT)))
            if re.search(r"AKIA[0-9A-Z]{16}", text):
                findings.append(str(path.relative_to(ROOT)))
        self.assertEqual(findings, [])


if __name__ == "__main__":
    unittest.main()
