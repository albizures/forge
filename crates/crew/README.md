# forge-crew

For the Operator: the person who runs forge-crew on a machine. Terms are in its
[glossary](CONTEXT.md); why it acts only when asked, why the Caller starts Agents and why it knows
nothing of other Tools are in [ADR-0001](docs/adr/0001-every-start-and-stop-is-asked-for-by-a-caller.md),
[ADR-0002](docs/adr/0002-agents-are-started-by-the-caller-not-the-daemon.md) and
[ADR-0003](docs/adr/0003-crew-knows-nothing-of-broker.md).

forge-crew starts and stops coding agents in a Place when a Caller asks, gives each one an Identity
Token, and records every Start. It is a Tool of the Forge family, named `crew`, and its program is
`forge-crew`. It depends on no other Tool, and on no part of Forge but the
[Tool Contract](../../docs/tool-contract.md) and the identity crate
([ADR-0006](../../docs/adr/0006-one-identity-token-for-every-tool.md)). It never names or calls
another Tool.

This release starts, observes and stops Claude Code and Pi Agents on the host or in a Workshop, in
a herdr tab or headless. What crew is not:

- It never starts, restarts, retries, schedules or stops anything on its own, and has no timer. It
  looks at a Place only when a command asks, and never acts on what it sees.
- It never registers an Agent with a messaging Tool, gives it a Name or sends it Instructions. What
  a new Agent does first is the prompt its Caller gives, passed unchanged.
- It never creates, changes or removes a Workshop; the Operator makes and keeps them.
- It stores no Identity Token, prompt or key in its database. Stopping an Agent ends its process,
  never its Principal.

Agents learn crew from the [forge-crew skill](../../skills/forge-crew/SKILL.md), which also shows
how a Child started with crew joins the broker and gets its work. The broker is named only there,
in this README and in the Workshop template below; crew's own code and output never name it.

The daemon is `forge-crew daemon run`, kept running by forgeup or by a supervisor of your own. No
other command starts it. It alone opens the database and holds the signing key; the CLI is its
client. `daemon status` says which daemon answers:

```sh
forge-crew daemon run
forge-crew daemon status
```

