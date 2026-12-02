"""Real CLI/daemon upgrade boundary; run after building forgeup/forge/forge-server.

All subprocesses use a private FORGEUP_HOME. No installed registry is touched.
Both registered revisions are the same build, so the source store is either the
one its daemon wrote (schema 21, a same-schema transfer) or a schema 20 store built
from the frozen contract and the synthetic rows (the 20 to 21 step).
"""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get("FORGE_TEST_BIN_DIR", ROOT / "target/release"))
SCHEMA_20 = ROOT / "crates/store/src/upgrade/schema20.sql"
SYNTHETIC_20 = ROOT / "crates/store/tests/fixtures/schema20_synthetic.sql"
COMPARE = ROOT / "tests/compare_schema_20_to_21.py"


class StateUpgradeTests(unittest.TestCase):
    def command(self, program, *arguments, success=True):
        result = subprocess.run(
            [str(BIN / program), *arguments], env=self.environment,
            cwd=self.workspace, text=True, capture_output=True, timeout=30,
            check=False,
        )
        if success:
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        else:
            self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        return result

    def setUpRevisions(self, temporary):
        self.workspace = Path(temporary).resolve()
        home = self.workspace / "forgeup"
        self.environment = {
            key: value for key, value in os.environ.items()
            if not key.startswith(("FORGE_", "FORGEUP_"))
        }
        self.environment["FORGEUP_HOME"] = str(home)
        selectors = {}
        for label in ("old", "new"):
            selectors[label] = self.command(
                "forgeup", "register", "--source-label", label,
                "--cli", str(BIN / "forge"), "--daemon", str(BIN / "forge-server"),
                "--local-build-alias", label,
            ).stdout.strip()
        state = home / "data/state"
        return state / selectors["old"] / "forge.db", state / selectors["new"] / "forge.db"

    def prepare_and_activate(self, source, migrations):
        source_bytes = source.read_bytes()
        plan = json.loads(self.command("forgeup", "upgrade", "plan", "--from", "old", "--to", "new").stdout)
        self.assertEqual(plan["blockers"], [])
        self.assertEqual(plan["migrations"], migrations)
        self.command("forgeup", "upgrade", "prepare", "--from", "old", "--to", "new", "--confirm-agents-stopped")
        self.assertEqual(source.read_bytes(), source_bytes)
        self.command("forgeup", "use", "new", success=False)
        self.command("forgeup", "upgrade", "activate", "--to", "new", "--confirm-agents-stopped")
        self.assertEqual(source.read_bytes(), source_bytes)

    def test_a_schema_21_store_transfers_with_its_records(self):
        with tempfile.TemporaryDirectory(prefix="forge-upgrade-e2e-") as temporary:
            source, _ = self.setUpRevisions(temporary)
            try:
                self.command("forgeup", "use", "old")
                self.command("forgeup", "daemon", "start")
                self.command("forge", "workspace", "add", "personal", "--root", str(self.workspace))
                record = json.loads(self.command("forge", "record", "open", "--workspace", "personal", "--no-projects", "--body", "Preserve my record", "--json").stdout)
                identity = str(record["id"])
                self.command("forge", "record", "comment", identity, "--workspace", "personal", "--message", "Preserve my comment")
                self.command("forge", "record", "start", identity, "--workspace", "personal")
                self.command("forge", "record", "done", identity, "--workspace", "personal", "--resolution", "Ordinary historical closure")
                before = self.command("forge", "record", "show", identity, "--workspace", "personal", "--json").stdout
                history = self.command("forge", "record", "updates", identity, "--workspace", "personal", "--json").stdout
                comments = self.command("forge", "record", "comments", identity, "--workspace", "personal", "--json").stdout
                # Running managed daemons must block execution even if the DB is otherwise eligible.
                self.command("forgeup", "upgrade", "prepare", "--from", "old", "--to", "new", "--confirm-agents-stopped", success=False)
                self.command("forgeup", "daemon", "stop")
                self.prepare_and_activate(source, [])
                # Ordinary Forge commands start only the now-activated target.
                self.assertEqual(self.command("forge", "record", "show", identity, "--workspace", "personal", "--json").stdout, before)
                self.assertEqual(self.command("forge", "record", "updates", identity, "--workspace", "personal", "--json").stdout, history)
                self.assertEqual(self.command("forge", "record", "comments", identity, "--workspace", "personal", "--json").stdout, comments)
                self.command("forgeup", "use", "old", success=False)
                self.command("forgeup", "daemon", "stop")
                self.command("forgeup", "upgrade", "cleanup", "--to", "new")
                self.command("forgeup", "use", "old", "--acknowledge-divergence")
            finally:
                self.command("forgeup", "daemon", "stop")

    def test_a_schema_20_store_upgrades_and_compares_equal(self):
        with tempfile.TemporaryDirectory(prefix="forge-upgrade-e2e-") as temporary:
            source, destination = self.setUpRevisions(temporary)
            try:
                source.unlink()
                with sqlite3.connect(source) as connection:
                    connection.executescript(SCHEMA_20.read_text())
                    connection.executescript(SYNTHETIC_20.read_text())
                connection.close()
                self.prepare_and_activate(source, [[20, 21]])
                compared = subprocess.run(
                    [sys.executable, "-I", str(COMPARE), str(source), str(destination)],
                    text=True, capture_output=True, check=False,
                )
                self.assertEqual(compared.returncode, 0, compared.stdout + compared.stderr)
                shown = json.loads(self.command("forge", "record", "show", "2", "--workspace", "main", "--json").stdout)
                self.assertEqual(shown["body"], "Task with work")
            finally:
                self.command("forgeup", "daemon", "stop")


if __name__ == "__main__":
    unittest.main()
