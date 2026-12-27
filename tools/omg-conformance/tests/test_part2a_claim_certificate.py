import sys
import unittest
import json
import tempfile
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS_DIR.parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from generate_part2a_claim_certificate import build_certificate  # noqa: E402


class Part2aClaimCertificateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        reports = REPO_ROOT / "target/omg-conformance"
        required = [
            reports / "audit_identity.json",
            reports / "report.json",
            reports / "xmi_implied_diff.json",
            reports / "library_phase6.json",
            reports / "production_coverage.json",
        ]
        if not all(path.is_file() for path in required):
            raise unittest.SkipTest("generated Phase 0-6 reports are unavailable")
        cls.certificate = build_certificate(
            TOOLS_DIR / "part2a_requirements.json",
            reports / "audit_identity.json",
            reports / "report.json",
            reports / "xmi_implied_diff.json",
            reports / "library_phase6.json",
            reports / "production_coverage.json",
            TOOLS_DIR / "textual_production_blockers.json",
            TOOLS_DIR / "library_phase6_blockers.json",
        )

    def test_current_evidence_cannot_establish_a_full_claim(self):
        certificate = self.certificate
        self.assertFalse(certificate["claim"]["fully_conformant"])
        self.assertFalse(certificate["claim"]["release_gate_passed"])
        self.assertEqual(certificate["claim"]["result"], "FAIL")
        self.assertEqual(certificate["aggregate"]["requirements"], 4330)
        self.assertEqual(
            certificate["aggregate"]["status_counts"],
            {
                "partial": 94,
                "unsupported": 2089,
                "verified": 2147,
            },
        )
        self.assertTrue(
            all(
                requirement["status_reviewed"]
                for requirement in certificate["requirements"]
                if requirement["status"] != "unsupported"
            )
        )

    def test_nonzero_independent_suite_status_is_a_certificate_blocker(self):
        reports = REPO_ROOT / "target/omg-conformance"
        with tempfile.TemporaryDirectory() as directory:
            statuses = Path(directory) / "full_suite_statuses.json"
            statuses.write_text(
                json.dumps(
                    {
                        "library_exit": 1,
                        "graphical_strict_audit_exit": 0,
                        "semantic_xmi_exit": 0,
                    }
                ),
                encoding="utf-8",
            )
            certificate = build_certificate(
                TOOLS_DIR / "part2a_requirements.json",
                reports / "audit_identity.json",
                reports / "report.json",
                reports / "xmi_implied_diff.json",
                reports / "library_phase6.json",
                reports / "production_coverage.json",
                TOOLS_DIR / "textual_production_blockers.json",
                TOOLS_DIR / "library_phase6_blockers.json",
                statuses,
            )
        blocker = next(
            item
            for item in certificate["blockers"]
            if item["id"] == "INDEPENDENT-SUITE-FAILURE"
        )
        self.assertEqual(blocker["failed_suites"], {"library_exit": 1})
        self.assertFalse(certificate["claim"]["fully_conformant"])

    def test_exact_graphical_textual_and_semantic_blockers_are_preserved(self):
        evidence = self.certificate["evidence"]
        self.assertEqual(
            evidence["graphical_strict_audit"],
            {
                "workspaces": 118,
                "passed": 15,
                "local_gap_workspaces": 103,
                "parse_errors": 0,
                "exact_upstream_parse_diagnostics": 20,
                "missing_elements": 2216,
                "shape_mismatches": 0,
                "missing_edges": 21,
                "svg_errors": 0,
            },
        )
        self.assertEqual(evidence["textual"]["verified"], 1352)
        self.assertEqual(evidence["textual"]["unsupported"], 0)
        self.assertEqual(evidence["textual"]["blocked_upstream"], 0)
        self.assertEqual(evidence["semantic_phase4"]["verified_rule_count"], 50)
        self.assertEqual(evidence["semantic_phase4"]["verified_requirement_count"], 66)
        self.assertEqual(evidence["semantic_phase4"]["partial_rule_count"], 0)
        self.assertEqual(
            len(evidence["semantic_phase4"]["registered_unimplemented_rules"]),
            52,
        )
        self.assertEqual(
            evidence["semantic_phase4"]["registered_unimplemented_rule_count"],
            52,
        )
        self.assertEqual(evidence["semantic_xmi"]["elements"]["missing"], 63343)
        self.assertEqual(evidence["semantic_xmi"]["elements"]["unexpected"], 22649)
        self.assertEqual(evidence["semantic_xmi"]["elements"]["mismatched"], 20)
        self.assertEqual(
            evidence["semantic_xmi"]["relationships"]["missing"], 260767
        )
        self.assertEqual(
            evidence["semantic_xmi"]["relationships"]["unexpected"], 65814
        )
        self.assertEqual(
            evidence["semantic_xmi"]["relationships"]["mismatched"], 3353
        )

    def test_library_uuid_and_interchange_blockers_are_release_blocking(self):
        library = self.certificate["evidence"]["library"]
        self.assertEqual(library["base_xmi"]["artifacts"], 94)
        self.assertEqual(library["implied_xmi"]["artifacts"], 94)
        self.assertEqual(library["base_xmi"]["missing_uuid_ids"], 90178)
        self.assertEqual(library["implied_xmi"]["missing_uuid_ids"], 386061)
        self.assertEqual(library["base_xmi"]["artifacts_with_canonical_blockers"], 94)
        self.assertEqual(
            library["implied_xmi"]["artifacts_with_canonical_blockers"], 94
        )
        blocker_ids = {item["id"] for item in self.certificate["blockers"]}
        self.assertIn("INTERCHANGE-OFFICIAL-XMI", blocker_ids)
        self.assertIn("LIBRARY-UUID-XMI", blocker_ids)
        self.assertIn("LIBRARY-PREPARED-CANONICAL-DRIFT", blocker_ids)

    def test_exact_library_registry_matches_generated_blocker_report(self):
        reports = REPO_ROOT / "target/omg-conformance"
        generated = json.loads(
            (reports / "library_phase6.json").read_text(encoding="utf-8")
        )
        registry = json.loads(
            (TOOLS_DIR / "library_phase6_blockers.json").read_text(encoding="utf-8")
        )
        for name in ("base_xmi", "implied_xmi"):
            actual = [
                {
                    "path": item["path"],
                    "elements": item["elements"],
                    "missing_uuid_count": len(item["missing_uuid_ids"]),
                    "uuid_blocker_digest": item["uuid_blocker_digest"],
                    "canonical_blocker": item["canonical_blocker"],
                }
                for item in generated[name]
            ]
            self.assertEqual(actual, registry[name])
        self.assertEqual(
            generated["official_prepared_canonical_blocker"],
            registry["official_prepared_canonical_blocker"],
        )


if __name__ == "__main__":
    unittest.main()
