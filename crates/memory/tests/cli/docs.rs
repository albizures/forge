//! The user guide against the built CLI: every `forge-memory` command the README shows, in a shell
//! block or in running text, is one the CLI takes, with flags it has.
use crate::support::World;
use serde_json::Value;
use std::path::Path;

const README: &str = include_str!("../../README.md");

/// The README's blocks of this language, each as one text.
fn blocks(language: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut open: Option<(bool, String)> = None;
    for line in README.lines() {
        if let Some(fence) = line.trim().strip_prefix("```") {
            match open.take() {
                Some((true, block)) => blocks.push(block),
                Some((false, _)) => {}
                None => open = Some((fence == language, String::new())),
            }
        } else if let Some((_, block)) = &mut open {
            block.push_str(line);
            block.push('\n');
        }
    }
    assert!(open.is_none(), "a block without its end");
    blocks
}

/// The `forge-memory` command lines of the README: each line of a `sh` block that starts with the
/// program's name, without its heredoc, and each such span of code in running text.
fn commands() -> Vec<String> {
    let mut commands = Vec::new();
    for block in blocks("sh") {
        let mut heredoc: Option<String> = None;
        for line in block.lines().map(str::trim) {
            if let Some(end) = &heredoc {
                if line == end {
                    heredoc = None;
                }
                continue;
            }
            let command = match line.split_once(" <<") {
                Some((command, end)) => {
                    heredoc = Some(end.trim_matches('\'').to_owned());
                    command
                }
                None => line,
            };
            if command.starts_with("forge-memory ") {
                commands.push(command.to_owned());
            }
        }
    }
    let mut in_block = false;
    for line in README.lines() {
        if line.trim().starts_with("```") {
            in_block = !in_block;
        } else if !in_block {
            let spans = line.split('`').skip(1).step_by(2);
            commands.extend(
                spans
                    .filter(|span| span.starts_with("forge-memory "))
                    .map(str::to_owned),
            );
        }
    }
    commands
}

/// Splits a command line as a shell would, for the plain words and single quotes the README uses.
fn words(line: &str) -> Vec<String> {
    assert!(line.matches('\'').count().is_multiple_of(2), "{line}");
    let mut words = Vec::new();
    for (index, part) in line.split('\'').enumerate() {
        if index % 2 == 1 {
            words.push(part.to_owned());
        } else {
            words.extend(part.split_whitespace().map(str::to_owned));
        }
    }
    words
}

#[test]
fn the_readme_shows_commands() {
    let commands = commands();
    assert!(commands.len() > 20, "{commands:#?}");
    assert!(
        commands.iter().any(|command| command.ends_with("--body -")),
        "{commands:#?}"
    );
}

/// `--help` after the words makes the CLI parse every command and flag before them, and stop
/// before it would need a daemon. A `<placeholder>` stands for a value,
/// and `1` is both a Memory Identifier and a Project Id.
#[test]
fn every_command_in_the_readme_is_one_the_cli_takes() {
    let world = World::without_daemon();
    let person = world.person();
    let failed: Vec<String> = commands()
        .iter()
        .filter_map(|command| {
            let words = words(command);
            assert_eq!(words[0], "forge-memory", "{command}");
            let values = words[1..].iter().map(String::as_str);
            let mut args: Vec<&str> = values
                .map(|word| if word.starts_with('<') { "1" } else { word })
                .collect();
            args.push("--help");
            let ran = person.run(&args);
            (ran.code != 0).then(|| format!("{command}: {}", ran.stderr))
        })
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Someone copies the hook examples into an agent's configuration as they are. Both run the
/// script the skill ships, at session start.
#[test]
fn the_readme_shows_a_session_start_hook_for_each_agent() {
    let examples: Vec<Value> = blocks("json")
        .iter()
        .map(|block| serde_json::from_str(block).unwrap_or_else(|wrong| panic!("{wrong}: {block}")))
        .collect();
    let handlers: Vec<&Value> = examples
        .iter()
        .filter_map(|example| example.pointer("/hooks/SessionStart/0/hooks/0"))
        .collect();
    assert_eq!(handlers.len(), 2, "{examples:#?}");
    for handler in handlers {
        assert_eq!(handler["type"], "command");
        assert!(
            handler
                .to_string()
                .contains("skills/forge-memory/session-start.py"),
            "{handler}"
        );
    }
}

#[test]
fn the_readme_names_the_glossary_and_the_adrs_that_exist() {
    let crate_directory = Path::new(env!("CARGO_MANIFEST_DIR"));
    for link in [
        "CONTEXT.md",
        "docs/adr/0001-memories-are-provisional.md",
        "docs/adr/0002-root-sessions-load-the-source-repositorys-project.md",
        "../../docs/adr/0007-what-tools-may-share.md",
        "../../docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md",
        "../../docs/tool-contract.md",
    ] {
        assert!(README.contains(&format!("]({link})")), "{link}");
        assert!(crate_directory.join(link).is_file(), "{link}");
    }
}
