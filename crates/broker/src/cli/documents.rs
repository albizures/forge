//! Every command in the skill and the Operator's README is one that this broker has. They are
//! parsed and never run.
use super::{Cli, Unparsed, parse};
use crate::build::Build;
use clap::CommandFactory;
use std::collections::BTreeSet;

const DOCUMENTS: [(&str, &str); 3] = [
    (
        "skills/forge-broker/SKILL.md",
        include_str!("../../../../skills/forge-broker/SKILL.md"),
    ),
    (
        "skills/forge-broker/SPAWN.md",
        include_str!("../../../../skills/forge-broker/SPAWN.md"),
    ),
    ("crates/broker/README.md", include_str!("../../README.md")),
];

/// Commands that the removal release took away or renamed (`agents` is `participants` now), which
/// the skill and README still show until their own rewrite lands. That rewrite empties this, and
/// then it goes.
const REMOVED: [&[&str]; 4] = [
    &["spawn"],
    &["instructions"],
    &["guide", "spawn"],
    &["agents"],
];

/// Whether a documented command is one of [`REMOVED`].
fn is_removed(words: &[String]) -> bool {
    REMOVED.iter().any(|removed| {
        words.get(1..=removed.len()).is_some_and(|words| {
            words
                .iter()
                .zip(*removed)
                .all(|(word, removed)| word == removed)
        })
    })
}

/// Why a command that begins with the broker's name before it joined the Forge family is refused.
const OLD_NAME: &str = "a command of the old name, which is now forge-broker";

/// A command as a document has it.
#[derive(Debug, Eq, PartialEq)]
struct Example {
    line: usize,
    words: Vec<String>,
}

/// Finds the commands of a document: the lines of its `sh` blocks, and code in its text that
/// begins with `forge-broker`. One that begins with the old name `broker` is refused.
fn examples(document: &str) -> Result<Vec<Example>, String> {
    let mut found = Vec::new();
    let mut fence: Option<bool> = None;
    let mut heredoc: Option<String> = None;
    for (line, text) in (1..).zip(document.lines()) {
        let at = |wrong: &str| format!("line {line}: {wrong}: {text}");
        if let Some(end) = &heredoc {
            if text == end {
                heredoc = None;
            } else if text.starts_with("```") {
                return Err(at("a heredoc without its end"));
            }
            continue;
        }
        if let Some(language) = text.strip_prefix("```") {
            fence = match fence {
                None => Some(language == "sh"),
                Some(_) => None,
            };
            continue;
        }
        match fence {
            Some(true) => {
                let (command, end) = match text.split_once(" <<") {
                    Some((command, end)) => (command, Some(end)),
                    None => (text, None),
                };
                if let Some(end) = end {
                    let end = end
                        .strip_prefix('\'')
                        .and_then(|end| end.strip_suffix('\''));
                    heredoc = Some(end.ok_or_else(|| at("a heredoc not quoted"))?.to_owned());
                }
                if command.is_empty() || command.starts_with("# ") {
                    continue;
                }
                let words = words(command).ok_or_else(|| at("not one plain command"))?;
                if words[0] == "forge-broker" {
                    found.push(Example { line, words });
                } else if words[0] == "broker" {
                    return Err(at(OLD_NAME));
                } else if end.is_some() {
                    return Err(at("not a broker command"));
                }
            }
            Some(false) => {}
            None => {
                for code in text.split('`').skip(1).step_by(2) {
                    if code.starts_with("forge-broker ") {
                        let words = words(code).ok_or_else(|| at("not one plain command"))?;
                        found.push(Example { line, words });
                    } else if code.starts_with("broker ") {
                        return Err(at(OLD_NAME));
                    }
                }
                if !text.matches('`').count().is_multiple_of(2) {
                    return Err(at("code that goes on to the next line"));
                }
            }
        }
    }
    if fence.is_some() || heredoc.is_some() {
        return Err("a block without its end".to_owned());
    }
    if found.is_empty() {
        return Err("no commands".to_owned());
    }
    Ok(found)
}

