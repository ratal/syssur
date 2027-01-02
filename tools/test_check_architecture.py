import unittest

from check_architecture import architecture_errors, crate_dependencies


class ArchitectureCheckTest(unittest.TestCase):
    def test_workspace_dependencies_are_found_in_all_manifest_sections(self) -> None:
        manifest = """
[dependencies]
syssur-model = { workspace = true }

[target.'cfg(not(target_arch = "wasm32"))'.dev-dependencies]
syssur-lang = { workspace = true, optional = true }
serde = { workspace = true }
"""
        self.assertEqual(
            crate_dependencies(manifest),
            {"syssur-model", "syssur-lang"},
        )

    def test_same_or_higher_layer_dependency_is_rejected(self) -> None:
        errors = architecture_errors(
            {
                "syssur-model": "[dependencies]\nserde = \"1\"\n",
                "syssur-lang": "[dependencies]\nsyssur-model = { workspace = true }\n",
                "syssur-analysis": "[dependencies]\nsyssur-server = { workspace = true }\n",
            }
        )
        self.assertEqual(
            errors,
            [
                "syssur-analysis (layer 2) depends on same/higher layer "
                "syssur-server (layer 4)"
            ],
        )


if __name__ == "__main__":
    unittest.main()
