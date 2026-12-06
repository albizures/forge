//! Every command in the skill and the Operator's document is one that this broker has. They are
//! parsed and never run.
use super::{Cli, Unparsed, parse};
use crate::build::Build;
use clap::CommandFactory;
use std::collections::BTreeSet;

const DOCUMENTS: [(&str, &str); 3] = [
    (
        "skills/broker/SKILL.md",
        include_str!("../../../../skills/broker/SKILL.md"),
    ),
    (
        "skills/broker/SPAWN.md",
        include_str!("../../../../skills/broker/SPAWN.md"),
    ),
    ("docs/broker.md", include_str!("../../../../docs/broker.md")),
];

/// A command as a document has it.
#[derive(Debug, Eq, PartialEq)]
struct Example {
    line: usize,
    words: Vec<String>,
}

/// Finds the commands of a document: the lines of its `sh` blocks, and code in its text that
/// begins with the broker.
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
                if words[0] == "broker" {
                    found.push(Example { line, words });
                } else if end.is_some() {
                    return Err(at("not a broker command"));
                }
            }
            Some(false) => {}
            None => {
                for code in text.split('`').skip(1).step_by(2) {
                    if code.starts_with("broker ") {
                        let words = words(code).ok_or_else(|| at("not one plain command"))?;
                        found.push(Example { line, words });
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
            is_command(&words).unwrap_or_else(|wrong| panic!("{name}:{line}: {wrong}"));
            covered.insert(words[1].clone());
        }
    }
    // The Tool Contract's commands are forgeup's, and docs/tool-contract.md describes them.
    for command in Cli::command()
        .get_subcommands()
        .filter(|command| command.get_name() != "contract")
    {
        assert!(
            covered.contains(command.get_name()),
            "{}",
            command.get_name()
        );
    }
}

#[test]
fn the_daemon_commands_are_documented() {
    let documented = examples(DOCUMENTS[2].1).unwrap();
    for command in Cli::command()
        .find_subcommand("daemon")
        .unwrap()
        .get_subcommands()
    {
        assert!(
            documented
                .iter()
                .any(|example| example.words[1..] == ["daemon", command.get_name()]),
            "{}",
            command.get_name()
        );
    }
}

#[test]
fn commands_are_found_and_a_document_that_hides_some_is_refused() {
    let found = examples(
        "Run `broker inbox`, or `broker read c4`.\n```sh\nbroker send a --request <<'EOF'\n\
         broker nonsense\nEOF\nsystemctl --user stop broker\nbroker send 'two words'\n```\n\
         ```text\nbroker nonsense\n```\n",
    )
    .unwrap();
    let found: Vec<(usize, String)> = found
        .into_iter()
        .map(|example| (example.line, example.words.join("+")))
        .collect();
    assert_eq!(
        found,
        [
            (1, "broker+inbox".to_owned()),
            (1, "broker+read+c4".to_owned()),
            (3, "broker+send+a+--request".to_owned()),
            (7, "broker+send+two words".to_owned()),
        ]
    );
    for document in [
        "none",
        "```sh\nbroker inbox\n",
        "```sh\nbroker send a <<'EOF'\n```\n",
        "```sh\nbroker send a <<EOF\nEOF\n```\n",
        "```sh\ntrue && broker inbox\n```\n",
        "```sh\nbroker send 'unclosed\n```\n",
        "Run `broker\ninbox`, or `broker inbox`.\n",
    ] {
        assert!(examples(document).is_err(), "{document}");
    }
    let nonsense = ["broker", "nonsense"].map(str::to_owned);
    assert!(is_command(&nonsense).is_err());
    assert!(is_command(&["broker", "spawn", "--help"].map(str::to_owned)).is_ok());
}
