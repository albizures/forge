//! The skill that Forge ships, for agents that do not have it installed.
use super::{Caller, Stopped};

const SKILL: &str = include_str!("../../../../skills/forge-broker/SKILL.md");
const SPAWN: &str = include_str!("../../../../skills/forge-broker/SPAWN.md");

#[derive(clap::Args)]
pub(super) struct Args {
    /// A part that only some need; the rest if omitted
    topic: Option<Topic>,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Topic {
    /// Starting new agents
    Spawn,
}

pub(super) fn run(args: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let text = match args.topic {
        None => without_frontmatter(SKILL),
        Some(Topic::Spawn) => SPAWN,
    };
    caller.stdout.write_all(text.as_bytes())?;
    Ok(())
}

/// What follows the lines that say when to use a skill.
fn without_frontmatter(skill: &str) -> &str {
    skill
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(skill, |(_, text)| text.trim_start())
}
