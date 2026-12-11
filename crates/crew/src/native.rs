//! The Kinds' own flags, read as far as it takes to refuse those that clash with what crew does: an
//! argument that would be read as a prompt, a flag that chooses a print or non-interactive mode
//! (the Terminal chooses), and a flag that carries a key (native flags are stored and shown).
//! Flags that choose a session are the Caller's to give. Read from Claude Code 2.1.333 and Pi.
use crate::{
    failure::{Failure, Word},
    kind::Kind,
};

/// What native flags that may be passed say.
pub(crate) struct Flags {
    /// Whether they tell Pi to trust the folder, or not to, so that it never asks.
    pub(crate) decide_trust: bool,
}

/// What a flag takes from the arguments after it.
#[derive(Clone, Copy)]
enum Takes {
    Nothing,
    /// The next one, whatever it is.
    One,
    /// The next one, unless it is a flag.
    Maybe,
    /// The next one whatever it is, and more until a flag.
    Many,
}

/// Why a flag is refused.
#[derive(Clone, Copy)]
enum Why {
    NotInteractive,
    Key,
}

/// Goes through a Kind's native flags as its program does.
pub(crate) fn check(kind: Kind, arguments: &[String]) -> Result<Flags, Failure> {
    let mut flags = Flags {
        decide_trust: false,
    };
    let mut rest = arguments.iter().peekable();
    while let Some(argument) = rest.next() {
        if argument == "--" || !is_flag(argument) {
            return Err(refused(format!(
                "{} would be read as a prompt. Give the prompt with --prompt or --prompt-file, \
                 and the value of a flag crew does not know after a = in the same argument, as \
                 --flag=value.",
                quoted(kind, argument)
            )));
        }
        let (flag, valued) = match argument.split_once('=') {
            Some((flag, _)) if flag.starts_with("--") => (flag, true),
            _ => (argument.as_str(), false),
        };
        if kind == Kind::Claude && !flag.starts_with("--") && flag.len() > 2 {
            return Err(refused(
                "short flags of claude after -- go one by one, with their values apart.",
            ));
        }
        if let Some(why) = clashes(kind, flag) {
            let name = kind.name();
            return Err(refused(match why {
                Why::NotInteractive => format!(
                    "{flag} is not allowed after --: crew runs {name} as --terminal says. Leave \
                     it out; --terminal headless runs its one-shot mode."
                ),
                Why::Key => format!(
                    "{flag} is not allowed after --: crew stores and shows native flags, so it \
                     would keep the key. Leave the key in {name}'s account folder or environment."
                ),
            }));
        }
        flags.decide_trust |= kind == Kind::Pi
            && matches!(flag, "--approve" | "-a" | "--no-approve" | "-na")
            && !valued;
        if valued {
            continue;
        }
        let follows = |next: Option<&&String>| next.is_some_and(|next| !ends(kind, next));
        match takes(kind, flag) {
            Takes::Nothing => {}
            Takes::Maybe => {
                if follows(rest.peek()) {
                    rest.next();
                }
            }
            Takes::One | Takes::Many if rest.peek().is_none() => {
                return Err(refused(format!("{flag} after -- needs a value.")));
            }
            Takes::One => {
                rest.next();
            }
            Takes::Many => {
                rest.next();
                while follows(rest.peek()) {
                    rest.next();
                }
            }
        }
    }
    Ok(flags)
}

fn refused(message: impl Into<String>) -> Failure {
    Failure::new(Word::FlagRefused, message)
}

fn is_flag(argument: &str) -> bool {
    argument.len() > 1 && argument.starts_with('-')
}

/// Whether an argument ends the values of a flag that need not have this one.
fn ends(kind: Kind, argument: &str) -> bool {
    match kind {
        Kind::Claude => is_flag(argument),
        // Those with an @ are files.
        Kind::Pi => argument.starts_with(['-', '@']),
    }
}

/// An argument that is no flag, which may be a secret or long, so it is never repeated.
fn quoted(kind: Kind, argument: &str) -> String {
    if argument == "--" {
        return "a second --".to_owned();
    }
    format!("an argument of {} that is no flag", kind.name())
}

fn clashes(kind: Kind, flag: &str) -> Option<Why> {
    match kind {
        Kind::Claude => match flag {
            "-p" | "--print" | "--bg" | "--background" | "--cloud" | "--remote"
            | "--environment" | "--desktop" | "--tmux" | "--input-format" | "--output-format"
            | "--sdk-url" | "--init-only" | "-h" | "--help" | "-v" | "--version" => {
                Some(Why::NotInteractive)
            }
            _ => None,
        },
        Kind::Pi => match flag {
            "-p" | "--print" | "--mode" | "--export" | "--list-models" | "-h" | "--help" | "-v"
            | "--version" => Some(Why::NotInteractive),
            "--api-key" => Some(Why::Key),
            _ => None,
        },
    }
}

fn takes(kind: Kind, flag: &str) -> Takes {
    match kind {
        Kind::Claude => match flag {
            "--add-dir" | "--allowedTools" | "--allowed-tools" | "--betas" | "--channels"
            | "--disallowedTools" | "--disallowed-tools" | "--file" | "--mcp-config"
            | "--tools" => Takes::Many,
            "-d"
            | "--debug"
            | "--prompt-suggestions"
            | "--remote-control"
            | "-w"
            | "--worktree"
            | "-r"
            | "--resume"
            | "--from-pr"
            | "--teleport" => Takes::Maybe,
            "--agent"
            | "--agents"
            | "--append-system-prompt"
            | "--append-system-prompt-file"
            | "--autocompact"
            | "--debug-file"
            | "--effort"
            | "--fallback-model"
            | "--json-schema"
            | "--max-budget-usd"
            | "--max-turns"
            | "--model"
            | "-n"
            | "--name"
            | "--permission-mode"
            | "--permission-prompt-tool"
            | "--permission-prompts"
            | "--plugin-dir"
            | "--plugin-url"
            | "--remote-control-session-name-prefix"
            | "--resume-session-at"
            | "--session-id"
            | "--setting-sources"
            | "--settings"
            | "--system-prompt"
            | "--system-prompt-file"
            | "--system-prompt-snapshot" => Takes::One,
            _ => Takes::Nothing,
        },
        Kind::Pi => match flag {
            "--provider"
            | "--model"
            | "--models"
            | "--system-prompt"
            | "--append-system-prompt"
            | "-n"
            | "--name"
            | "--session"
            | "--session-id"
            | "--session-dir"
            | "--fork"
            | "-t"
            | "--tools"
            | "-xt"
            | "--exclude-tools"
            | "--thinking"
            | "-e"
            | "--extension"
            | "--skill"
            | "--prompt-template"
            | "--theme" => Takes::One,
            "-nt"
            | "--no-tools"
            | "-nbt"
            | "--no-builtin-tools"
            | "-ne"
            | "--no-extensions"
            | "--no-mcp"
            | "-ns"
            | "--no-skills"
            | "-np"
            | "--no-prompt-templates"
            | "--no-themes"
            | "-nc"
            | "--no-context-files"
            | "--no-session"
            | "-c"
            | "--continue"
            | "-r"
            | "--resume"
            | "--verbose"
            | "-a"
            | "--approve"
            | "-na"
            | "--no-approve"
            | "--offline" => Takes::Nothing,
            // Flags of extensions, which Pi gives the next argument unless it is a flag or a file.
            _ if flag.starts_with("--") => Takes::Maybe,
            _ => Takes::Nothing,
        },
    }
}