Everything is kept in one directory: the socket `crew.sock`, the lock `crew.lock`, the database
`crew.sqlite3`, `backups/`, `set-aside/`, the signing key `identity.key`, the optional
`config.toml` (see [In a Workshop](#in-a-workshop)), each headless Start's log in `logs/`, the
transient launch files in `launches/` and the Kind launchers in `launchers/`. Under forgeup it is
the Profile's, by default `~/.local/share/forge/profiles/default/crew/`. Run by hand, it is
`FORGE_CREW_DIR`, else `~/.local/share/forge-crew`. `FORGE_CREW_LOG` sets how much the daemon logs:
`off`, `error`, `warn`, `info` (the default), `debug` or `trace`.

## Commands

For a command's details, add `--help` to it, as in `forge-crew start --help`. Every command takes
`--json`.

```text
forge-crew start <kind> --label <label> [--cwd <folder>] [--terminal herdr|headless]
                 [--isolation none|workshop:<name>] [--as <principal>]
                 [--prompt <text> | --prompt-file <path|->] [--account <folder>]
                 [--herdr-socket <path>] [--workspace <id>] [--skip-trust-check] [-- <native flags>]
forge-crew up <roster> [--only <label>]... [--fresh] [--herdr-socket <path>] [--workspace <id>]
              [--skip-trust-check]
forge-crew stop <start|label>
forge-crew agents [--all]
forge-crew show <start|label>
forge-crew logs <start|label> [--follow]
forge-crew identity key
forge-crew identity rotate --operator
forge-crew daemon run | status
forge-crew contract identity | restore
```

| Command | What it does |
| --- | --- |
| `start` | Starts one Agent of a Kind (`claude` or `pi`) in a Place, and prints its Start id and State |
| `up` | Brings up a [Roster](#rosters): starts each entry whose Label is not Running |
| `stop` | Ends a Running Agent's process and records it `stopped` |
| `agents` | Lists the Running Agents; `--all` lists every Start |
| `show` | Shows one Start: Principal, Caller and Parent, Kind, Place, folders, flags, times, State and reason |
| `logs` | Prints a headless Start's output; `--follow` keeps printing while it runs |
| `identity` | Prints crew's public key, or replaces its signing key |
| `daemon` | Runs the daemon, or says which one runs |
| `contract` | The [Tool Contract](../../docs/tool-contract.md)'s commands, for forgeup |

`start` can widen permissions and multiply Agents: an agent allowed to run it can start another
with a wider permission mode than its own. Keep it off permission allowlists, and give an Agent no
wider a mode than the Caller's unless the user said so. `start --help` says the same.

## Places and States

A Start's Place is its Terminal and its Isolation, with what crew recorded to find the Agent again
(the Place handle):

| Terminal | Isolation | The Agent runs | Place handle |
| --- | --- | --- | --- |
| `herdr` (default) | `none` (default) | interactively, in a new unfocused herdr tab | herdr socket, workspace, tab, pane |
| `herdr` | `workshop:<name>` | interactively, inside the workshop, in a herdr tab on the host | the same, and the workshop |
| `headless` | `none` | the Kind's one-shot mode, detached, output in `logs/` | process group and its start time |
| `headless` | `workshop:<name>` | the one-shot mode, inside the workshop | the workshop, and the process group inside |

A Start's State is one of:

| State | Meaning | Final |
| --- | --- | --- |
| `reserved` | the daemon made the Start; the CLI is launching it | no |
| `started` | the Place reports the Agent running: herdr shows an agent of its Kind in the pane, or the process group is alive. Not that it read anything | no |
| `uncertain` | it may be running, but crew cannot tell. Look with `show`; never start it again blind | no |
| `failed` | nothing of it runs; the reason says why | yes |
| `ended` | seen gone without a `stop` | yes |
| `stopped` | ended by a `stop` | yes |

A Running Agent is one whose Start is `started` or `uncertain`. A reserved or Running Start holds
its Label.

## Starting an Agent

```sh
forge-crew start claude --label lint --terminal headless --cwd ~/work/app --prompt-file - -- --model sonnet <<'EOF'
Lint the app and report what you found.
EOF
```

The daemon reserves the Start (`s1`, `s2`, …), makes a new Principal for it and signs its Identity
Token. The CLI then launches the Agent itself, in your own environment, so that it has your
toolchains and account folder; the daemon never runs one. The Agent's environment also holds
`FORGE_IDENTITY` (its token), `FORGE_CREW_LABEL` and `FORGE_CREW_START`. Everything after `--` is
passed to the Kind as its own flags; they are stored, shown, and stay in your shell history.
`--prompt <text>` or `--prompt-file <path|->` give the first prompt, passed unchanged.

### What every Start is checked for

Before any Start exists, `start` refuses, saying what to do instead:

- native flags that clash with what crew does (`flag-refused`): an argument that is no flag, which
  the Kind would read as a prompt; a print or other non-interactive flag (such as `-p`, `--print`,
  `--output-format`), since `--terminal` chooses; and a flag that carries a key (Pi's `--api-key`),
  since flags are stored and shown. Flags that choose a session are yours to give. crew knows which
  of the Kind's flags take a value; write the value of any other flag in the same argument, as
  `--flag=value` (a known limit);
- a Label that is not 1 to 32 lowercase letters, digits and dashes starting with a letter, or that
  reads as a Start id such as `s12` (`label-invalid`), and a Label that a reserved or Running Start
  holds (`label-taken`). The Starts holding it are looked at first, so an Agent that has gone holds
  no Label;
- a working folder the account has not trusted (`folder-untrusted`), since the Agent would stop at
  a trust prompt nobody sees: Claude's project-trust record for the folder or one above it, or
  Pi's trust record unless the native flags decide trust themselves (`--approve`,
  `--no-approve`). Your user trusts a folder by starting the Kind there once; `--skip-trust-check`
  starts it anyway;
- `--prompt` together with `--prompt-file` (`usage`); neither means an empty prompt.

The account folder is `--account <folder>`, else the Kind's variable in your environment
(`CLAUDE_CONFIG_DIR` for Claude, `PI_CODING_AGENT_DIR` for Pi), else the Kind's own default, which
`show` gives as `default`. The Agent gets the folder in that variable. A Claude Start asked for by
a Pi agent without `CLAUDE_CONFIG_DIR` runs in Claude's default account (a known limit).

`--as <principal>` gives the new Agent a fresh token for a Principal crew issued before, so that an
Agent that crashed or was stopped comes back as the same identity, with its Name and history in
other Tools. It is refused (`principal-refused`) for a Principal crew never issued, and for one a
reserved or Running Start acts as. It works after `identity rotate`: crew's store remembers the
Principals, not the keys.

Every Start records its Caller, which grants nothing:

- an Agent crew started, when `FORGE_IDENTITY` holds a token crew's current key signed. That Agent,
  its Principal and its own Start, is the Parent;
- otherwise, with `AI_AGENT` set, a host agent crew did not start, with its vendor Session id
  (`CLAUDE_CODE_SESSION_ID` or `PI_SESSION_ID`) when its environment gives one. A token crew could
  not check, such as one signed before a rotation, is noted, also without `AI_AGENT`;
- otherwise the Operator, and the Start has no Parent.

The CLI makes a request key for each `start` and sends it again with the same request when the
daemon's answer is lost, so a retry finds the same Start and State, and never starts it twice. A
Start the CLI reserved but never settled, as when it died midway, reads as `uncertain` once 30 s
have passed since it was reserved, with the reason "the CLI never said what became of it". If the
CLI reports later after all, its `started` or `failed` (with the reason) replaces that.

### The launcher

Every Start runs crew's own launcher, a link in `launchers/` named after the Kind. The CLI writes the
Kind, Terminal, working folder, flags and prompt to an owner-only file in `launches/`; the launcher
deletes it before it runs anything and then runs the Kind. The token is never in a file or a
command line, and crew stores no token, prompt or key in its database.

Headless, the Agent runs the Kind's one-shot mode (`-p <prompt>`) in a session and process group of
its own, with no input and its output appended to `logs/s<n>.log`, so that it outlives your shell,
the CLI and the daemon. `start` prints the Start id and its State:

- `started`: the process is alive just after launch, or it wrote to its log and ended at once;
- `failed` (exit 1): it ended at once with nothing logged, with its exit status, and nothing runs;
- `uncertain` (exit 7): it may be running, but crew cannot tell. Look with `show` before starting it
  again.

In a herdr tab, the default Terminal, the Agent runs the Kind interactively, with the prompt as
its first message. The tab opens in your own herdr and workspace (`HERDR_SOCKET_PATH`,
`HERDR_WORKSPACE_ID`), or in the ones `--herdr-socket` and `--workspace` give; another herdr needs
`--workspace`, since a workspace of one herdr means nothing in another. crew speaks herdr protocol
22 only, and refuses any other herdr before a Start exists; everything but starting in herdr still
works. The CLI then:

1. opens an unfocused tab in the working folder, labelled with the Label. Its environment holds the
   Agent's three variables and the Kind's account variable (`CLAUDE_CONFIG_DIR` or
   `PI_CODING_AGENT_DIR`) if `--account` gave it or you have it set, and your `FORGE_PROFILE`. On
   the host it also holds your `FORGE_HOME`, and `FORGE_CREW_DIR` made absolute if you set it. No
   other Tool's variable goes in;
2. waits until the pane's shell is at its prompt: its terminal is in line-editing mode and it runs
   nothing, seen twice in a row;
3. has herdr type the launcher's absolute path and the launch file's into the pane;
4. waits up to 30 s until herdr shows an agent of the Kind in that pane.

`start` then says:

- `started`: herdr shows the Agent in its pane;
- `failed` (exit 1): herdr refused before anything was typed (such as a workspace it does not
  have), or the shell was never at its prompt. A tab that holds no more than its bare shell is
  closed;
- `uncertain` (exit 7): herdr's answer was lost or unclear, or it ran the launcher but showed no
  Agent in time.

`start` can widen permissions and multiply Agents, so keep it off permission allowlists.

### In a Workshop

`--isolation workshop:<name>` (default `none`) starts the Agent inside a workshop you made, set up
as in [Turning on Isolation](#turning-on-isolation). crew
never creates, launches, refreshes, remounts, connects, stops or removes a workshop: it runs only
`workshop info`, `list`, `connections` and `exec`, and reads the workshop's definition. Several
Agents may share one workshop, and it is left alone when an Agent ends, fails or is stopped.

The Agent sees its working folder and account folder at their host paths (Path Parity). The
workshop's project is the nearest folder at or above the working folder that holds its definition,
`.workshop/<name>.yaml`; a working folder outside it is refused.

What a Workshop Agent needs beyond crew's own variables comes from crew's optional `config.toml`,
in crew's directory. crew's code names no other Tool:

```toml
[workshop.env]                  # every Workshop Agent gets these
SOME_TOOL_DIR = "/home/workshop/.some-tool"

[[workshop.tunnel]]             # every Workshop Start requires this tunnel
slot = "some-tool"              # a system slot in the workshop's definition
endpoint = "/home/you/.local/share/some-tool/restricted.sock"   # an absolute host path
```

A missing file means no extras. A key crew does not know refuses `start` and the daemon's start.
Before a Workshop Start exists, the CLI checks, and refuses with the fix (`workshop-refused`):

1. the workshop exists and is Ready;
2. for each required tunnel: its host endpoint exists (so a required socket that is off refuses
   the Start), the definition's system slot gives that endpoint (`$HOME` and `$XDG_RUNTIME_DIR`
   expanded as Workshop does), and `workshop connections` shows it connected;
3. for a herdr tab, a system slot of the definition gives the chosen herdr's socket as its
   endpoint, and `workshop connections` shows its tunnel connected (a headless Agent needs none);
4. the working folder and the chosen account folder exist inside;
5. the Kind is on `PATH` inside.

No `workshop` on `PATH`, or one that does not answer, is `workshop-unavailable` (exit 6). The
launcher then runs `workshop exec -p <project> -w <working folder> <name> -- …` as its child,
passing the Agent's variables, `FORGE_PROFILE`, the account variable and the config's variables with
`--env NAME` only, never `NAME=value`: the token is in no command line. Nothing else of your
environment goes in. Headless, the Kind leads its own process group inside, which the first line of
the Start's log names; `show` gives it as `process group <n> inside`. In a herdr tab, the launcher
also passes `HERDR_ENV`, `HERDR_SOCKET_PATH` and `HERDR_PANE_ID`, and stays the pane's foreground
process, named after the Kind, so herdr shows the Agent as its Kind and the Agent reaches herdr
through the tunnel at the socket's host path. Such an Agent is observed and stopped through herdr,
as one on the host is. The token sits in Workshop's own database while the Agent runs (a known
limit).

```sh
forge-crew show s1        # one Start: Principal, Caller, Place, folder, flags, times, State
forge-crew agents         # the Running Agents
forge-crew agents --all   # every Start
forge-crew logs lint --follow
```

`show` and `logs` take a Start id or a Label, which means that Label's latest Start.

## Rosters

A Roster is a TOML file that writes a team down once, with one `[[agent]]` per Agent. crew never
stores it.

```toml
[[agent]]
label = "lint"             # required, and unique in the file
kind = "claude"            # required
terminal = "headless"      # default herdr
isolation = "none"         # or "workshop:<name>"; default none
folder = "app"             # default the Roster's own folder
flags = ["--model", "sonnet"]
account = "../accounts/claude"
prompt_file = "lint.md"    # or prompt = "…", not both
```

`folder`, `account` and `prompt_file` are relative to the Roster file. An entry with
`isolation = "workshop:<name>"` is started in that workshop as `start --isolation` would, after the
same checks. Then:

```sh
forge-crew up team.toml
forge-crew up team.toml --only lint --only docs
```

`up` checks the whole Roster first: a duplicate Label, an unknown key, both `prompt` and
`prompt_file`, or an entry `start` would refuse for its Label or flags refuses it all
(`roster-invalid`), and nothing starts. Then, for each entry in order (only those `--only` names, if
given), it skips one whose Label is Running, and starts the others as `start` would, with the herdr
choice and `--skip-trust-check` from its own flags and environment. A restarted entry acts as the
Principal of its Label's latest Start, so that it comes back as the same identity, with its Name in
other Tools; `--fresh` gives each a new Principal. Running `up` again starts nothing that runs.

It prints one line per entry: the Label, the Start id or why it was skipped, and the State, with
the reason for one that failed or may not run:

```text
lint  s4  started
docs  skipped: s2 is Running  started
test  not started  failed: folder-missing: the working folder ~/team/tests cannot be found (…).
```

`up` carries on past an entry that fails, and then fails itself: `failed` (exit 1) if any entry
failed, else `uncertain` (exit 7) if any may not run. With `--json` it prints
`{"entries":[…]}`, one object per entry with `label`, `start`, `state`, `skipped` and `reason`, and
on failure the error object on the next line.

## Running, Ended and stopping

crew never watches its Agents on a timer. `agents`, `show`, `stop` and `start`'s Label and `--as`
checks look at each Start they read that is started, uncertain, or reserved past the launch
deadline (then recorded `uncertain`):

- a headless Agent whose process group's leader has gone, or is a later process with its number, is
  recorded `ended`, with the time it was seen so;
- a headless Agent in a workshop is looked for the same way inside, through `workshop exec` with
  the `workshop` program found at Start. A workshop that is down or does not answer leaves the
  State as it was;
- an Agent in a herdr tab is asked of the herdr recorded for it: when its pane or tab is gone, or the
  pane holds no agent of its Kind, it is recorded `ended`. A herdr that does not answer leaves the
  State as it was.

An `uncertain` Start whose Agent is seen running is recorded `started`. Until someone asks, the
Start stays as it was. A Start whose Place crew cannot observe stays Running until it is stopped.
`agents` lists the Running Agents; `agents --all` lists every Start, including failed, stopped and
ended ones.

```sh
forge-crew stop lint      # or a Start id, such as s1
```

`stop` takes a Start id, or a Label for its Running Agent. For a headless Agent it sends SIGTERM to
the process group, then SIGKILL if the group still runs 10 s later, inside the workshop through
`workshop exec` for a Workshop Agent; for an Agent in a herdr tab, in a workshop or not, it has the
recorded herdr close the tab. Then it records the Start `stopped`. A Start that has ended
already is reported `ended`, and nothing is sent. A Start that is not Running is refused. When the
group cannot be ended, or herdr does not close the tab, `stop` fails with `stop-failed` and leaves
the State as it was. Stopping ends the Agent's process, never its Principal.

## The signing key

On its first start the daemon makes its signing key, PASERK `k4.secret`, in `identity.key`, readable
only by you. Every later start reads it. A key file that can't be read, or holds no `k4.secret`,
stops the daemon at start with `key-unusable`, and is left as it is: put the key back, or move the
file aside so that a new key is made, and then have every Tool that trusted the old key trust the
new one.

```sh
forge-crew identity key
```

prints crew's public key (`k4.public.…`) on its first line and its key id (`k4.pid.…`) on its
second. Give the public key to each Tool that should accept the tokens crew issues.

```sh
forge-crew identity rotate --operator
```

replaces the key at once, with no grace period, and prints the old and the new key, with the steps:
for every Tool that trusts this Issuer, trust the new key, then stop trusting the old one. Tokens the
old key signed pass wherever it is still trusted. It is refused without `--operator`, and whenever
`AI_AGENT` is set, so that no agent can cut every Agent off. The store records nothing about keys.

### A cloned Profile

A Profile cloned from this one has a copy of `identity.key`, so each accepts the other's tokens
wherever the key is trusted. To separate them, run in the clone:

```sh
FORGE_PROFILE=scratch forge-crew identity rotate --operator
```

and then update the trust lists of the clone's other Tools as it prints: trust the clone's new key,
stop trusting the old one.

## Turning on Isolation

A Workshop Agent cannot touch the host, and reaches the broker only through its Restricted Socket,
where it is known by the Identity Token crew gave it and can never act as you or as another Agent.
Set it up once per workshop, in this order. Each step names the Tool whose README says more.

1. Turn on the Restricted Socket in broker's `config.toml` (forge-broker's README, "Restricted
   Socket"). The broker reads it at start and refuses to start with no Issuer trusted, so restart
   it after step 3.
2. Print crew's public key, the first line of:

   ```sh
   forge-crew identity key
   ```

3. Trust it in broker, then restart broker so that `restricted.sock` appears:

   ```sh
   forge-broker trust add k4.public.AAAA --nickname crew --operator
   forgeup stop broker
   forgeup start broker
   ```

4. Make the workshop from [the template](#the-workshop-template) in your Workspace Root, then stop
   it, mount the Workspace Root and the Workshop account folder at their host paths, and start it:

   ```sh
   workshop launch dev
   workshop stop dev
   workshop remount dev/agents:root /home/you/work
   workshop remount dev/agents:accounts /home/you/.workshop-accounts
   workshop start dev
   ```

5. Connect both tunnels. Each connection survives stopping the workshop:

   ```sh
   workshop connect dev/agents:broker dev/system:broker
   workshop connect dev/agents:herdr dev/system:herdr
   ```

   A plug is named after its SDK's `name:`, here `agents`. `workshop connections dev` shows them,
   and the full name of each plug.
6. Set crew's `config.toml` as [below](#crews-config-for-the-template).
7. Try it:

   ```sh
   forge-crew start claude --label try --terminal headless --isolation workshop:dev --cwd /home/you/work/app --account /home/you/.workshop-accounts/claude --prompt 'Say hello.'
   forge-crew logs try
   ```

   A refusal names what to fix; see [Troubleshooting](#troubleshooting).

Rules that keep the workshop a boundary:

- **Never tunnel `broker.sock` or crew's socket** into a workshop. The broker trusts every caller
  of `broker.sock`, and crew's socket would let a sandboxed Agent start Agents outside the
  sandbox. Tunnel only broker's `restricted.sock`, and herdr's socket for herdr tabs.
- Use a separate account folder for Workshop Agents, not your host one, so that an Agent cannot
  read your other credentials. For Claude it also holds herdr's SessionStart hook, so that herdr
  knows the Agent's session.
- One Profile per workshop: the broker slot names one Profile's `restricted.sock`.
- Never refresh a workshop while Agents run in it: a refresh rebuilds it and ends them. Install
  what Agents need from the `setup-base` hook, so that a refresh keeps it.

### The Workshop template

Replace `/home/you/work` with your Workspace Root, `/home/you` with your home folder, and the herdr
socket with yours (`HERDR_SOCKET_PATH` in a herdr pane). The workshop's definition,
`/home/you/work/.workshop/dev.yaml`, gives the `system` slots their host ends:

```yaml
name: dev
base: ubuntu@24.04
sdks:
  - name: project-agents
  - name: system
    slots:
      broker:
        interface: tunnel
        endpoint: /home/you/.local/share/forge/profiles/default/broker/restricted.sock
      herdr:
        interface: tunnel
        endpoint: /home/you/.config/herdr/herdr.sock
```

Its SDK, `/home/you/work/.workshop/agents/sdk.yaml`, gives the plugs their ends inside: the broker
plug where `FORGE_BROKER_DIR` points, and the herdr plug at the host socket's own path (Path
Parity):

```yaml
name: agents
plugs:
  root:
    interface: mount
    workshop-target: /home/you/work
  accounts:
    interface: mount
    workshop-target: /home/you/.workshop-accounts
  broker:
    interface: tunnel
    endpoint: /home/workshop/.forge/broker/broker.sock
  herdr:
    interface: tunnel
    endpoint: /home/you/.config/herdr/herdr.sock
```

Its `setup-base` hook, `/home/you/work/.workshop/agents/hooks/setup-base`, installs the Kinds,
creates both plug folders, since plugs create none and a refresh starts afresh, and puts
`forge-broker` on the `PATH` inside:

```sh
apt-get update -qq
apt-get install -y -qq git nodejs npm >/dev/null
npm install -g @anthropic-ai/claude-code @mariozechner/pi-coding-agent
install -d -o workshop -g workshop /home/workshop/.forge/broker
install -d -o workshop -g workshop /home/you/.config/herdr
ln -sf /home/you/work/.workshop/bin/forge-broker /usr/local/bin/forge-broker
```

The hook runs before the mounts exist, so the link points into the Workspace Root, where you copy a
`forge-broker` built from the same release as your broker. Build it on a system whose glibc is no
newer than the workshop base's (Ubuntu 24.04 has 2.39):

```sh
mkdir -p /home/you/work/.workshop/bin
cp target/release/forge-broker /home/you/work/.workshop/bin/
```

For Claude, give the account folder herdr's SessionStart hook once, from the host:

```sh
CLAUDE_CONFIG_DIR=/home/you/.workshop-accounts/claude herdr integration install claude
```

#### Notices of broker mail

An Agent is woken by its broker mail, or told of it while it works, if its account folder has the
broker's adapter for its Kind (forge-broker's README, "Adapters"). crew installs none. Give it once
to the Workshop account folder, and to any other folder you pass as `--account`, from the host and
after the broker there and the `forge-broker` inside are new enough. A headless Agent is given no
Notices.

For Claude, to install it and to update it later:

```sh
CLAUDE_CONFIG_DIR=/home/you/.workshop-accounts/claude claude plugin marketplace add albizures/forge
CLAUDE_CONFIG_DIR=/home/you/.workshop-accounts/claude claude plugin install broker-notices@forge
CLAUDE_CONFIG_DIR=/home/you/.workshop-accounts/claude claude plugin update broker-notices@forge
```

For Pi, the same:

```sh
PI_CODING_AGENT_DIR=/home/you/.workshop-accounts/pi pi install git:github.com/albizures/forge
PI_CODING_AGENT_DIR=/home/you/.workshop-accounts/pi pi update git:github.com/albizures/forge
```

The extension needs pi 1.2.0 or newer inside. The template's `@mariozechner/pi-coding-agent` stopped
at 0.73.1, so install its successor `@earendil-works/pi-coding-agent` there instead.

### Crew's config for the template

crew's `config.toml`, in crew's directory, gives every Workshop Agent the broker's folder inside and
requires the broker tunnel, so that a Workshop Start is refused while the Restricted Socket is off
or its tunnel is not connected:

```toml
[workshop.env]
FORGE_BROKER_DIR = "/home/workshop/.forge/broker"

[[workshop.tunnel]]
slot = "broker"
endpoint = "/home/you/.local/share/forge/profiles/default/broker/restricted.sock"
```

The herdr tunnel needs no entry: crew checks it for every Start in a herdr tab.

## Troubleshooting

- **A Child never says hello.** First check that broker trusts crew's current key
  (`forge-crew identity key` against `forge-broker trust list --operator`; after a rotation or in a
  cloned Profile they differ) and that the Restricted Socket is on. Then read `forge-crew show <label>`
  for the Start's State and reason, and `forge-crew logs <label>` for a headless one; look at its
  tab for one in herdr.
- **`workshop-refused`.** The message says what to fix, and the `hint:` line the command, such as
  `workshop start dev` or `workshop connect dev/<sdk>:<plug> dev/system:broker`. crew never runs
  them for you.
- **`folder-untrusted`.** Start the Kind once in that folder with the same account folder and trust
  it, or pass `--skip-trust-check`.
- **`uncertain`.** crew could not tell whether the Agent runs. `forge-crew show <label>` looks again;
  never start it a second time blind.
- **A herdr refused for its protocol.** crew speaks herdr protocol 22 only. Start headless until crew
  is updated; everything else still works.

## Accepted limits

- `start` can widen permissions and multiply Agents, so keep it off permission allowlists.
- Native flags are stored, shown, and stay in shell history: put no secret in them.
- herdr protocol 22 only.
- A tab's shell counts as at its prompt when its terminal is in line-editing mode and it runs
  nothing, so a startup file that runs a line editor of its own looks like a prompt.
- A herdr restart resumes its agents without the arguments crew launched them with.
- A Claude Start asked for by a Pi agent without `CLAUDE_CONFIG_DIR` runs in Claude's default
  account.
- A native flag crew does not know that takes a value must be written `--flag=value`.
- An Agent whose Place crew cannot observe stays Running until it is stopped.
- A Workshop Agent's token sits in the workshop's LXD database while the Agent runs.
- Logs in `logs/` are never pruned.
- Linux only.

## Standalone

Build crew from a clean checkout of the Forge repository, with the Rust version in
`rust-toolchain.toml`. Under forgeup, install and pin the build `install` prints, then start it:

```sh
cargo build --release --locked -p forge-crew
forgeup install target/release/forge-crew
forgeup pin crew 0.1.0+2222222
forgeup start crew
forge-crew daemon status
```

crew needs no forgeup. Run the daemon in the foreground under a supervisor of your own, such as a
systemd user service you write:

```sh
cargo install --locked --path crates/crew --root ~/.local
forge-crew daemon run --dir ~/.local/share/forge-crew
```

- `daemon run` needs no environment. Without `--dir`, it uses `FORGE_CREW_DIR` if that is set and
  not empty, else `~/.local/share/forge-crew`. `XDG_DATA_HOME` is ignored. It makes the directory,
  at mode 0700, if it is missing.
- Every other command finds the daemon's socket in that same directory, so set `FORGE_CREW_DIR`
  for them when the daemon has another `--dir`.
- `FORGE_CREW_LOG` sets the log level, as above. The log goes to standard error.
- SIGTERM or SIGINT stops it, with exit 0. Agents it started go on running.
- Exit 8 means another start cannot help: a migration failed (`migration-failed`), or the database
  was refused (`store-refused`), as in [Restore a backup](#restore-a-backup). Do not restart it
  then. Any other failure, such as a second daemon on the same directory, may pass.

Upgrades and rollbacks are then yours: stop the daemon, put the other binary in place, run
`forge-crew contract restore --dir ~/.local/share/forge-crew` with it when going back, and start it
again.

## Restore a backup

The daemon refuses to start, and leaves everything untouched, when `crew.sqlite3` is damaged, not a
crew database, has a write-ahead log, is of an unknown or newer schema, or is missing while backups
or a journal of it exist. It then exits with code 8, as after a failed migration, and forgeup does
not start it again. Find out which it was:

```sh
forgeup logs crew --lines 20
```

A database of a newer schema needs the newer binary, or a rollback: `forgeup rollback crew` has the
previous build run `forge-crew contract restore --dir <dir>`, which sets the newer database aside in
`set-aside/` and copies the newest backup it can open into its place. A failed migration left the database
unchanged, so roll back without restoring.

To restore by hand, losing every Start recorded since the backup:

```sh
forgeup stop crew
cd ~/.local/share/forge/profiles/default/crew
mkdir -p -m 700 set-aside
mv crew.sqlite3 set-aside/by-hand-2026-12-01.sqlite3
mv crew.sqlite3-journal set-aside/by-hand-2026-12-01.sqlite3-journal
cp backups/by-hand-2026-12-01.sqlite3 crew.sqlite3
forgeup start crew
forge-crew daemon status
```

Try both `mv` commands: a journal that stayed could be applied to the restored database. The daemon
never reads `set-aside/`. The signing key is not in the database and stays as it is.

## Output and failures

With `--json`, a command prints one JSON object on standard output. A failure prints
`forge-crew: <word>: <message>` on standard error, sometimes with a `hint:` line, and with `--json`
also `{"error":{"word":"…","message":"…"}}` on standard output.

| Word | Exit | When |
| --- | --- | --- |
| `refused` | 1 | another rule refused it, such as a daemon running during `contract restore` |
| `usage` | 2 | the arguments are not a command, or `FORGE_CREW_LOG` is no level |
| `operator-only` | 1 | `identity rotate` without `--operator`, or with `AI_AGENT` set |
| `key-unusable` | 1 | `daemon run`: `identity.key` can't be read or holds no `k4.secret` |
| `unknown-start` | 1 | no Start has the id or the Label given |
| `kind-missing` | 1 | `start`: the Kind's program is not on `PATH` |
| `folder-missing` | 1 | `start`: the working folder does not exist or is no folder |
| `flag-refused` | 1 | `start`: a native flag would be read as a prompt, chooses a non-interactive mode, or carries a key |
| `folder-untrusted` | 1 | `start`: the account has not trusted the working folder; `--skip-trust-check` starts anyway |
| `label-invalid` | 1 | `start`: the Label is not 1 to 32 lowercase letters, digits and dashes, or reads as a Start id |
| `label-taken` | 1 | `start`: a reserved or Running Start holds the Label |
| `principal-refused` | 1 | `start --as`: crew never issued the Principal, or a reserved or Running Start acts as it |
| `roster-invalid` | 1 | `up`: the Roster cannot be read, or has a duplicate Label, an unknown key, both `prompt` and `prompt_file`, or an entry `start` would refuse; nothing was started |
| `failed` | 1 | `start`: the Start failed, and nothing of it runs; `up`: an entry failed |
| `uncertain` | 7 | `start`: the Agent may be running, but crew cannot tell |
| `stop-failed` | 1 | `stop`: the Agent's process or tab could not be ended; its State is unchanged |
| `daemon-unavailable` | 6 | no daemon could be reached, or it closed the connection before answering |
| `herdr-unavailable` | 6 | `start`: the herdr chosen for a tab does not answer, or does not say which protocol it speaks |
| `workshop-refused` | 1 | `start`: a check before a Workshop Start failed; the message says what to fix |
| `workshop-unavailable` | 6 | `start`: the `workshop` program is not on `PATH`, or did not answer |
| `version-mismatch` | 6 | the CLI and the daemon speak different protocols |
| `storage-error` | 6 | the daemon could not use its database or keep its key, such as on a full disk |
| `unsupported` | 6 | not on this platform |
| `unknown` | 7 | anything else |
| `migration-failed` | 8 | `daemon run`: the database could not be moved to its schema |
| `store-refused` | 8 | `daemon run`: the database is not one it may use; see [Restore a backup](#restore-a-backup) |
