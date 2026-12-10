//! A fake `workshop` program on the Caller's `PATH`, and the workshop it stands for: workshop
//! `dev`, whose project is the World's root (it holds `.workshop/dev.yaml`), so that the Callers'
//! `work` folder is in it.
//!
//! It records every command it is given, and answers from files in its state folder, which the
//! test scripts:
//!
//! - `info`: the workshop's status as YAML, or a failure once the workshop is removed;
//! - `list`: the workshop, while it exists;
//! - `connections`: one connected tunnel per slot connected, and one plug that is not;
//! - `exec`: runs the command on this host, in the `-w` folder, with only the variables passed by
//!   `--env NAME` (a `--env NAME=value` is refused), the inside `PATH` and the fake Kinds' own
//!   test variables. Paths hidden from the workshop are missing inside: as `-w` they fail the
//!   exec, and as arguments they are swapped for a path that does not exist;
//! - every command fails while the workshop is down.
//!
//! The definition is a file the test writes, as the Operator would.

use std::{
    fmt::Write,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// The workshop's name.
pub const NAME: &str = "dev";

/// A scripted workshop.
pub struct FakeWorkshop {
    state: PathBuf,
    project: PathBuf,
}

impl FakeWorkshop {
    /// Installs the fake `workshop` into `bin`, with its state in `state`, standing for a Ready
    /// workshop `dev` whose project is `project`, with the fake Kinds of `kinds` on `PATH` inside.
    pub fn install(bin: &Path, state: &Path, project: &Path, kinds: &Path) -> Self {
        let inside = state.join("inside-bin");
        fs::create_dir_all(&inside).unwrap();
        for program in ["sh", "cat", "cut", "setsid"] {
            std::os::unix::fs::symlink(super::kinds::system_program(program), inside.join(program))
                .unwrap();
        }
        for kind in super::kinds::KINDS {
            fs::copy(kinds.join(kind), inside.join(kind)).unwrap();
        }
        fs::write(state.join("hidden"), "").unwrap();
        let script = format!(
            r#"#!{bash}
state='{state}'
{{ printf '%s\037' "$@"; printf '\036'; }} >> "$state/calls"
if [ -e "$state/down" ]; then echo "error: cannot reach workshopd" >&2; exit 1; fi
command=$1; shift
case $command in
  info)
    if [ ! -e "$state/status" ]; then echo "error: workshop \"$1\" not found" >&2; exit 1; fi
    printf 'name: %s\nbase: ubuntu@24.04\nstatus: %s\n' "$1" "$(<"$state/status")"
    ;;
  list)
    echo "PROJECT  WORKSHOP  STATUS  NOTES"
    if [ -e "$state/status" ]; then echo "project  dev  $(<"$state/status")  -"; fi
    ;;
  connections)
    echo "INTERFACE  PLUG              SLOT              NOTES"
    while read -r slot; do
      [ -n "$slot" ] && echo "tunnel     $1/tools:$slot  $1/system:$slot  manual"
    done < "$state/connected"
    echo "tunnel     $1/tools:loose    -                 -"
    ;;
  exec)
    project= folder=/ vars=()
    while [ $# -gt 0 ]; do
      case $1 in
        -p) project=$2; shift 2 ;;
        -w) folder=$2; shift 2 ;;
        --env)
          case $2 in *=*) echo "fake workshop: --env $2 has a value" >&2; exit 97 ;; esac
          name=$2
          [ -n "${{!name+set}}" ] && vars+=("$name=${{!name}}")
          shift 2 ;;
        --) shift; break ;;
        -*) echo "fake workshop: unknown flag $1" >&2; exit 98 ;;
        *) shift ;;
      esac
    done
    [ -n "$project" ] || {{ echo "fake workshop: no -p" >&2; exit 96; }}
    mapfile -t hidden < "$state/hidden"
    args=()
    for arg in "$@"; do
      for path in "${{hidden[@]}}"; do
        if [ "$arg" = "$path" ]; then arg="$state/nowhere$arg"; fi
        if [ "$folder" = "$path" ]; then echo "error: $folder: no such directory" >&2; exit 1; fi
      done
      args+=("$arg")
    done
    cd "$folder" || exit 1
    # Not exec'd: like the real one, it is not the process that runs inside.
    {env} -i PATH="$state/inside-bin" FAKE_KIND_RECORDS="$FAKE_KIND_RECORDS" \
      FAKE_KIND_CUE="$FAKE_KIND_CUE" "${{vars[@]}}" "${{args[@]}}"
    exit $?
    ;;
  *) echo "fake workshop: $command is not scripted" >&2; exit 95 ;;
esac
"#,
            bash = super::kinds::system_program("bash").display(),
            env = super::kinds::system_program("env").display(),
            state = state.display(),
        );
        let program = bin.join("workshop");
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let workshop = Self {
            state: state.to_owned(),
            project: project.to_owned(),
        };
        workshop.status("Ready");
        workshop.connect(&[]);
        workshop.define(&[]);
        workshop
    }

    /// What `workshop info` says the workshop's status is.
    pub fn status(&self, status: &str) {
        fs::write(self.state.join("status"), status).unwrap();
    }

    /// The workshop no longer exists: `workshop info` fails.
    pub fn remove(&self) {
        fs::remove_file(self.state.join("status")).unwrap();
    }

    /// The system slots whose tunnels are connected.
    pub fn connect(&self, slots: &[&str]) {
        fs::write(self.state.join("connected"), slots.join("\n") + "\n").unwrap();
    }

    /// Writes the definition, with these system tunnel slots and their endpoints.
    pub fn define(&self, slots: &[(&str, &str)]) {
        let mut text =
            format!("name: {NAME}\nbase: ubuntu@24.04\nsdks:\n  - name: system\n    slots:\n");
        if slots.is_empty() {
            text.push_str("      {}\n");
        }
        for (slot, endpoint) in slots {
            writeln!(
                text,
                "      {slot}:\n        interface: tunnel\n        endpoint: {endpoint}"
            )
            .unwrap();
        }
        let folder = self.project.join(".workshop");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{NAME}.yaml")), text).unwrap();
    }

    /// The workshop does not see this host path.
    pub fn hide(&self, path: &Path) {
        let mut hidden = fs::read_to_string(self.state.join("hidden")).unwrap();
        writeln!(hidden, "{}", path.display()).unwrap();
        fs::write(self.state.join("hidden"), hidden).unwrap();
    }

    /// The Kind is not installed inside.
    pub fn uninstall(&self, kind: &str) {
        fs::remove_file(self.state.join("inside-bin").join(kind)).unwrap();
    }

    /// Every command fails while it is down.
    pub fn down(&self, down: bool) {
        let flag = self.state.join("down");
        if down {
            fs::write(flag, "").unwrap();
        } else {
            fs::remove_file(flag).unwrap();
        }
    }

    /// Every command the fake was given, as its arguments.
    pub fn calls(&self) -> Vec<Vec<String>> {
        let text = fs::read_to_string(self.state.join("calls")).unwrap_or_default();
        text.split('\u{1e}')
            .filter(|call| !call.is_empty())
            .map(|call| {
                let mut args: Vec<String> = call.split('\u{1f}').map(str::to_owned).collect();
                // Every argument ends with the separator, so the last split is empty.
                assert_eq!(args.pop().as_deref(), Some(""));
                args
            })
            .collect()
    }
}
