"""Validate skills as independent directory installs, without a Forge checkout."""

import re
import shutil
import tempfile
import unittest
from pathlib import Path
from urllib.parse import unquote, urlsplit


SKILLS = Path(__file__).resolve().parents[1] / "skills"


def local_links(document):
    """Ignore illustrative links inside fenced code examples."""
    in_fence = False
    for line in document.splitlines():
        if line.lstrip().startswith(("```", "~~~")):
            in_fence = not in_fence
        elif not in_fence:
            for target in re.findall(r"\[[^\]]*\]\(([^\s)]+)\)", line):
                url = urlsplit(target)
                if not url.scheme and not url.netloc and url.path:
                    yield unquote(url.path)


def validate_links(package):
    package = package.resolve()
    for document in package.rglob("*.md"):
        for link in local_links(document.read_text()):
            target = (document.parent / link).resolve()
            if not target.is_relative_to(package):
                raise AssertionError(f"{document.name}: link escapes skill: {link}")
            if not target.exists():
                raise AssertionError(f"{document.name}: missing reference: {link}")


def section(document, heading):
    """The text under one `##` heading of a skill document, up to the next one."""
    text = (SKILLS / document).read_text()
    found = re.search(rf"(?ms)^{re.escape(heading)}$\n(.*?)(?=^## |\Z)", text)
    if found is None:
        raise AssertionError(f"{document}: no section {heading!r}")
    return found.group(1)


