//! The user guide against the built CLI: every `forge-workspaces` command the README shows, in a
//! shell block or in running text, is one the CLI takes, with flags it has.
use crate::support::World;

const README: &str = include_str!("../../README.md");

/// The `forge-workspaces` command lines of the README: each line of a `sh` block, and each span of
/// code in running text, that starts with the program's name.
fn commands() -> Vec<String> {
    let mut commands = Vec::new();
    let mut in_shell = false;
    for line in README.lines() {
        let trimmed = line.trim();
        if let Some(fence) = trimmed.strip_prefix("```") {
            in_shell = !in_shell && fence == "sh";
            continue;
        }
        if in_shell {
            if trimmed.starts_with("forge-workspaces ") {
                commands.push(trimmed.to_owned());
            }
            continue;
        }
        for (index, span) in line.split('`').enumerate() {
            if index % 2 == 1 && span.starts_with("forge-workspaces ") {
                commands.push(span.to_owned());
            }
        }
    }
    commands
}

/// Splits a command line as a shell would, for the plain words and single or double quotes the
/// README uses.
fn words(line: &str) -> Vec<String> {
    let (mut words, mut word, mut quote, mut started) = (Vec::new(), String::new(), None, false);
    for character in line.chars() {
        match (quote, character) {
            (None, '\'' | '"') => (quote, started) = (Some(character), true),
            (Some(open), _) if character == open => quote = None,
            (None, ' ') => {
                if started {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            _ => {
                word.push(character);
                started = true;
            }
        }
    }
    assert!(quote.is_none(), "an unclosed quote in {line:?}");
    if started {
        words.push(word);
    }
    words
}

#[test]
fn the_readme_shows_commands() {
    let commands = commands();
    assert!(commands.len() > 30, "{commands:#?}");
    assert!(
        commands
            .iter()
            .any(|command| command.contains("--setup-hook 'pnpm install --frozen-lockfile'")),
        "{commands:#?}"
    );
}

/// `--help` after the words makes the CLI parse every command and flag before them, and stop
/// before it would need a daemon. A `<placeholder>` stands for a value.
#[test]
fn every_command_in_the_readme_is_one_the_cli_takes() {
    let world = World::without_daemon();
    let person = world.person();
    let failed: Vec<String> = commands()
        .iter()
        .filter_map(|command| {
            let words = words(command);
            assert_eq!(words[0], "forge-workspaces", "{command}");
            let mut args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
            args.push("--help");
            let ran = person.run(&args);
            (ran.code != 0).then(|| format!("{command}: {}", ran.stderr))
        })
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_readme_names_the_glossary_and_the_adrs_that_exist() {
    let crate_directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for link in [
        "CONTEXT.md",
        "docs/adr/0001-setup-hooks-run-in-the-caller.md",
        "../../docs/adr/0007-what-tools-may-share.md",
        "../../docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md",
        "../../docs/tool-contract.md",
    ] {
        assert!(README.contains(&format!("]({link})")), "{link}");
        assert!(crate_directory.join(link).is_file(), "{link}");
    }
}

/// Names that went when a Project became one id. Only the upgrade instructions still give them.
#[test]
fn the_readme_names_nothing_that_is_gone() {
    let guide = README.split("## Upgrade").next().unwrap();
    for gone in [
        "selector-conflict",
        "Project Reference",
        "\"factory/forge\"",
        "FORGE_WORKSPACES_SLUG",
        "\"slug\"",
        "\"reference\"",
    ] {
        assert!(!guide.contains(gone), "{gone}");
    }
}
