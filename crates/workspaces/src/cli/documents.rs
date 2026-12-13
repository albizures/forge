//! Every `forge-workspaces` command in the Forge skills and in this Tool's README is one that the
//! CLI takes. They are parsed and never run, so no daemon is needed.
use super::{Cli, Unparsed, parse};
use crate::build::Build;
use clap::CommandFactory;
use std::{collections::BTreeSet, fs, path::Path};

/// This Tool's README, which shows every command.
const README: (&str, &str) = (
    "crates/workspaces/README.md",
    include_str!("../../README.md"),
);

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
const PROGRAM: &str = "forge-workspaces";

/// Finds the `forge-workspaces` commands of a document: the lines of its `sh` blocks, and code in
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
/// `placeholders`, as in running text, a word such as `<project-id>` stands for a value.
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

/// A word such as `<worktree-id>`, which running text uses for a value.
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

fn is_command(words: &[String]) -> Result<(), String> {
    match parse(words.iter().map(Into::into).collect(), &Build::current()) {
        Ok(_) | Err(Unparsed::Printed(_)) => Ok(()),
        Err(Unparsed::Usage(failure)) => Err(failure.to_string()),
    }
}

#[test]
fn own_commands_are_found_and_other_programs_lines_are_skipped() {
    let found = examples(
        "Run `forge-workspaces here`, then `git status`.\n\
         ```sh\n\
         cd /home/a/projects/factory\n\
         forge-workspaces worktree create forge 44 --branch task/44 --base main\n\
         printf '*\\n' > /tmp/x/.gitignore\n\
         forge-records record open --body - <<'EOF'\n\
         forge-workspaces nonsense inside a heredoc\n\
         EOF\n\
         # forge-workspaces nonsense in a comment\n\
         forge-workspaces project add life-engine --setup-hook 'pnpm install --frozen-lockfile'\n\
         ```\n\
         ```text\n\
         forge-workspaces nonsense in another language\n\
         ```\n\
         - indented:\n\
         \n  ```sh\n  forge-workspaces worktree list\n  ```\n",
    )
    .unwrap();
    let found: Vec<(usize, String)> = found
        .into_iter()
        .map(|example| (example.line, example.words.join("+")))
        .collect();
    assert_eq!(
        found,
        [
            (1, "forge-workspaces+here".to_owned()),
            (
                4,
                "forge-workspaces+worktree+create+forge+44+--branch+task/44+--base+main".to_owned()
            ),
            (
                10,
                "forge-workspaces+project+add+life-engine+--setup-hook+pnpm install --frozen-lockfile"
                    .to_owned()
            ),
            (18, "forge-workspaces+worktree+list".to_owned()),
        ]
    );
}

#[test]
fn running_text_may_hold_placeholders_for_values() {
    let found =
        examples("Run `forge-workspaces worktree info <project-id> <worktree-id>`.\n").unwrap();
    assert_eq!(found[0].words[3..], ["<project-id>", "<worktree-id>"]);
    assert!(is_command(&found[0].words).is_ok());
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
        "```sh\nforge-workspaces here\n",
        "```sh\nforge-workspaces here | cat\n```\n",
        "```sh\ntrue && forge-workspaces here\n```\n",
        "```sh\nforge-workspaces worktree create forge 'unclosed\n```\n",
        "```sh\nforge-workspaces here <<EOF\nEOF\n```\n",
        "```sh\ngit log <<'EOF'\n```\n",
        "Run `forge-workspaces\nhere`, or `forge-workspaces here`.\n",
        "```sh\nforge-workspaces worktree create <project-id> 44 --branch task/44\n```\n",
    ] {
        assert!(examples(document).is_err(), "{document}");
    }
}

#[test]
fn a_broken_command_does_not_parse() {
    let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
    assert!(is_command(&words("forge-workspaces worktree create forge 44")).is_err());
    assert!(is_command(&words("forge-workspaces worktree nonsense")).is_err());
    assert!(
        is_command(&words(
            "forge-workspaces worktree create forge 44 --branch task/44"
        ))
        .is_ok()
    );
    assert!(is_command(&words("forge-workspaces worktree --help")).is_ok());
}

#[test]
fn documented_commands_parse() {
    let mut documents = skill_documents();
    assert!(
        documents
            .iter()
            .any(|(name, _)| name == "skills/forge-workspaces/SKILL.md"),
        "no forge-workspaces skill"
    );
    documents.push((README.0.to_owned(), README.1.to_owned()));
    let mut covered = BTreeSet::new();
    for (name, document) in &documents {
        for Example { line, words } in examples(document).expect(name) {
            is_command(&words).unwrap_or_else(|wrong| panic!("{name}:{line}: {wrong}"));
            covered.insert(words[1].clone());
        }
    }
    for command in Cli::command().get_subcommands() {
        let name = command.get_name();
        assert!(name == "help" || covered.contains(name), "{name}");
    }
}

/// The skill shows an agent every command it runs, and `--force` and `recover` only as the
/// Operator's.
#[test]
fn the_skill_shows_the_agent_its_commands() {
    let skill = skill_documents()
        .into_iter()
        .find(|(name, _)| name == "skills/forge-workspaces/SKILL.md")
        .expect("no forge-workspaces skill")
        .1;
    let shown: BTreeSet<String> = examples(&skill)
        .unwrap()
        .into_iter()
        .map(|example| {
            example.words[1..]
                .iter()
                .take(2)
                .cloned()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    for command in [
        "here --json",
        "worktree create",
        "worktree info",
        "worktree list",
        "worktree remove",
        "worktree doctor",
    ] {
        assert!(shown.contains(command), "{command} in {shown:?}");
    }
}
