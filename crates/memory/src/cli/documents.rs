//! Every `forge-memory` command in the Forge skills and in this Tool's README is one that the
//! CLI takes. They are parsed and never run, so no daemon is needed.
use super::{Cli, Unparsed, parse};
use crate::build::Build;
use clap::CommandFactory;
use std::{collections::BTreeSet, fs, path::Path};

/// This Tool's README, which shows every command.
const README: (&str, &str) = ("crates/memory/README.md", include_str!("../../README.md"));

/// The skill that teaches agents this Tool.
const SKILL: &str = "skills/forge-memory/SKILL.md";

/// Every Markdown file of every skill in the repository's `skills` folder, by its path from the
/// repository's root. Read when the test runs, so a skill added or deleted needs no change here.
fn skill_documents() -> Vec<(String, String)> {
    let skills = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills");
    let mut documents = Vec::new();
    for skill in fs::read_dir(&skills).expect("the skills folder") {
        let skill = skill.expect("a skill").path();
        if !skill.is_dir() {
            continue;
        }
        for file in fs::read_dir(&skill).expect("a skill folder") {
            let file = file.expect("a skill file").path();
            if file.extension().is_some_and(|extension| extension == "md") {
                let name = file.strip_prefix(&skills).expect("inside skills").display();
                let text = fs::read_to_string(&file).expect("a Markdown file");
                documents.push((format!("skills/{name}"), text));
            }
        }
    }
    documents.sort();
    documents
}

/// A command as a document has it.
#[derive(Debug, Eq, PartialEq)]
struct Example {
    line: usize,
    words: Vec<String>,
}

/// Where a line of a document sits: in running text, in a `sh` block, or in another block.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fence {
    Outside,
    Shell,
    Other,
}

impl Fence {
    /// The state after a line that opens or closes a block with `language`.
    fn toggled(self, language: &str) -> Self {
        match self {
            Self::Outside if language.trim() == "sh" => Self::Shell,
            Self::Outside => Self::Other,
            Self::Shell | Self::Other => Self::Outside,
        }
    }
}

/// The program whose commands are checked here.
const PROGRAM: &str = "forge-memory";

/// Finds the `forge-memory` commands of a document: the lines of its `sh` blocks, and code in
/// its text, that begin with the program's name. Lines of other programs, and the bodies of their
/// quoted heredocs, are skipped before anything else is checked, so a document may hold commands
/// of other Tools or none of this one. A command hidden after `&&`, `|` or `;` is refused.
fn examples(document: &str) -> Result<Vec<Example>, String> {
    let mut found = Vec::new();
    let mut fence = Fence::Outside;
    let mut heredoc: Option<String> = None;
    for (line, text) in (1..).zip(document.lines()) {
        let at = |wrong: &str| format!("line {line}: {wrong}: {text}");
        let trimmed = text.trim();
        if let Some(end) = &heredoc {
            if trimmed == end {
                heredoc = None;
            } else if trimmed.starts_with("```") {
                return Err(at("a heredoc without its end"));
            }
            continue;
        }
        if let Some(language) = trimmed.strip_prefix("```") {
            fence = fence.toggled(language);
            continue;
        }
        match fence {
            Fence::Shell => {
                let (command, end) = match trimmed.split_once(" <<") {
                    Some((command, end)) => (command, Some(end.trim_start_matches('-'))),
                    None => (trimmed, None),
                };
                let own = command.split_whitespace().next() == Some(PROGRAM);
                if let Some(end) = end {
                    let quoted = end
                        .strip_prefix('\'')
                        .and_then(|end| end.strip_suffix('\''));
                    heredoc = Some(match quoted {
                        Some(end) => end.to_owned(),
                        None if own => return Err(at("a heredoc not quoted")),
                        None => end.to_owned(),
                    });
                }
                if command.is_empty() || command.starts_with('#') {
                    continue;
                }
                if own {
                    let words = words(command, false).ok_or_else(|| at("not one plain command"))?;
                    found.push(Example { line, words });
                } else if hides_a_command(command) {
                    return Err(at("a command hidden behind another"));
                }
            }
            Fence::Other => {}
            Fence::Outside => {
                if !text.matches('`').count().is_multiple_of(2) {
                    return Err(at("code that goes on to the next line"));
                }
                for code in text.split('`').skip(1).step_by(2) {
                    if code.starts_with(&format!("{PROGRAM} ")) {
                        let words = words(code, true).ok_or_else(|| at("not one plain command"))?;
                        found.push(Example { line, words });
                    } else if hides_a_command(code) {
                        return Err(at("a command hidden behind another"));
                    }
                }
            }
        }
    }
    if fence != Fence::Outside || heredoc.is_some() {
        return Err("a block without its end".to_owned());
    }
    Ok(found)
}

