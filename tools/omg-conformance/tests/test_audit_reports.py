import json
import sys
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from finalize_audit_reports import (  # noqa: E402
    diagnostic_fingerprint,
    normalize_report,
)


class ExactDiagnosticClassificationTests(unittest.TestCase):
    def setUp(self):
        self.identity = {
            "release": {"revision": "release-rev"},
            "toolkit": {"revision": "toolkit-rev"},
        }
        known_diagnostic = {
            "file": "validation/example.sysml",
            "offset": 12,
            "message": "known parser ambiguity",
        }
        known_diagnostic["fingerprint"] = diagnostic_fingerprint(
            known_diagnostic["file"],
            known_diagnostic["offset"],
            known_diagnostic["message"],
        )
        self.known = {
            "scope": {
                "release_revision": "release-rev",
                "toolkit_revision": "toolkit-rev",
            },
            "parse_diagnostics": [known_diagnostic],
        }

    def report(self):
        return {
            "workspaces": [
                {
                    "suite": "validation",
                    "theme": "example",
                    "id": "validation/example",
                    "parse_errors": [
                        "validation/example.sysml:13: a new local regression"
                    ],
                    "upstream_parse_errors": [
                        "validation/example.sysml:12: known parser ambiguity"
                    ],
                    "missing_elements": [],
                    "shape_mismatches": [],
                    "missing_edges": [],
                    "svg_errors": [],
                }
            ]
        }

    def test_only_exact_diagnostic_is_upstream(self):
        report = normalize_report(self.report(), self.identity, self.known, 0)

        self.assertEqual(
            report["workspaces"][0]["parse_errors"],
            ["validation/example.sysml:13: a new local regression"],
        )
        self.assertEqual(
            report["workspaces"][0]["upstream_parse_errors"],
            ["validation/example.sysml:12: known parser ambiguity"],
        )
        self.assertEqual(report["suites"]["validation"]["syssur_gap_workspaces"], 1)
        self.assertFalse(report["verdict"]["strict_gate"])

    def test_revision_mismatch_disables_known_gap_classification(self):
        self.identity["toolkit"]["revision"] = "different-toolkit"

        report = normalize_report(self.report(), self.identity, self.known, 0)

        self.assertEqual(len(report["workspaces"][0]["parse_errors"]), 2)
        self.assertEqual(report["workspaces"][0]["upstream_parse_errors"], [])
        self.assertFalse(report["known_gap_scope"]["matches_current_identity"])

    def test_registry_fingerprints_are_valid_json_derived_values(self):
        registry_path = TOOLS_DIR / "upstream_known_gaps.json"
        registry = json.loads(registry_path.read_text(encoding="utf-8"))

        for item in registry["parse_diagnostics"]:
            self.assertEqual(
                item["fingerprint"],
                diagnostic_fingerprint(
                    item["file"], item["offset"], item["message"]
                ),
            )


if __name__ == "__main__":
    unittest.main()
