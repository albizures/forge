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

    def test_define_hands_task_requests_to_to_tasks(self):
        define = (SKILLS / "spec" / "define.md").read_text()
        self.assertIn("to-tasks.md", define)

if __name__ == "__main__":
    unittest.main()
