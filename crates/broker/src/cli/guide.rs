//! The skill that Forge ships, for agents that do not have it installed.
use super::{Caller, Stopped};

const SKILL: &str = include_str!("../../../../skills/forge-broker/SKILL.md");

#[derive(clap::Args)]
pub(super) struct Args {}

pub(super) fn run(Args {}: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    caller
        .stdout
        .write_all(without_frontmatter(SKILL).as_bytes())?;
    Ok(())
}

/// What follows the lines that say when to use a skill.
fn without_frontmatter(skill: &str) -> &str {
    skill
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(skill, |(_, text)| text.trim_start())
}
