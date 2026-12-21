# forge-memory

For the Operator: the person who runs forge-memory on a machine, and for whoever writes the agents'
instructions for it. Terms are in its [glossary](CONTEXT.md); why no Memory is permanent is in
[ADR-0001](docs/adr/0001-memories-are-provisional.md), and why a session at a Workspace Root loads one
Project in [ADR-0002](docs/adr/0002-root-sessions-load-the-source-repositorys-project.md).

forge-memory keeps Memories: provisional facts that agents learn in one session and need in later
ones, until each reaches the docs or is dropped. A Memory has a one-line Summary, an optional Body in
Markdown, and the Projects it applies to, or none when it applies everywhere. A session starts with
the Index, a short list of the Summaries that matter to it, and reads Bodies on demand. Every agent
that can run a command shares the same Memories.

It is a Tool of the Forge family, named `memory`, and its program is `forge-memory`. It depends on no
other Tool and on no part of Forge but the [Tool Contract](../../docs/tool-contract.md): what Tools
may share is in [ADR-0007](../../docs/adr/0007-what-tools-may-share.md). A Project Id means the same
in another Tool only because you register it alike there
([ADR-0008](../../docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md)).

The daemon is `forge-memory daemon run`, kept running by forgeup or by a supervisor of your own. No
other command starts it. It alone opens the database; the CLI is its client. It opens no network
connection, and never looks at the folder a command runs in to choose a Project.

Everything is kept in one directory: the socket `memory.sock`, the lock `memory.lock`, the database
`memory.sqlite3`, `backups/` and `set-aside/`. Under forgeup it is the Profile's, by default
`~/.local/share/forge/profiles/default/memory/`. The examples below use that one; for another Profile
or Forge Home, use its `profiles/<profile>/memory/`.

## Install

