//! Every `forge-crew` command in the Forge skills and in this Tool's README is one that the CLI
//! takes. They are parsed and never run, so no daemon is needed. The skill and the README also
//! keep the warnings and the Workshop template an Operator and an agent rely on.
use super::{Cli, Unparsed, parse};
use crate::build::Build;
use clap::CommandFactory;
use std::{collections::BTreeSet, fs, path::Path};

/// This Tool's README, which shows every command.
const README: (&str, &str) = ("crates/crew/README.md", include_str!("../../README.md"));

/// The skill that teaches agents crew.
const SKILL: &str = "skills/forge-crew/SKILL.md";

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

fn skill() -> String {
    skill_documents()
        .into_iter()
        .find(|(name, _)| name == SKILL)
        .expect("no forge-crew skill")
        .1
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
const PROGRAM: &str = "forge-crew";

/// Finds the `forge-crew` commands of a document: the lines of its `sh` blocks, without a
/// trailing ` # comment`, and code in its text, that begin with the program's name. Lines of other
/// programs, and the bodies of quoted heredocs, are skipped, so a document may hold commands of
/// other Tools or none of this one. A command hidden after `&&`, `|` or `;` is refused.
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
                let trimmed = trimmed
                    .split_once(" #")
                    .map_or(trimmed, |(command, _)| command.trim_end());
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
/// `placeholders`, as in running text, a word such as `<label>` stands for a value.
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

/// A word such as `<label>` or `workshop:<name>`, which running text uses for a value.
fn is_placeholder(word: &str) -> bool {
    let word = word.split_once(':').map_or(word, |(_, value)| value);
    word.strip_prefix('<')
        .and_then(|word| word.strip_suffix('>'))
        .is_some_and(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
}

/// Whether the CLI takes these words, a placeholder standing for a value of its own name.
fn is_command(words: &[String]) -> Result<(), String> {
    let values = words
        .iter()
        .map(|word| word.replace(['<', '>'], "").into())
        .collect();
    match parse(values, &Build::current()) {
        Ok(_) | Err(Unparsed::Printed(_)) => Ok(()),
        Err(Unparsed::Usage(failure)) => Err(failure.to_string()),
    }
}

#[test]
fn own_commands_are_found_and_other_programs_lines_are_skipped() {
    let found = examples(
        "Run `forge-crew show s12`, then `git status`.\n\
         ```sh\n\
         forge-crew start claude --label reviewer --prompt-file - -- --model sonnet <<'EOF'\n\
         forge-crew nonsense inside a heredoc\n\
         EOF\n\
         forge-broker wait --timeout 30m\n\
         # forge-crew nonsense in a comment\n\
         forge-crew agents --all     # every Start\n\
         ```\n\
         ```text\n\
         forge-crew nonsense in another language\n\
         ```\n",
    )
    .unwrap();
    let found: Vec<(usize, String)> = found
        .into_iter()
        .map(|example| (example.line, example.words.join("+")))
        .collect();
    assert_eq!(
        found,
        [
            (1, "forge-crew+show+s12".to_owned()),
            (
                3,
                "forge-crew+start+claude+--label+reviewer+--prompt-file+-+--+--model+sonnet"
                    .to_owned()
            ),
            (8, "forge-crew+agents+--all".to_owned()),
        ]
    );
}

#[test]
fn running_text_may_hold_placeholders_for_values() {
    let found =
        examples("Run `forge-crew start claude --label <label> --isolation workshop:<name>`.\n")
            .unwrap();
    assert_eq!(
        found[0].words[4..],
        ["<label>", "--isolation", "workshop:<name>"]
    );
    assert!(is_command(&found[0].words).is_ok());
}

#[test]
fn a_document_that_hides_or_garbles_own_commands_is_refused() {
    for document in [
        "```sh\nforge-crew agents\n",
        "```sh\nforge-crew agents | cat\n```\n",
        "```sh\ntrue && forge-crew agents\n```\n",
        "```sh\nforge-crew show 'unclosed\n```\n",
        "```sh\nforge-crew start claude --label x --prompt-file - <<EOF\nEOF\n```\n",
        "Run `forge-crew\nagents`, or `forge-crew agents`.\n",
        "```sh\nforge-crew show <label>\n```\n",
    ] {
        assert!(examples(document).is_err(), "{document}");
    }
}

#[test]
fn a_broken_command_does_not_parse() {
    let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
    assert!(is_command(&words("forge-crew start claude")).is_err());
    assert!(is_command(&words("forge-crew agents --everything")).is_err());
    assert!(is_command(&words("forge-crew start claude --label x")).is_ok());
    assert!(is_command(&words("forge-crew up --help")).is_ok());
}

#[test]
fn documented_commands_parse() {
    let mut documents = skill_documents();
    assert!(
        documents.iter().any(|(name, _)| name == SKILL),
        "no forge-crew skill"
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

/// The skill shows an agent the commands it runs, and keeps the rules that stop it starting
/// Agents on its own or widening permissions by accident.
#[test]
fn the_skill_keeps_its_commands_and_warnings() {
    let skill = skill();
    let shown: BTreeSet<String> = examples(&skill)
        .unwrap()
        .into_iter()
        .map(|example| example.words[1].clone())
        .collect();
    for command in ["start", "up", "agents", "show", "logs", "stop"] {
        assert!(shown.contains(command), "{command} in {shown:?}");
    }
    for kept in [
        "**Only when asked.**",
        "hello: label",
        "--terminal headless",
        "result from lint",
        "no `$VAR`",
        "--timeout 30m",
        "forge-crew show s12",
        "--as <principal>",
        "--fresh",
        "agents --all",
        "no wider a mode than yours",
        "permission allowlists",
        "shell history",
        "your user's to arrange",
        "Turning on Isolation",
    ] {
        assert!(skill.contains(kept), "the skill lost: {kept}");
    }
    assert_eq!(state_wording(&skill), Ok(()));
    assert!(!skill.contains("[?]"));
}

/// The commands a Child runs from the prompts of the `forge-crew start` templates in a document:
/// the code in the prompt's text, its indented lines, and the bodies of their heredocs. Returns
/// each with its line, or an error when a prompt has no end.
fn child_commands(document: &str) -> Result<Vec<(usize, String)>, String> {
    let mut found = Vec::new();
    let mut lines = (1..).zip(document.lines());
    while let Some((_, text)) = lines.next() {
        let Some((command, end)) = text.trim().split_once(" <<") else {
            continue;
        };
        if command.split_whitespace().next() != Some(PROGRAM) {
            continue;
        }
        let end = end.trim_start_matches('-').trim_matches('\'');
        let mut nested: Option<String> = None;
        loop {
            let Some((line, text)) = lines.next() else {
                return Err(format!("a prompt without its end {end}"));
            };
            let trimmed = text.trim();
            if nested.as_deref() == Some(trimmed) {
                nested = None;
            } else if nested.is_some() {
                found.push((line, text.to_owned()));
            } else if trimmed == end {
                break;
            } else if text.starts_with(char::is_whitespace) {
                if let Some((_, inner)) = trimmed.split_once("<<") {
                    let inner = inner.trim_start_matches('-').trim();
                    nested = Some(inner.trim_matches(['\'', '"']).to_owned());
                }
                found.push((line, trimmed.to_owned()));
            } else {
                for code in text.split('`').skip(1).step_by(2) {
                    found.push((line, code.to_owned()));
                }
            }
        }
    }
    Ok(found)
}

/// Whether the shell would change something in a Child's command before running it: a variable,
/// a command substitution, or a heredoc whose end is not quoted. Claude Code's permission check
/// asks a person about such a command even when its program is allowed, and a headless Child has
/// nobody to ask.
fn expands(command: &str) -> bool {
    let unquoted_heredoc = command
        .split_once("<<")
        .is_some_and(|(_, end)| !end.trim_start_matches('-').trim_start().starts_with('\''));
    command.contains(['$', '`']) || unquoted_heredoc
}

#[test]
fn a_child_command_that_expands_is_found() {
    let template = "```sh\n\
         forge-crew start claude --label lint --prompt-file - <<'EOF'\n\
         Run `forge-broker register --name lint`, then send it:\n\
         \x20 forge-broker send <you> <<X\n\
         \x20 result from start $FORGE_CREW_START\n\
         \x20 X\n\
         Then `forge-broker wait $(cat id)`.\n\
         EOF\n\
         ```\n";
    let expanding: Vec<usize> = child_commands(template)
        .unwrap()
        .into_iter()
        .filter(|(_, command)| expands(command))
        .map(|(line, _)| line)
        .collect();
    assert_eq!(expanding, [4, 5, 7]);
    assert!(!expands("forge-broker send <you> <<'X'"));
    assert!(!expands("result from lint: …"));
    assert!(child_commands("forge-crew start claude --prompt-file - <<'EOF'\nhi\n").is_err());
}

/// A Child runs its template's commands under an allowlist such as `Bash(forge-broker:*)`, with
/// nobody to approve what the allowlist does not cover.
#[test]
fn the_skill_templates_give_a_child_no_command_that_expands() {
    let commands = child_commands(&skill()).unwrap();
    assert!(
        commands
            .iter()
            .any(|(_, command)| command.starts_with("forge-broker send")),
        "no Child command found in {commands:?}"
    );
    for (line, command) in commands {
        assert!(!expands(&command), "{SKILL}:{line}: {command}");
    }
}

/// Refuses a document that calls a Start's State its outcome, or its status in prose. Code may
/// say status, as `daemon status` and `--json` keys do.
fn state_wording(document: &str) -> Result<(), String> {
    if document.to_lowercase().contains("outcome") {
        return Err("a Start has a State, not an outcome".to_owned());
    }
    if prose(document).to_lowercase().contains("status") {
        return Err("a Start has a State, not a status".to_owned());
    }
    Ok(())
}

/// A Markdown document without its fenced blocks and inline code.
fn prose(document: &str) -> String {
    let mut prose = String::new();
    let mut fenced = false;
    for line in document.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        // Between backticks is code: every other piece.
        for (index, piece) in line.split('`').enumerate() {
            if index % 2 == 0 {
                prose.push_str(piece);
            }
        }
        prose.push('\n');
    }
    prose
}

#[test]
fn a_start_has_a_state_not_an_outcome_or_a_status() {
    assert!(state_wording("Look at its outcome.").is_err());
    assert!(state_wording("Look at the Start's status before stopping it.").is_err());
    assert!(state_wording("Look at its State: `forge-crew daemon status`.").is_ok());
    assert!(state_wording("```sh\nforge-crew daemon status\n```\nIts State.").is_ok());
}

/// The README's Workshop template keeps a Workshop Agent away from what it must not reach.
#[test]
fn the_readme_template_tunnels_only_what_it_must() {
    let readme = README.1;
    for kept in [
        "## Turning on Isolation",
        "interface: mount",
        "/home/workshop/.forge/broker/broker.sock",
        "setup-base",
        "- name: system",
        "restricted.sock",
        "FORGE_BROKER_DIR = \"/home/workshop/.forge/broker\"",
        "[[workshop.tunnel]]",
        "Never tunnel `broker.sock` or crew's socket",
        "identity rotate --operator",
    ] {
        assert!(readme.contains(kept), "the README lost: {kept}");
    }
}
