//! The vendors' own command lines, as far as it takes to refuse what would make a Child another
//! session than the chosen one, or not one to talk to. Read from Claude Code 2.1.333 and Pi.
use crate::{failure::Failure, identity::Vendor};

/// What arguments that may be passed say.
pub(crate) struct Flags {
    /// Whether they tell Pi to trust the directory or not to.
    pub(crate) decides_trust: bool,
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
    Session,
    Interactive,
    Key,
}

/// Goes through a vendor's arguments as its program does.
pub(crate) fn check(vendor: Vendor, arguments: &[String]) -> Result<Flags, Failure> {
    let mut flags = Flags {
        decides_trust: false,
    };
    let mut rest = arguments.iter().peekable();
    while let Some(argument) = rest.next() {
        if argument == "--" || !is_flag(argument) {
            return Err(Failure::refused(format!(
                "{} after -- would be read as a prompt. The Instructions go on standard input; \
                 a value of an unfamiliar flag goes after a = in the same argument.",
                quoted(vendor, argument)
            )));
        }
        let (flag, value) = match argument.split_once('=') {
            Some((flag, _)) if flag.starts_with("--") => (flag, true),
            _ => (argument.as_str(), false),
        };
        if vendor == Vendor::Claude && !flag.starts_with("--") && flag.len() > 2 {
            return Err(Failure::refused(
                "short flags of claude after -- go one by one, with their values apart.",
            ));
        }
        if let Some(why) = refused(vendor, flag) {
            return Err(Failure::refused(match why {
                Why::Session => {
                    format!("{flag} is not allowed after --: the broker chooses the session.")
                }
                Why::Interactive => format!(
                    "{flag} is not allowed after --: the broker runs the agent interactively in its pane."
                ),
                Why::Key => {
                    format!("{flag} is not allowed after --: a key would be stored and shown.")
                }
            }));
        }
        flags.decides_trust |=
            matches!(flag, "--approve" | "-a" | "--no-approve" | "-na") && !value;
        if value {
            continue;
        }
        let follows = |next: Option<&&String>| next.is_some_and(|next| !ends(vendor, next));
        match takes(vendor, flag) {
            Takes::Nothing => {}
            Takes::Maybe => {
                if follows(rest.peek()) {
                    rest.next();
                }
            }
            Takes::One | Takes::Many if rest.peek().is_none() => {
                return Err(Failure::refused(format!("{flag} after -- needs a value.")));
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

fn is_flag(argument: &str) -> bool {
    argument.len() > 1 && argument.starts_with('-')
}

/// Whether an argument ends the values of a flag that need not have this one.
fn ends(vendor: Vendor, argument: &str) -> bool {
    match vendor {
        Vendor::Claude => is_flag(argument),
        // Those with an @ are files.
        Vendor::Pi => argument.starts_with(['-', '@']),
    }
}

/// An argument that is no flag, which may be a secret or long.
fn quoted(vendor: Vendor, argument: &str) -> String {
    if argument == "--" {
        return "a second --".to_owned();
    }
    format!("an argument of {} that is no flag", vendor.as_str())
}

fn refused(vendor: Vendor, flag: &str) -> Option<Why> {
    match vendor {
        Vendor::Claude => match flag {
            "--session-id"
            | "-r"
            | "--resume"
            | "-c"
            | "--continue"
            | "--fork-session"
            | "--from-pr"
            | "--teleport"
            | "--resume-session-at" => Some(Why::Session),
            "-p" | "--print" | "--bg" | "--background" | "--cloud" | "--remote"
            | "--environment" | "--desktop" | "--tmux" | "--input-format" | "--output-format"
            | "--sdk-url" | "--init-only" | "-h" | "--help" | "-v" | "--version" => {
                Some(Why::Interactive)
            }
            _ => None,
        },
        Vendor::Pi => match flag {
            "--session-id" | "--session" | "--no-session" | "--fork" | "-r" | "--resume" | "-c"
            | "--continue" => Some(Why::Session),
            "-p" | "--print" | "--mode" | "--export" | "--list-models" | "-h" | "--help" | "-v"
            | "--version" => Some(Why::Interactive),
            "--api-key" => Some(Why::Key),
            _ => None,
        },
    }
}

fn takes(vendor: Vendor, flag: &str) -> Takes {
    match vendor {
        Vendor::Claude => match flag {
            "--add-dir" | "--allowedTools" | "--allowed-tools" | "--betas" | "--channels"
            | "--disallowedTools" | "--disallowed-tools" | "--file" | "--mcp-config"
            | "--tools" => Takes::Many,
            "-d"
            | "--debug"
            | "--prompt-suggestions"
            | "--remote-control"
            | "-w"
            | "--worktree" => Takes::Maybe,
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
            | "--setting-sources"
            | "--settings"
            | "--system-prompt"
            | "--system-prompt-file"
            | "--system-prompt-snapshot" => Takes::One,
            _ => Takes::Nothing,
        },
        Vendor::Pi => match flag {
            "--provider"
            | "--model"
            | "--models"
            | "--system-prompt"
            | "--append-system-prompt"
            | "-n"
            | "--name"
            | "--session-dir"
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
