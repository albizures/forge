#!/usr/bin/env python3
"""Print the Memories that a session in the current folder starts with.

    session-start.py [<project-id>...]

Claude Code and Codex run this as a session-start hook and add what it prints to the session's
context. An agent whose session got no Memories can run it too. The Projects are the arguments, or
else those that forge-workspaces, if installed, gives for the current folder: inside a Repository or
Managed Worktree its Project, and at a Workspace Root the Source Repository's, followed by a line
that names the Workspace's other Projects.

It always exits 0, so that a session starts whatever is broken, and it ignores standard input.
"""

import contextlib
import json
import os
import shutil
import signal
import subprocess
import sys

TIME_LIMIT = 10  # seconds, for each command


class Failure(Exception):
    """Why a program gave no usable answer, in one line."""


def run(program, *args):
    """Run a command and return its exit code, standard output and standard error."""
    path = shutil.which(program)
    if path is None:
        raise Failure(f"{program}: not installed, or not on PATH")
    try:
        # In a process group of its own, so that whatever it started can be ended with it.
        with subprocess.Popen(
            [path, *args],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        ) as process:
            try:
                stdout, stderr = process.communicate(timeout=TIME_LIMIT)
            except BaseException:
                # Either error means that nothing is left to end.
                with contextlib.suppress(ProcessLookupError, PermissionError):
                    os.killpg(process.pid, signal.SIGKILL)
                raise
    except subprocess.TimeoutExpired:
        raise Failure(f"{program}: no answer within {TIME_LIMIT} seconds") from None
    except (OSError, ValueError) as error:
        # It cannot be run, or not with these arguments.
        raise Failure(f"{program}: {error}") from None
    return process.returncode, stdout, stderr


def failure(program, code, stderr):
    """The first line a failed program said, which holds the word and the message of a Tool's."""
    for line in stderr.decode(errors="replace").splitlines():
        if line.strip():
            named = line.startswith(f"{program}: ")
            return Failure(line if named else f"{program}: {line.strip()}")
    return Failure(f"{program}: failed with exit code {code}")


class Folder:
    """What forge-workspaces says of the current folder."""

    def __init__(self, projects, why=None, others=()):
        self.projects = projects  # The Projects whose Memories to load.
        self.why = why  # Why only what applies everywhere is loaded, if that needs saying.
        self.others = others  # At a Workspace Root, its other Projects.


def linked_projects():
    """In a Repository or Managed Worktree, its Project; at a Workspace Root, its Source Repository's.

    At a Workspace Root it never loads every Project: it names the others instead.
    """
    program = "forge-workspaces"
    if shutil.which(program) is None:
        return Folder([])
    try:
        code, stdout, stderr = run(program, "here", "--json")
        if code != 0:
            if is_outside_every_workspace(stdout):
                return Folder([])
            raise failure(program, code, stderr)
        here = json.loads(stdout)
        if "project" in here:
            return Folder([str(here["project"]["id"])])
        projects, why = source_repository(program, here["workspace"])
    except (KeyError, TypeError, ValueError):
        raise Failure(f"{program}: gave an answer of unknown shape") from None
    others = [project for project in workspace_projects(program) if project not in projects]
    return Folder(projects, why, others)


def source_repository(program, workspace):
    """The Source Repository's Project, if any, and why none is named, if that needs saying."""
    if not isinstance(workspace, dict):
        raise TypeError("the workspace is no object")
    if "source_repository" not in workspace:
        return [], f"{program} doesn't name the Source Repository; upgrade it"
    if workspace["source_repository"] is None:
        return [], None
    return [str(workspace["source_repository"]["id"])], None


def workspace_projects(program):
    """Every Project of the Workspace around the current folder, or none when they can't be read."""
    try:
        code, stdout, _ = run(program, "project", "list", "--json")
        if code != 0:
            return []
        return [str(project["id"]) for project in json.loads(stdout)["projects"]]
    except (Failure, KeyError, TypeError, ValueError):
        return []


def is_outside_every_workspace(stdout):
    try:
        return json.loads(stdout)["error"]["word"] == "not-in-workspace"
    except (KeyError, TypeError, ValueError):
        return False


def session_start(projects):
    """What to print for these Projects, or for those of the current folder when there are none."""
    folder = Folder(projects)
    if not projects:
        try:
            folder = linked_projects()
        except Failure as why:
            folder = Folder([], why)
    program = "forge-memory"
    try:
        code, stdout, stderr = run(program, "index", *(f"--project={project}" for project in folder.projects))
        if code != 0:
            raise failure(program, code, stderr)
    except Failure as why:
        return f"No Memories are loaded: {why}\n".encode(errors="replace")
    notice = ""
    if folder.why is not None:
        notice = f"Only Memories that apply everywhere are loaded: {folder.why}\n\n"
    trailing = ""
    if folder.others:
        trailing = (
            "\nLoad another Project's Memories when you work on it: "
            f"forge-memory index --project <id> ({', '.join(folder.others)})\n"
        )
    return notice.encode(errors="replace") + stdout + trailing.encode(errors="replace")


def write(text):
    """Write to standard output, or do nothing when that is closed or full."""
    if sys.stdout is None:
        return
    try:
        # As bytes, so that no locale refuses a character.
        sys.stdout.buffer.write(text)
        sys.stdout.buffer.flush()
    except OSError:
        # Python tries again as it exits, and would then fail.
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())


if __name__ == "__main__":
    write(session_start(sys.argv[1:]))