class SkillPortabilityTests(unittest.TestCase):
    def test_independent_installs(self):
        skills = sorted(path.parent for path in SKILLS.glob("*/SKILL.md"))
        self.assertTrue(skills, "no skills found")
        for source in skills:
            with self.subTest(skill=source.name), tempfile.TemporaryDirectory() as root:
                # Each skill is installed alone, with neither sibling skills nor docs.
                package = Path(root) / "installed-skill"
                shutil.copytree(source, package)
                validate_links(package)

    def test_rejects_checkout_and_sibling_dependencies(self):
        for link in ("../../docs/manual.md", "../forge-records/SKILL.md", "missing.md"):
            with self.subTest(link=link), tempfile.TemporaryDirectory() as root:
                package = Path(root) / "skill"
                package.mkdir()
                (package / "SKILL.md").write_text(f"Read [reference]({link}).\n")
                with self.assertRaises(AssertionError):
                    validate_links(package)

    def test_local_companions_and_illustrative_links(self):
        with tempfile.TemporaryDirectory() as root:
            package = Path(root)
            (package / "SKILL.md").write_text(
                "Read [reference](reference.md#details).\n"
                "```markdown\n[example](../project/file.md)\n```\n"
            )
            (package / "reference.md").write_text("# Details\n")
            validate_links(package)

    def test_spec_declares_forge_records_dependency(self):
        spec = (SKILLS / "spec" / "SKILL.md").read_text()
        self.assertIn("Required skill: `forge-records`", spec)
        self.assertIn("available skills", spec)
        self.assertIn("npx skills add albizures/forge --skill forge-records", spec)
        self.assertIn("If unavailable, stop", spec)

    def test_spec_runs_only_forge_records_commands(self):
        for document in sorted((SKILLS / "spec").glob("*.md")):
            text = document.read_text()
            with self.subTest(document=document.name):
                # The old `forge` CLI, on a fenced line or in inline code.
                self.assertIsNone(re.search(r"(?m)(^\s*|`)forge\s", text))
                self.assertNotIn("endpoint", text.lower())

    def test_to_tasks_plans_one_waits_for_chain(self):
        mode = (SKILLS / "spec" / "to-tasks.md").read_text()
        self.assertIn("Linear Task Plan", mode)
        self.assertIn("--kind waits-for", mode)
        self.assertIn("forge-records record start", mode)
        # Adding to a plan: a Done Spec points the user to reopen.
        self.assertIn("record reopen", mode)
        # Where a Task's code starts.
        self.assertIn("task/<id>", mode)
        self.assertNotIn("feat/forge-", mode)
        self.assertIn("starting branch", mode)

    def test_tracker_skills_teach_no_removed_behaviour(self):
        documents = [
            *sorted((SKILLS / "forge-records").glob("*.md")),
            *sorted((SKILLS / "forge-workspaces").glob("*.md")),
            *sorted((SKILLS / "spec").glob("*.md")),
        ]
        removed = (
            "dispatch",
            "assignment",
            "agent-profile",
            "agent profile",
            "task stack",
            "stack",
            "execution-mode",
            "execution mode",
            "check-template",
            "check template",
            "unstick",
            "builds-on",
            "--resolution",
            "broker",
        )
        for document in documents:
            original = document.read_text()
            text = original.lower()
            with self.subTest(document=document.name, word="Reduce"):
                # The spec named this change before it shipped; "reducer" is fine.
                self.assertIsNone(re.search(r"\bReduce\b", original))
            for word in removed:
                with self.subTest(document=document.name, word=word):
                    self.assertFalse(word.lower() in text, f"{document.name} mentions {word}")

    def test_projects_stand_alone(self):
        """A Project is one Project Id: no Workspace in its name, and none in forge-records."""
        removed = {
            "forge-records": ("workspace id", "marker", "checkout-unlinked", "forge-records here"),
            "forge-workspaces": ("selector-conflict", "forge-records workspace"),
            "spec": ("workspace",),
        }
        everywhere = ("slug", "project reference", "forge-records --workspace")
        for skill, words in removed.items():
            for document in sorted((SKILLS / skill).glob("*.md")):
                text = " ".join(document.read_text().lower().split())
                for word in (*everywhere, *words):
                    with self.subTest(document=f"{skill}/{document.name}", word=word):
                        self.assertNotIn(word, text)

    def test_examples_name_projects_by_id(self):
        for document in sorted(SKILLS.glob("*/*.md")):
            for value in re.findall(r"--project[ =](\S+)", document.read_text()):
                with self.subTest(document=document.name, value=value):
                    self.assertNotIn("/", value)

    def test_forge_records_finds_the_project_and_always_states_the_scope(self):
        scope = section("forge-records/SKILL.md", "## Find the Project before writing")
        for required in (
            "forge-workspaces here",
            "forge-workspaces project list",
            "--project",
            "--no-projects",
            "forge-records record list --project forge",
            "forge-records ready --project forge",
        ):
            with self.subTest(required=required):
                self.assertIn(required, scope)

    def test_each_tracker_skill_lets_agents_register_only_a_confirmed_id(self):
        for skill in ("forge-records", "forge-workspaces"):
            with self.subTest(skill=skill):
                register = section(f"{skill}/SKILL.md", "## Register a Project")
                self.assertIn("confirm", register)
                self.assertIn(f"{skill} project add", register)
                operator = section(f"{skill}/SKILL.md", "## Left to the Operator")
                self.assertIn("project remove", operator)
                self.assertIn("project edit", operator)
                self.assertNotIn("project add", operator)
        operator = section("forge-workspaces/SKILL.md", "## Left to the Operator")
        for command in ("project move", "workspace add", "--setup-hook"):
            with self.subTest(command=command):
                self.assertIn(command, operator)

    def test_forge_workspaces_chooses_among_several_links(self):
        choose = section("forge-workspaces/SKILL.md", "## Choose the Project")
        for word in ("ambiguous-workspace", "other-workspace", "no-workspace", "--workspace"):
            with self.subTest(word=word):
                self.assertIn(word, choose)

    def test_drift_check_compares_projects_only_when_the_tools_are_used_together(self):
        check = (SKILLS / "forge-workspaces" / "DRIFT-CHECK.md").read_text()
        for required in (
            "forge-workspaces project list --all-workspaces --json",
            "forge-records project list --json",
            "remote get-url origin",
            "forge-records project add",
        ):
            with self.subTest(required=required):
                self.assertIn(required, check)
        self.assertNotIn("workspace list", check)
        pointer = section("forge-workspaces/SKILL.md", "## Drift check")
        self.assertIn("together", pointer)
        self.assertIn("session start", pointer)
        self.assertIn("forge-memory", pointer)
        self.assertIn("installed is not enough", " ".join(pointer.split()))

    def test_drift_check_compares_each_other_tool_with_forge_workspaces_alone(self):
        document = "forge-workspaces/DRIFT-CHECK.md"
        self.assertIn("forge-memory project list --json", section(document, "## Gather"))
        pairs = (SKILLS / document).read_text()
        self.assertIn("Never compare forge-records with forge-memory", pairs)
        rows = [
            line for line in section(document, "## Compare").splitlines() if line.startswith("|")
        ]
        missing = [row for row in rows if "forge-memory project add <project-id>" in row]
        self.assertEqual(len(missing), 1)
        self.assertIn("| drift |", missing[0])
        unlinked = [row for row in rows if "linked in no Workspace" in row]
        self.assertEqual(len(unlinked), 1)
        self.assertIn("forge-memory", unlinked[0])
        self.assertIn("| note |", unlinked[0])
        for row in rows:
            if "remote_url" in row:
                self.assertNotIn("forge-memory", row)
        fix = section(document, "## Report and fix")
        self.assertIn("forge-memory project add <project-id>", fix)
        self.assertIn("Every other fix is the Operator's", fix)

    def test_forge_workspaces_registers_in_each_tool_the_user_uses(self):
        register = section("forge-workspaces/SKILL.md", "## Register a Project")
        for tool in ("forge-workspaces", "forge-records", "forge-memory"):
            with self.subTest(tool=tool):
                self.assertIn(f"{tool} project add", register)

    def test_forge_memory_description_says_when_to_use_it_unasked(self):
        """An agent sees only the description until it opens the skill."""
        text = (SKILLS / "forge-memory" / "SKILL.md").read_text()
        description = re.search(r"(?m)^description: (.*)$", text).group(1)
        for required in (
            "without being asked",
            "learn a fact",
            "neither the docs nor a Record",
            "acted on a Memory",
            "review memory",
            "subagent",
        ):
            with self.subTest(required=required):
                self.assertIn(required, description)

    def test_forge_memory_keeps_the_rules_for_each_moment(self):
        rules = {
            "## What to write": (
                "secret",
                "git history",
                "its Record",
                "guess",
                "`AGENTS.md`",
            ),
            "## Write": (
                "forge-memory list --text",
                "near-duplicate",
                "without asking",
                "in one line",
                "forge-workspaces here",
                "forge-workspaces project list",
                "--no-projects",
            ),
            "## Confirm": ("without asking", "acted on it", "hold", "Reading"),
            "## End a Memory": ("false", "tell the user", "agree", "landed", "user decides"),
            "## Review": (
                "--state stale",
                "--state candidate",
                "at most one",
                "end of a task",
                "session start",
            ),
            "## Subagents": ("neither read nor write", "brief", "report", "forge-crew"),
            "## No Index in this session": ("session-start.py",),
            "## Failures": ("may have completed", "`add` again", "memory-exists", "show"),
        }
        for heading, words in rules.items():
            text = section("forge-memory/SKILL.md", heading)
            for word in words:
                with self.subTest(section=heading, word=word):
                    self.assertIn(word, text)

    def test_forge_memory_lets_agents_register_only_a_confirmed_id(self):
        register = section("forge-memory/SKILL.md", "## Register a Project")
        self.assertIn("confirmed", register)
        self.assertIn("forge-memory project add", register)
        operator = section("forge-memory/SKILL.md", "## Left to the Operator")
        for required in ("forge-memory project remove", "hook", "daemon"):
            with self.subTest(required=required):
                self.assertIn(required, operator)
        self.assertNotIn("project add", operator)

    def test_forge_memory_ships_the_script_it_names(self):
        self.assertTrue((SKILLS / "forge-memory" / "session-start.py").is_file())

    def test_define_hands_task_requests_to_to_tasks(self):
        define = (SKILLS / "spec" / "define.md").read_text()
        self.assertIn("to-tasks.md", define)

if __name__ == "__main__":
    unittest.main()
