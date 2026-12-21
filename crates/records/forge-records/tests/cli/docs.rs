//! The user guide against the built CLI: every `forge-records` command the README shows, in a
//! shell block or in running text, is one the CLI takes, with flags it has; and its failure table
//! lists every failure word the code has, with its exit code.
use crate::support::World;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

const README: &str = include_str!("../../../README.md");

/// The `forge-records` command lines of the README: each line of a `sh` block, and each span of
/// code in running text, whose program is `forge-records`, called by name or by a path to it.
fn commands() -> Vec<Vec<String>> {
    let mut lines = Vec::new();
    let mut in_shell = false;
    for line in README.lines() {
        let trimmed = line.trim();
        if let Some(fence) = trimmed.strip_prefix("```") {
            in_shell = !in_shell && fence == "sh";
            continue;
        }
        if in_shell {
            lines.push(trimmed.to_owned());
            continue;
        }
        for (index, span) in line.split('`').enumerate() {
            if index % 2 == 1 {
                lines.push(span.to_owned());
            }
        }
    }
    lines
        .iter()
        .filter_map(|line| shlex::split(line))
        // Changed by "Registering and inspecting Schemes" (issue 15): `scheme show default@1 >
        // board.toml` is how a Scheme file starts, so a redirection or pipe ends the command.
        .map(|mut words| {
            if let Some(end) = words
                .iter()
                .position(|word| ["|", ">", ">>"].contains(&word.as_str()))
            {
                words.truncate(end);
            }
            words
        })
        .filter(|words| words.len() > 1 && words[0].rsplit('/').next() == Some("forge-records"))
        .collect()
}

#[test]
fn the_readme_shows_commands() {
    let commands = commands();
    assert!(commands.len() > 40, "{commands:#?}");
    for shown in [
        "project add life-engine",
        "checkout set 44",
        "daemon run --dir /tmp/records-scratch",
    ] {
        assert!(
            commands
                .iter()
                .any(|command| command[1..].join(" ") == shown),
            "{shown}: {commands:#?}"
        );
    }
}

/// `--help` after the words makes the CLI parse every command and flag before them, and stop
/// before it would need a daemon. `help` itself needs no daemon, so it runs as written.
#[test]
fn every_command_in_the_readme_is_one_the_cli_takes() {
    let world = World::without_daemon();
    let person = world.person();
    let failed: Vec<String> = commands()
        .iter()
        .filter_map(|words| {
            let mut args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
            if args.first() != Some(&"help") {
                args.push("--help");
            }
            let ran = person.run(&args);
            (ran.code != 0).then(|| format!("{}: {}", words.join(" "), ran.stderr))
        })
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_readme_names_the_glossary_and_adrs_that_exist() {
    let crate_directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for link in [
        "CONTEXT.md",
        "docs/adr/0015-one-local-daemon-over-an-owner-only-unix-socket.md",
        "docs/adr/0016-workspaces-are-ids-and-projects-have-no-folders.md",
        "docs/adr/0017-one-board-per-profile.md",
        "../../docs/adr/0007-what-tools-may-share.md",
        "../../docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md",
        "../../docs/tool-contract.md",
    ] {
        assert!(README.contains(&format!("]({link})")), "{link}");
        assert!(crate_directory.join(link).is_file(), "{link}");
    }
}

/// The store's refusals send the Operator to this heading by name.
#[test]
fn the_readme_has_the_restore_section_refusals_name() {
    assert!(README.lines().any(|line| line == "## Restore a backup"));
}

/// The failure table's rows: each word with its exit code.
fn table() -> BTreeMap<String, u8> {
    README
        .lines()
        .filter_map(|line| {
            let mut cells = line.strip_prefix("| `")?.splitn(2, "` | ");
            let word = cells.next()?;
            let exit = cells.next()?.split(' ').next()?.parse().ok()?;
            Some((word.to_owned(), exit))
        })
        .collect()
}

/// Every `.rs` file of the records crates' `src`, without its test module.
fn sources() -> Vec<String> {
    fn walk(directory: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && path.file_name().is_some_and(|name| name != "tests.rs")
            {
                found.push(path);
            }
        }
    }
    let records = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for part in ["app", "store", "rpc", "server", "cli", "forge-records"] {
        walk(&records.join(part).join("src"), &mut files);
    }
    files
        .iter()
        .map(|file| {
            let text = std::fs::read_to_string(file).unwrap();
            // Every test module in these crates is `#[cfg(test)] mod tests`.
            text.split("#[cfg(test)]").next().unwrap().to_owned()
        })
        .collect()
}

/// The words the code fails with: the first argument of every call that makes a failure, a
/// string or a `const` holding one.
fn words_in_the_code() -> BTreeSet<String> {
    let sources = sources();
    let mut constants = BTreeMap::new();
    for source in &sources {
        for line in source.lines() {
            if let Some((name, value)) = line
                .split_once("const ")
                .and_then(|(_, rest)| rest.split_once(": &str = \""))
                && let Some((value, _)) = value.split_once('"')
            {
                constants.insert(name.to_owned(), value.to_owned());
            }
        }
    }
    let mut words = BTreeSet::new();
    for source in &sources {
        for call in [
            "RegistrationError::new(",
            "Failure::refused(",
            "Failure::new(",
            "Self::new(",
        ] {
            for (_, after) in source
                .match_indices(call)
                .map(|(at, _)| source.split_at(at))
            {
                let argument = after[call.len()..].trim_start();
                if let Some(literal) = argument.strip_prefix('"') {
                    words.insert(literal.split('"').next().unwrap().to_owned());
                } else {
                    let name: String = argument
                        .chars()
                        .take_while(|character| character.is_ascii_uppercase() || *character == '_')
                        .collect();
                    if let Some(word) = constants.get(&name) {
                        words.insert(word.clone());
                    }
                }
            }
        }
    }
    words.extend(
        forge_records_server::REFUSED
            .iter()
            .chain([&forge_records_server::MIGRATION_FAILED])
            .map(|word| (*word).to_owned()),
    );
    words
}

/// Skills test for the words, so the user guide lists every one the code has, and no other.
#[test]
fn the_readme_lists_every_failure_word_and_no_other() {
    let listed: BTreeSet<String> = table().into_keys().collect();
    let used = words_in_the_code();
    assert!(used.len() > 50, "{used:#?}");
    let missing: Vec<_> = used.difference(&listed).collect();
    let stale: Vec<_> = listed.difference(&used).collect();
    assert!(missing.is_empty(), "not in the README: {missing:#?}");
    assert!(stale.is_empty(), "in the README only: {stale:#?}");
}

/// Exit 8 is for the stores no restart can fix, the CLI's own words have theirs, and every
/// other word is a refusal.
#[test]
fn the_readme_gives_each_failure_word_its_exit_code() {
    let needs_operator: BTreeSet<&str> = forge_records_server::REFUSED
        .into_iter()
        .chain([forge_records_server::MIGRATION_FAILED])
        .collect();
    let own = BTreeMap::from([
        ("usage", 2),
        ("daemon-unavailable", 6),
        ("version-mismatch", 6),
        ("unsupported", 6),
        ("unknown", 7),
    ]);
    for (word, exit) in table() {
        let expected = if needs_operator.contains(word.as_str()) {
            8
        } else {
            own.get(word.as_str()).copied().unwrap_or(1)
        };
        assert_eq!(exit, expected, "{word}");
    }
}