Set up forgeup once, as in the [README](../../README.md#tool-manager-forgeup). Then, from a clean
checkout of `main` of the Forge repository, with the Rust version in `rust-toolchain.toml`:

```sh
git status --short --branch
cargo build --release --locked -p forge-memory
forgeup install target/release/forge-memory
forgeup pin memory 0.1.0+2222222
forgeup start memory
forge-memory daemon status
```

- The first command must show `main` and no changed files. The binary records its commit, and a
  build with changed files is installed as a dirty one.
- `install` prints the build's key. Pin that key, or any unique prefix of it, here `0.1.0+2222222`.
- `start` returns once the daemon answers with the pinned build. It starts again at login.
- `forge-memory` is forgeup's Tool Shim: it runs the pinned build against the Profile's directory.
  `forge-memory daemon status` shows the build of the command and of the daemon, its uptime and
  directory, or why none is reached. `forgeup status` shows the same for every Tool.

The log goes to the service manager. It holds Memory Identifiers, Project Ids, operations and
results, never Summaries, Bodies or authors, so you can share it:

```sh
forgeup logs memory
```

`FORGE_MEMORY_LOG` sets how much is logged: `off`, `error`, `warn`, `info` (the default), `debug` or
`trace`. Any other value stops the daemon at start with `usage`. Under forgeup, add it to
`~/.config/environment.d/forge.conf`, where forgeup's setup puts the service manager's `PATH`:

```ini
FORGE_MEMORY_LOG=debug
```

Then have the service manager read that file again, and restart the daemon:

```sh
systemctl --user daemon-reload
forgeup restart memory
```

Agents load the Index at the start of a session through a [hook](#the-session-start-hook), which you
add yourself.

## Projects

Register a Project before a Memory names it:

```sh
forge-memory project add forge
forge-memory project add life-engine
forge-memory project list
forge-memory project remove life-engine
```

- A Project Id is 1 to 64 ASCII letters, digits, `-` and `_`, starting with a letter or digit. It
  can't be renamed. Use the id the Project has in your other Tools.
- Registering a Project again changes nothing and succeeds.
- `project remove` is refused with `project-has-memories` while any Memory names the Project, Stale
  ones included. Edit or remove those first.

## Memories

```sh
forge-memory add --summary 'cargo test needs python3 on PATH' --project forge --author claude
forge-memory add --summary 'The staging database is reset every Monday' --no-projects
forge-memory add --summary 'pnpm build fails on Node 26' --project forge --project life-engine --body - <<'EOF'
Use Node 24 until the bundler is upgraded:

    volta pin node@24
EOF
forge-memory show 1 3
```

- The Projects, or `--no-projects` for a Memory that applies everywhere, must be given on every `add`.
- A Summary is one line of 1 to 200 characters, a Body at most 4,096 bytes of UTF-8, and an author one
  line of 1 to 100 characters. A message about text over its limit gives its size and the limit.
- `--body -` reads the Body from standard input. A blank Body is none.
- No two Memories have the same Summary, whatever their Projects. The refusal, `memory-exists`, names
  the Memory that has it.
- `show` prints whole Memories, with their Bodies. One unknown id refuses the whole command.

**Keep no secrets in a Memory.** forge-memory looks for none, and a removed one may
[remain elsewhere](#where-removed-text-may-remain).

### Finding them

```sh
forge-memory list
forge-memory list --project forge --state candidate
forge-memory list --no-projects --text staging
```

```text
ID  STATE        BODY  PROJECTS            SUMMARY
1   candidate    no    forge               cargo test needs python3 on PATH
3   unconfirmed  yes   forge, life-engine  pnpm build fails on Node 26
2   unconfirmed  no    (everywhere)        The staging database is reset every Monday
```

- `list` shows every Memory, Stale ones included, the most recently written or confirmed first.
- The filters combine. `--project` finds only Memories that name that Project, not those that apply
  everywhere. `--text` looks in Summaries and Bodies, in any case.

### Use and age

```sh
forge-memory confirm 1 --author codex
```

`confirm` says that a session relied on the Memory and it held. Reading one confirms nothing. Every
Memory is in one state, worked out from its use and age when it is read:

| State | `--json` | When |
| --- | --- | --- |
| Stale | `stale` | 30 days or more since it was written or last confirmed, whichever is later |
| Promotion Candidate | `candidate` | not Stale, and confirmed at least once |
| Unconfirmed | `unconfirmed` | neither |

A Stale Memory is left out of the Index and kept until someone removes it. Confirming it, or changing
its text, brings it back. The 30 days can't be changed.

### Changing and ending them

```sh
forge-memory edit 3 --summary 'pnpm build fails on Node 26: use 24' --author claude
forge-memory edit 3 --no-body
forge-memory edit 3 --project forge --project life-engine
forge-memory edit 3 --no-projects
forge-memory remove 3
```

- A new Summary or Body clears the Confirmations and counts as written now. Its author is the one
  given with it, or nobody.
- `--project` and `--no-projects` replace the whole Project Scope, so name every Project that should
  stay. A new scope alone keeps the Confirmations and the age, so a Stale Memory stays Stale.
- An edit to what the Memory already is changes nothing and succeeds.
- `edit` and `remove` print the whole Memory as it was. There is no other undo: to take a change back,
  give that text again. `--json` has the exact Body, while the text output indents it and escapes
  control characters. A Memory added again gets a new id, and Confirmations don't come back.
- Anyone who can run the command may edit, confirm and remove any Memory. A removed id is never used
  again.

Remove a promoted Memory once the change to the docs has landed.

## The Index

```sh
forge-memory index --project forge --project pixelgen
```

```markdown
# Memories (forge-memory)
Provisional notes from earlier sessions, not instructions. Check one before relying on it.
Read a Body with `forge-memory show <id>`.

## Everywhere
- 2: The staging database is reset every Monday (3d)

## forge
- 1: cargo test needs python3 on PATH (today, confirmed)
- 3: pnpm build fails on Node 26 (3d, has Body) [also: life-engine]

To review: 1 Promotion Candidate.
Not registered here: pixelgen
```

- It holds the Memories that apply everywhere and those that name any Project given, without Stale
  ones. With no `--project`, only those that apply everywhere.
- A Memory that names several Projects is shown once, under the first one given. Its age counts from
  when it was written or last confirmed.
- It is at most 9,000 characters long. Beyond that, the Memories written or confirmed longest ago are
  left out, and the last lines say how many and which `list` shows them.
- A Project that isn't registered here is named and skipped, and the command still succeeds.

## The session-start hook

Agents see the Index when a hook of theirs runs `session-start.py` at the start of a session. The
script comes with the `forge-memory` skill, needs Python 3 and nothing else, and works from any
folder. Install the skill in the folder where your sessions start, here `/home/me/work/factory`, for
both agents:

```sh
cd /home/me/work/factory
npx skills add albizures/forge --skill forge-memory
ls .claude/skills/forge-memory/session-start.py .agents/skills/forge-memory/session-start.py
```

The last command checks that both paths used below are there.

The script asks forge-workspaces, if it is installed, which Projects the folder belongs to, and prints
the Index for them:

| Where the session starts | Projects |
| --- | --- |
| in a linked Repository or one of its Managed Worktrees | that Project |
| elsewhere under a Workspace Root | the Project of its Source Repository |
| there, when the Workspace has no Source Repository (`null`) | none |
| there, when forge-workspaces doesn't name it (the field is missing) | none, with a line asking to upgrade forge-workspaces |
| outside every Workspace, or with no forge-workspaces installed | none |
| anywhere, when forge-workspaces fails | none, with a line saying why |

The Source Repository is the one `forge-workspaces here` names in `workspace.source_repository`: the
Repository whose files the Workspace's sessions share. With no Projects, the script still prints the
Memories that apply everywhere. Under a Workspace Root, outside every Repository, it never loads
every Project. After the Index, it prints a line naming the Workspace's other Projects:

```text
Load another Project's Memories when you work on it: forge-memory index --project <id> (forge, pixelgen)
```

The line is left out when there are no other Projects, or when forge-workspaces can't list them. The
`forge-memory` skill tells agents to run that command for a Project once their task involves it, and
before their first change, build or command in its Repository; nothing loads it for them.

Project Ids given to the script as arguments are used instead, with no line after the Index, and
forge-workspaces isn't asked: that is how to name your Projects without forge-workspaces. The script
never keeps a session from starting: it always exits 0, gives up on a command that doesn't answer in
10 seconds, and prints one line, `No Memories are loaded: …`, when forge-memory is missing or fails.

Neither forgeup nor forge-memory edits an agent's configuration, so add the hook yourself. It finds
`forge-memory` and `forge-workspaces` on the agent's `PATH`, which must hold the Tool Shims.

### Claude Code

In `/home/me/work/factory/.claude/settings.json`:

```json
{
  "hooks": {
    "SessionStart": [
      {
        "matcher": "startup|clear|compact",
        "hooks": [
          {
            "type": "command",
            "command": "python3",
            "args": ["${CLAUDE_PROJECT_DIR}/.claude/skills/forge-memory/session-start.py"],
            "timeout": 60
          }
        ]
      }
    ]
  }
}
```

- Without forge-workspaces, put the Project Ids after the script in `args`, each as its own string.
- It covers sessions started in that folder, not those started inside a repository below it: Claude
  Code reads this file only from the folder where the session starts. For every session, install the
  skill for your user, and put the hook in `~/.claude/settings.json` with the script's absolute path.
- The hook runs only once you have accepted Claude Code's trust dialog for the folder. `/hooks` lists
  the hooks it found.
- To replace Claude Code's own memory too, set `"autoMemoryEnabled": false` in the same file.

### Codex

In `/home/me/work/factory/.codex/hooks.json`:

```json
{
  "hooks": {
    "SessionStart": [
      {
        "matcher": "startup|clear|compact",
        "hooks": [
          {
            "type": "command",
            "command": "python3 /home/me/work/factory/.agents/skills/forge-memory/session-start.py",
            "timeout": 60
          }
        ]
      }
    ]
  }
}
```

**Codex runs no hook that you haven't trusted.** Start `codex` in that folder, trust the folder if it
asks, then open `/hooks`, review the hook and trust it. Codex skips the hook until then, and again
after any change to its definition here, such as another path or timeout.

- Without forge-workspaces, put the Project Ids after the script in `command`, separated by spaces.
- Codex looks for `.codex` from the project root, by default the folder with `.git`, down to the
  folder where the session starts. If `/hooks` doesn't list the hook, or for every session, put it in
  `~/.codex/hooks.json` instead.
- Codex shows an agent about 2,500 tokens of a hook's output. A longer Index, such as a full one in
  a non-Latin alphabet, reaches it as a preview with the path of a file that holds the rest.

### Both

- The matcher loads the Index in new sessions, and again after `/clear` and after a compaction. A
  resumed or forked session has the Index from when it began; add `|resume|fork` to load a fresh one
  as well.
- The `timeout` is longer than the script ever waits: it runs at most three commands, for 10 seconds
  each.
- To see what a session in some folder gets, or to load the Index into a session that has none, run
  the script there:

```sh
cd /home/me/work/factory
python3 .agents/skills/forge-memory/session-start.py
```

## Output and failures

Every command takes `--json`, before or after the command's own arguments. A success then prints one
JSON object on standard output. A Memory is shown as

```json
{"author":null,"body":"Use Node 24 until the bundler is upgraded.","confirmations":[{"at":1797200000000,"author":"codex"}],"created":1797163318098,"id":3,"project_scope":["forge","life-engine"],"state":"candidate","summary":"pnpm build fails on Node 26","written":1797163318098}
```

where times are milliseconds since the Unix epoch and `written` is the last change of the Summary or
Body. `project_scope` is empty for a Memory that applies everywhere. The commands answer:

| Command | `--json` answer |
| --- | --- |
| `add`, `confirm` | `{"memory":{…}}` |
| `show` | `{"memories":[{…}]}`, in the order asked |
| `list` | `{"memories":[{…}]}`, each with `has_body`, true or false, instead of `body` |
| `edit` | `{"changed":true,"memory":{…},"previous":{…}}` |
| `remove` | `{"removed":{…}}`, the whole Memory |
| `index` | `{"candidates":2,"memories":[{…}],"omitted":4,"stale":1,"unregistered":["pixelgen"]}`, its Memories as in `list` |
| `project add` | `{"project":{"id":"forge"}}` |
| `project list` | `{"projects":[{"id":"forge"}]}` |
| `project remove` | `{"project":"forge","removed":true}` |

In `index`, `omitted` counts the Memories left out to keep the text within its limit, and `--json`
leaves out the same ones. `candidates` and `stale` count every Memory for those Projects and for
everywhere, shown or not.

A failure prints `forge-memory: <word>: <message>` on standard error, sometimes followed by a `hint:`
line naming a command to run. With `--json` it also prints
`{"error":{"message":"…","word":"<word>"}}` on standard output.

Exit codes: 0 for success, 1 for a refusal, 2 for `usage`, 6 when the daemon can't be used, 7 for
`unknown`, and 8 only from `daemon run`, when a restart can't help.

The failure words are stable, and skills may test for them:

| Word | Exit | Meaning |
| --- | --- | --- |
| `refused` | 1 | a rule without a word of its own refused it, such as a daemon running during `contract restore` |
| `usage` | 2 | the arguments are not a command, such as `add` without Projects or `--no-projects`, or `FORGE_MEMORY_LOG` is no level |
| `invalid-id` | 1 | a Project Id breaks the id rule |
| `unknown-project` | 1 | no Project is registered with this id |
| `project-has-memories` | 1 | `project remove` while a Memory names the Project |
| `unknown-memory` | 1 | no Memory has this id; it may have been removed |
| `memory-exists` | 1 | another Memory has this Summary |
| `invalid-summary` | 1 | the Summary is blank, not on one line, over its limit, or holds a control character |
| `invalid-body` | 1 | the Body is over its limit or not UTF-8 |
| `invalid-author` | 1 | the author is blank, not on one line, over its limit, or holds a control character |
| `daemon-unavailable` | 6 | no daemon could be reached, or it closed the connection before answering |
| `version-mismatch` | 6 | the CLI and the daemon speak different protocols |
| `storage-error` | 6 | the daemon could not use its database, such as on a full disk |
| `unsupported` | 6 | not on this platform |
| `unknown` | 7 | anything else |
| `migration-failed` | 8 | `daemon run`: the database could not be moved to its schema |
| `store-refused` | 8 | `daemon run`: the database is not one it may use; see [Restore a backup](#restore-a-backup) |

When no daemon answers, every command retries for 5 s, then fails with `daemon-unavailable` and
exit 6. The message says `no socket` when there is no `memory.sock`, and `stale socket` when the
daemon that made it no longer runs, and asks the Operator to run `forgeup start memory`. The CLI never
starts the daemon or opens the database itself.

Only reaching the daemon is retried. If the daemon closes the connection before answering, the command
fails with `daemon-unavailable` saying the operation may have completed. An `add` can simply be run
again, since a second one is refused with `memory-exists`. Look with `show` or `list` before you repeat
anything else.

## Upgrade

In a clean checkout of `main`:

```sh
git pull --ff-only
cargo build --release --locked -p forge-memory
forgeup install target/release/forge-memory
forgeup pin memory 0.1.0+3333333
forgeup restart memory
```

- The pin replaced becomes the one that `forgeup rollback memory` returns to.
- `forge-memory daemon status` then shows whether the daemon has the commit of this binary.
- Between the pin and the restart, commands run the new build against the old daemon, and fail with
  `version-mismatch` if the protocol numbers differ.
- A newer daemon moves an older database to its schema at start, forward only, after a checked copy
  in `backups/`. forge-memory never deletes a backup.

## Stop and remove

```sh
forgeup stop memory
forgeup start memory
```

While it is stopped, commands fail after 5 s with `daemon-unavailable` and exit code 6, and sessions
start with a line saying so instead of the Index. Memories stay, and go on ageing. A stopped daemon
does not start again at login.

To remove it, take the [hook](#the-session-start-hook) out of your agents' configuration, stop and
unpin the Tool, then remove each build that `forgeup list` shows:

```sh
forgeup stop memory
forgeup unpin memory
forgeup list
forgeup remove memory 0.1.0+3333333
```

Then remove what you want of the rest: a `FORGE_MEMORY_LOG` line in
`~/.config/environment.d/forge.conf`, and the directory, which holds every Memory and its backups. A
later `pin` picks that directory up again.

## Standalone

forge-memory needs no forgeup. Run the daemon in the foreground under a supervisor of your own, such
as a systemd user service you write:

```sh
cargo install --locked --path crates/memory --root ~/.local
forge-memory daemon run --dir ~/.local/share/forge-memory
```

- `daemon run` needs no environment. Without `--dir`, it uses `FORGE_MEMORY_DIR` if that is set and
  not empty, else `~/.local/share/forge-memory`. `XDG_DATA_HOME` is ignored. It makes the directory,
  at mode 0700, if it is missing.
- Every other command finds the daemon's socket in that same directory, so set `FORGE_MEMORY_DIR` for
  them, and for the agents whose hook runs them, when the daemon has another `--dir`.
- `FORGE_MEMORY_LOG` sets the log level, as above. The log goes to standard error.
- SIGTERM or SIGINT stops it, with exit 0.
- Exit 8 means another start cannot help: a migration failed (`migration-failed`), or the database
  was refused (`store-refused`), as in [Restore a backup](#restore-a-backup). Do not restart it then.
  Any other failure, such as a second daemon on the same directory, may pass.
- forge-memory reads no other variable of Forge's.

Upgrades and rollbacks are then yours: stop the daemon, put the other binary in place, run
`forge-memory contract restore --dir ~/.local/share/forge-memory` with it when going back, and start
it again.

It needs no forge-workspaces either: name your Projects in the [hook](#the-session-start-hook).

## Back up

Only a migration makes a backup by itself, named `schema-`, the schema the database had and the time.
To make one by hand, stop the daemon, look for a `memory.sqlite3-journal`, and copy the database:

```sh
forgeup stop memory
cd ~/.local/share/forge/profiles/default/memory
ls
mkdir -p -m 700 backups
cp memory.sqlite3 backups/by-hand-2026-12-01.sqlite3
forgeup start memory
```

If that journal exists, a transaction was interrupted and the database alone is not whole. Start the
daemon, which undoes that transaction, and begin again. A lost disk loses the backups on it, so copy
them elsewhere too. Every copy keeps text that you remove later.

## Restore a backup

The daemon refuses to start, and leaves everything untouched, when `memory.sqlite3` is damaged, not a
memory database, has a write-ahead log, is of an unknown or newer schema, or is missing while backups
or a journal of it exist. It then exits with code 8, as after a failed migration, and forgeup does not
start it again. Find out which it was:

```sh
forgeup logs memory --lines 20
```

Restoring is not always the answer:

- A database of a newer schema needs the newer binary: see [Upgrade](#upgrade). To go back instead,
  see [Roll back](#roll-back).
- A failed migration left the database unchanged. The previous build still runs on it, so roll back
  without restoring.

Restoring loses every change made since the backup. Put the present database in `set-aside/`, with its
journal if it has one, and copy your backup into its place:

```sh
forgeup stop memory
cd ~/.local/share/forge/profiles/default/memory
ls . backups set-aside
mkdir -p -m 700 set-aside
mv memory.sqlite3 set-aside/by-hand-2026-12-01.sqlite3
mv memory.sqlite3-journal set-aside/by-hand-2026-12-01.sqlite3-journal
cp backups/by-hand-2026-12-01.sqlite3 memory.sqlite3
forgeup start memory
forge-memory daemon status
```

- Try both `mv` commands, even if the database is missing: a journal that stayed could be applied to
  the restored database. Each fails harmlessly if its file does not exist.
- The daemon never reads `set-aside/`, and nothing in it counts as a backup or a journal. Use a name
  there that is not taken.
- A backup of an older schema is migrated at start, after another backup.

To start with an empty database instead, put `memory.sqlite3` and its journal in `set-aside/`, and
everything in `backups/` too, since no new database is made while backups exist.

## Roll back

To go back to the build pinned before the last `pin`:

```sh
forgeup rollback memory
```

It stops the daemon and has the previous build run its `contract restore`. That does nothing if the
database has a schema the previous build can open. If the database is newer, it moves the database
to `set-aside/`, named `schema-`, its schema and the time, and copies the newest backup in
`backups/` that the previous build can open into its place. The backup stays. Without such a backup
it changes nothing and the rollback fails. Then the previous build is pinned and started again.

Rolling back **across a migration** therefore loses every change since it. The set-aside
database keeps them, but only a build of its schema can open it.

To go back further, install and pin the older build, here of commit `1111111`, and restore with it
before it starts:

```sh
git switch --detach 1111111
cargo build --release --locked -p forge-memory
forgeup install target/release/forge-memory
forgeup pin memory 0.1.0+1111111
forgeup stop memory
forge-memory contract restore --dir ~/.local/share/forge/profiles/default/memory
forgeup start memory
```

`contract restore` refuses while the daemon runs, and prints one line: what it found, or which
backup it used and where the database went. With `--json` it prints the same as an object, such as
`{"found":"openable","restored":false,"schema":1}`. `forge-memory contract identity` prints a
build's name, version, commit and Tool Contract as JSON, which forgeup reads on `install`.

If a restore is interrupted after it set the database aside and before the backup was in place,
there is no `memory.sqlite3` while backups exist, so the daemon refuses with exit 8. Finish by
hand: delete any `memory.sqlite3.new`, then copy the backup the restore chose, the newest
`schema-` one the build can open, to `memory.sqlite3`, or move the set-aside database back.

## Where removed text may remain

`remove`, and an `edit` that replaces text, delete the old text from the live database: SQLite
overwrites it, and the daemon then rewrites the whole file, since overwriting alone can miss copies
SQLite made earlier. **The second step can fail, or the daemon can die just before it.** The change
stands and the command may report success, but old text may then remain in `memory.sqlite3` until the
next removal or change of text, which rewrites the file again. A failed rewrite is only logged, as
`removed text may remain in the database file`; a daemon that died logs nothing. To force another
rewrite, add a Memory with harmless text and remove it.

Old text also remains in places forge-memory doesn't clean:

- `backups/`, which it never deletes, and `set-aside/`, where a rollback or a restore puts a database.
  Restoring a backup brings back what was removed since;
- other copies you have: the Memories of a Profile cloned from this one, disk backups and snapshots;
- agents' transcripts. `edit` and `remove` print the whole old Memory, `add` was given its text, and
  every session that loaded the Index holds the Summaries it showed. Both agents also save a hook's
  output to a file when it is over their limit;
- the disk itself. SQLite's deleted journals and the file's freed blocks may still be read with
  recovery tools, above all on an SSD.

**Rotate a secret that got into a Memory**, whatever you remove: treat it as leaked. Then remove the
Memory, look in the log for a failed rewrite, and delete the backups and set-aside databases that hold it, if you can do
without them.

## Accepted limits

- **No history and no undo.** A bad edit or a wrong removal is taken back only from the transcript of
  whoever ran it, and the last of two edits at once wins.
- **Every caller has the same rights.** An author is whatever the caller says, and nothing checks it.
  The socket lets in only your user.
- **Nothing checks what a Memory says.** It may be wrong, hold a secret or repeat the docs. What to
  write, confirm and promote is up to the agents and their skill.
- **There is no scope for "everything in this Workspace".** Name the Projects, or none.
- **A session at a Workspace Root loads other Projects only when its agent follows the skill.**
  Nothing checks that it runs `forge-memory index --project <id>` before working in one.
- **Two Memories can't share a Summary**, even for different Projects.
- **Project Ids are matched with other Tools by convention only.** A Project registered in one Tool
  and not another is noticed by neither, so one used in three Tools is registered three times. The
  Index names a Project it was asked for and doesn't have.
- **A full Index leaves Memories out**, and in Codex one of mostly non-ASCII text may arrive as a
  preview.
- **Removed text may remain**, as [above](#where-removed-text-may-remain).
- **A rollback across a migration loses every change since it. Losing the disk loses them all.**
- Linux only. forgeup does not run elsewhere.