/// Whether a line of another program runs this one after `&&`, `||`, `|` or `;`.
fn hides_a_command(line: &str) -> bool {
    line.split(['&', '|', ';'])
        .skip(1)
        .any(|part| part.split_whitespace().next() == Some(PROGRAM))
}

/// Splits a command line that holds nothing for the shell to change but plain quotes. With
/// `placeholders`, as in running text, a word such as `<id>` stands for a value.
fn words(line: &str, placeholders: bool) -> Option<Vec<String>> {
    let mut words = Vec::new();
    for (quoted, part) in line
        .split('\'')
        .enumerate()
        .map(|(n, part)| (n % 2 == 1, part))
    {
        if quoted {
            words.push(part.to_owned());
            continue;
        }
        for word in part.split_whitespace() {
            if !(placeholders && is_placeholder(word))
                && word.contains(['"', '\\', '$', '`', ';', '|', '&', '<', '>', '*', '('])
            {
                return None;
            }
            words.push(word.to_owned());
        }
    }
    (line.matches('\'').count().is_multiple_of(2) && !words.is_empty()).then_some(words)
}

/// A word such as `<id>`, which running text uses for a value.
fn is_placeholder(word: &str) -> bool {
    word.strip_prefix('<')
        .and_then(|word| word.strip_suffix('>'))
        .is_some_and(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
}

/// Whether the CLI takes these words, a placeholder standing for a value of its kind.
fn is_command(words: &[String]) -> Result<(), String> {
    let values = words.iter().map(|word| value(word).into()).collect();
    match parse(values, &Build::current()) {
        Ok(_) | Err(Unparsed::Printed(_)) => Ok(()),
        Err(Unparsed::Usage(failure)) => Err(failure.to_string()),
    }
}

/// A word as it is, or what a placeholder may stand for: `1` is a Memory Identifier, a Project Id
/// and text alike.
fn value(word: &str) -> &str {
    match word {
        "<state>" => "stale",
        _ if is_placeholder(word) => "1",
        _ => word,
    }
}

#[test]
fn own_commands_are_found_and_other_programs_lines_are_skipped() {
    let found = examples(
        "Run `forge-memory list`, then `git status`.\n\
         ```sh\n\
         cd /home/me/work/factory\n\
         forge-memory add --summary 'CI needs Node 24' --project forge --body - <<'EOF'\n\
         forge-memory nonsense inside a heredoc\n\
         EOF\n\
         forge-workspaces here --json\n\
         # forge-memory nonsense in a comment\n\
         forge-memory show 7 12\n\
         ```\n\
         ```text\n\
         forge-memory nonsense in another language\n\
         ```\n\
         - indented:\n\
         \n  ```sh\n  forge-memory project list\n  ```\n",
    )
    .unwrap();
    let found: Vec<(usize, String)> = found
        .into_iter()
        .map(|example| (example.line, example.words.join("+")))
        .collect();
    assert_eq!(
        found,
        [
            (1, "forge-memory+list".to_owned()),
            (
                4,
                "forge-memory+add+--summary+CI needs Node 24+--project+forge+--body+-".to_owned()
            ),
            (9, "forge-memory+show+7+12".to_owned()),
            (17, "forge-memory+project+list".to_owned()),
        ]
    );
}

#[test]
fn running_text_may_hold_placeholders_for_values() {
    let found = examples(
        "Run `forge-memory confirm <id>`, or `forge-memory edit <id> --project <project-id>`.\n",
    )
    .unwrap();
    assert_eq!(found[0].words[2..], ["<id>"]);
    for example in found {
        assert!(is_command(&example.words).is_ok(), "{example:?}");
    }
}

#[test]
fn a_document_without_own_commands_is_accepted() {
    assert_eq!(
        examples("# Spec\n\n```sh\nforge-records here\n```\n"),
        Ok(vec![])
    );
}

#[test]
fn a_document_that_hides_or_garbles_own_commands_is_refused() {
    for document in [
        "```sh\nforge-memory list\n",
        "```sh\nforge-memory list | cat\n```\n",
        "```sh\ntrue && forge-memory list\n```\n",
        "```sh\nforge-memory list --text 'unclosed\n```\n",
        "```sh\nforge-memory list <<EOF\nEOF\n```\n",
        "```sh\ngit log <<'EOF'\n```\n",
        "Run `forge-memory\nlist`, or `forge-memory list`.\n",
        "```sh\nforge-memory show <id>\n```\n",
    ] {
        assert!(examples(document).is_err(), "{document}");
    }
}

#[test]
fn a_broken_command_does_not_parse() {
    let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
    assert!(is_command(&words("forge-memory add --summary text")).is_err());
    assert!(is_command(&words("forge-memory edit 12 --author codex")).is_err());
    assert!(is_command(&words("forge-memory project nonsense")).is_err());
    assert!(is_command(&words("forge-memory add --summary text --no-projects")).is_ok());
    assert!(is_command(&words("forge-memory project --help")).is_ok());
}

/// The Tool may be merged before its skill, so a missing skill fails nothing.
#[test]
fn documented_commands_parse() {
    let mut documents = skill_documents();
    assert!(!documents.is_empty(), "no skills");
    documents.push((README.0.to_owned(), README.1.to_owned()));
    for (name, document) in &documents {
        for Example { line, words } in examples(document).expect(name) {
            is_command(&words).unwrap_or_else(|wrong| panic!("{name}:{line}: {wrong}"));
        }
    }
}

#[test]
fn the_readme_shows_every_command() {
    let shown: BTreeSet<String> = examples(README.1)
        .unwrap()
        .into_iter()
        .map(|example| example.words[1..].join(" "))
        .collect();
    for command in Cli::command().get_subcommands() {
        let name = command.get_name();
        let mut below = command.get_subcommands().peekable();
        let every: Vec<String> = if below.peek().is_some() {
            below
                .map(|inner| format!("{name} {}", inner.get_name()))
                .collect()
        } else {
            vec![name.to_owned()]
        };
        for command in every {
            let is_shown = shown
                .iter()
                .any(|line| line == &command || line.starts_with(&format!("{command} ")));
            assert!(is_shown, "{command} in {shown:#?}");
        }
    }
}

/// Once the skill is there, it shows an agent every command it runs.
#[test]
fn the_skill_shows_the_agent_its_commands() {
    let documents = skill_documents();
    let Some((_, skill)) = documents.iter().find(|(name, _)| name == SKILL) else {
        return;
    };
    let shown: BTreeSet<String> = examples(skill)
        .unwrap()
        .into_iter()
        .map(|example| {
            let words = &example.words[1..];
            let length = if words[0] == "project" { 2 } else { 1 };
            words[..length.min(words.len())].join(" ")
        })
        .collect();
    for command in [
        "add",
        "show",
        "list",
        "edit",
        "confirm",
        "remove",
        "project add",
        "project list",
    ] {
        assert!(shown.contains(command), "{command} in {shown:?}");
    }
}