/// Splits a command line that holds nothing for the shell to change but plain quotes.
fn words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    for (quoted, part) in line
        .split('\'')
        .enumerate()
        .map(|(n, part)| (n % 2 == 1, part))
    {
        if quoted {
            words.push(part.to_owned());
        } else if part.contains(['"', '\\', '$', '`', ';', '|', '&', '<', '>', '*', '(']) {
            return None;
        } else {
            words.extend(part.split_whitespace().map(str::to_owned));
        }
    }
    (line.matches('\'').count().is_multiple_of(2) && !words.is_empty()).then_some(words)
}

fn is_command(words: &[String]) -> Result<(), String> {
    match parse(words.iter().map(Into::into).collect(), &Build::current()) {
        Ok(_) | Err(Unparsed::Printed(_)) => Ok(()),
        Err(Unparsed::Usage(failure)) => Err(failure.to_string()),
    }
}

#[test]
fn documented_commands_parse() {
    let mut covered = BTreeSet::new();
    for (name, document) in DOCUMENTS {
        for Example { line, words } in examples(document).expect(name) {
            if is_removed(&words) {
                assert!(
                    is_command(&words).is_err(),
                    "{name}:{line}: still a command"
                );
                continue;
            }
            is_command(&words).unwrap_or_else(|wrong| panic!("{name}:{line}: {wrong}"));
            covered.insert(words[1].clone());
        }
    }
    for command in Cli::command().get_subcommands() {
        assert!(
            covered.contains(command.get_name()),
            "{}",
            command.get_name()
        );
    }
}

#[test]
fn the_daemon_and_contract_commands_are_documented() {
    let documented = examples(DOCUMENTS[2].1).unwrap();
    for group in ["daemon", "contract"] {
        for command in Cli::command()
            .find_subcommand(group)
            .unwrap()
            .get_subcommands()
        {
            assert!(
                documented.iter().any(|example| example
                    .words
                    .get(1..3)
                    .is_some_and(|words| words == [group, command.get_name()])),
                "{group} {}",
                command.get_name()
            );
        }
    }
}

#[test]
fn commands_are_found_and_a_document_that_hides_some_is_refused() {
    let found = examples(
        "Run `forge-broker inbox`, or `forge-broker read c4`.\n```sh\nforge-broker send a --request <<'EOF'\n\
         broker nonsense\nEOF\nforgeup stop broker\nforge-broker send 'two words'\n```\n\
         ```text\nforge-broker nonsense\n```\n",
    )
    .unwrap();
    let found: Vec<(usize, String)> = found
        .into_iter()
        .map(|example| (example.line, example.words.join("+")))
        .collect();
    assert_eq!(
        found,
        [
            (1, "forge-broker+inbox".to_owned()),
            (1, "forge-broker+read+c4".to_owned()),
            (3, "forge-broker+send+a+--request".to_owned()),
            (7, "forge-broker+send+two words".to_owned()),
        ]
    );
    for document in [
        "none",
        "Run `forge-broker inbox`, not `broker inbox`.\n",
        "```sh\nforge-broker inbox\nbroker inbox\n```\n",
        "```sh\nforge-broker inbox\n",
        "```sh\nforge-broker send a <<'EOF'\n```\n",
        "```sh\nforge-broker send a <<EOF\nEOF\n```\n",
        "```sh\ntrue && forge-broker inbox\n```\n",
        "```sh\nforge-broker send 'unclosed\n```\n",
        "Run `forge-broker\ninbox`, or `forge-broker inbox`.\n",
    ] {
        assert!(examples(document).is_err(), "{document}");
    }
    let nonsense = ["forge-broker", "nonsense"].map(str::to_owned);
    assert!(is_command(&nonsense).is_err());
    assert!(is_command(&["forge-broker", "send", "--help"].map(str::to_owned)).is_ok());
}
