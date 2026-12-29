from __future__ import annotations

import unittest
from collections import Counter

from scripts import audit_mod_workflows as audit
from scripts.game_module_catalog import CANONICAL_MODULE_IDS


class ModWorkflowAuditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.rows = {row["module_id"]: row for row in audit.audit_rows()}

    def test_all_shipped_modules_have_explicit_current_coverage(self) -> None:
        self.assertEqual(set(self.rows), set(audit.module_ids()))
        self.assertEqual(sorted(self.rows), list(CANONICAL_MODULE_IDS))
        self.assertEqual(Counter(row["workflow_kind"] for row in self.rows.values()), {
            "steam_workshop": 10, "community_packages": 16, "native_workshop": 2, "not_modelled": 14,
        })
        self.assertEqual(Counter(row["status"] for row in self.rows.values()), {
            "supported": 11, "managed_files": 13, "external_manager": 2, "native_settings": 2, "not_modelled": 14,
        })
        self.assertEqual(sum(row["frontend_tab"] == "True" for row in self.rows.values()), 26)
        self.assertEqual(sum(row["frontend_apply"] == "True" for row in self.rows.values()), 24)

    def test_client_dependencies_and_hidden_catalog_entries_do_not_become_install_support(self) -> None:
        rimworld = self.rows["rimworld"]
        self.assertEqual((rimworld["status"], rimworld["frontend_tab"], rimworld["frontend_apply"],
                          rimworld["frontend_guardrail"], rimworld["collections"]),
                         ("not_modelled", "False", "False", "True", "False"))
        hidden = {name for name, row in self.rows.items() if row["frontend_tab"] == "False"}
        self.assertEqual(hidden, {"armareforger", "bellwright", "garrysmod", "icarus", "minecraftbedrock", "nightingale", "returntomoria", "rimworld", "romestead", "runescapedragonwilds", "scum", "spaceengineers", "starrupture", "tabletopsimulator", "theforest", "theisle"})
        self.assertEqual(self.rows["runescapedragonwilds"]["frontend_guardrail"], "False")

    def test_native_workshop_settings_do_not_claim_package_management(self) -> None:
        for module, collections in (("garrysmod", "True"), ("tabletopsimulator", "False")):
            row = self.rows[module]
            self.assertEqual((row["status"], row["package_installation"]), ("native_settings", "game_startup"))
            self.assertEqual((row["frontend_tab"], row["frontend_apply"]), ("False", "False"))
            self.assertEqual(row["collections"], collections)

    def test_managed_file_support_preserves_native_enablement_and_modrinth_boundaries(self) -> None:
        file_only = [row for row in self.rows.values() if row["status"] == "managed_files"]
        self.assertEqual({row["module_id"] for row in file_only}, {
            "abioticfactor", "corekeeper", "enshrouded", "humanitz", "left4dead2", "minecraft",
            "necesse", "rust", "sevendaystodie", "sonsoftheforest", "valheim",
            "vrising", "windrose",
        })
        self.assertTrue(all(row["manual_staging"] and not row["enablement"] for row in file_only))
        self.assertTrue(all("ownership-based deletion" in row["note"] for row in file_only))
        self.assertTrue(all("Configuration, modified and unowned files are retained" in row["note"] for row in file_only))
        self.assertTrue(all(row["collections"] == "False" for row in file_only))
        self.assertEqual({row["module_id"] for row in file_only if row["package_installation"] == "verified_thunderstore_and_local_files"},
                         {"corekeeper", "valheim", "vrising"})
        self.assertEqual(self.rows["minecraft"]["package_installation"], "local_files")
        self.assertEqual(self.rows["left4dead2"]["package_installation"], "local_files")
        self.assertEqual(self.rows["arksurvivalascended"]["package_installation"], "reference_ids_and_local_files")

    def test_external_integration_is_not_reported_as_safe_file_enablement(self) -> None:
        for module_id in ("astroneer", "satisfactory"):
            row = self.rows[module_id]
            self.assertEqual(row["status"], "external_manager")
            self.assertEqual(row["frontend_tab"], "True")
            self.assertEqual(row["frontend_apply"], "False")
            self.assertEqual(row["package_installation"], "external_manager")
            self.assertIn("generic mutations are blocked", row["note"])

    def test_apply_coverage_reads_the_domain_plan_including_grouped_cases(self) -> None:
        self.assertEqual(audit.mod_workbench_apply_ids(), {
            "dontstarve", "projectzomboid", "unturned", "arksurvivalevolved", "barotrauma",
            "conanexiles", "soulmask", "terraria",
        })
        for module_id in ("dontstarve", "projectzomboid", "barotrauma", "conanexiles", "palworld", "squad"):
            self.assertEqual(self.rows[module_id]["status"], "supported", module_id)
            self.assertEqual(self.rows[module_id]["collections"], "True", module_id)


if __name__ == "__main__":
    unittest.main()
