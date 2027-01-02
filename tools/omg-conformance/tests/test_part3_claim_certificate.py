import copy
import json
import sys
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS_DIR.parents[1]
sys.path.insert(0, str(TOOLS_DIR))

from generate_part3_claim_certificate import (  # noqa: E402
    DEFAULT_REQUIREMENTS,
    build_certificate,
    operation_errors,
)


class Part3ClaimCertificateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.requirements = json.loads(
            DEFAULT_REQUIREMENTS.read_text(encoding="utf-8")
        )
        cls.route_source = (REPO_ROOT / cls.requirements["route_source"]).read_text(
            encoding="utf-8"
        )
        cls.e2e_source = (REPO_ROOT / cls.requirements["e2e_source"]).read_text(
            encoding="utf-8"
        )

    def test_all_operations_are_route_and_e2e_evidenced(self):
        certificate = build_certificate()
        self.assertEqual(certificate["claim"]["result"], "PASS")
        self.assertTrue(certificate["claim"]["fully_route_test_evidenced"])
        self.assertFalse(certificate["claim"]["fully_conformant"])
        self.assertEqual(certificate["aggregate"]["operations"], 36)
        self.assertEqual(
            certificate["aggregate"]["families"],
            {
                "ElementNavigation": 4,
                "ExternalRelationship": 2,
                "ProjectDataVersioning": 16,
                "ProjectService": 5,
                "ProjectUsage": 2,
                "QueryService": 7,
            },
        )
        self.assertEqual(certificate["blockers"], [])

    def test_checked_in_certificate_matches_current_sources(self):
        expected = json.dumps(build_certificate(), indent=2, sort_keys=True) + "\n"
        actual = (
            TOOLS_DIR / "part3_claim_certificate.json"
        ).read_text(encoding="utf-8")
        self.assertEqual(actual, expected)

    def test_missing_e2e_marker_blocks_certificate(self):
        requirements = copy.deepcopy(self.requirements)
        errors = operation_errors(
            requirements,
            self.route_source,
            self.e2e_source.replace(
                "PART3-E2E: project.delete", "PART3-E2E: renamed-marker"
            ),
        )
        self.assertTrue(
            any(
                error["id"] == "project.delete"
                and error["kind"] == "missing-e2e-marker"
                for error in errors
            )
        )

    def test_missing_route_binding_blocks_certificate(self):
        requirements = copy.deepcopy(self.requirements)
        errors = operation_errors(
            requirements,
            self.route_source.replace(
                ".put(omg_api::update_project)", ".put(omg_api::get_project)"
            ),
            self.e2e_source,
        )
        self.assertTrue(
            any(
                error["id"] == "project.update"
                and error["kind"] == "route-not-bound"
                for error in errors
            )
        )

    def test_unverified_operation_blocks_certificate(self):
        requirements = copy.deepcopy(self.requirements)
        requirements["operations"][0]["status"] = "blocking-untested"
        errors = operation_errors(requirements, self.route_source, self.e2e_source)
        self.assertTrue(
            any(
                error["id"] == "project.list"
                and error["kind"] == "untested-operation"
                for error in errors
            )
        )


if __name__ == "__main__":
    unittest.main()
