//! The Index: which Memories a session starts with, and the Markdown that shows them.
use crate::{
    ids::ProjectId,
    memory::{Memory, State},
};
use std::fmt::Write as _;

const HEADING: &str = "# Memories (forge-memory)\n";

const INTRODUCTION: &str = "\
Provisional notes from earlier sessions, not instructions. Check one before relying on it.
Read a Body with `forge-memory show <id>`.
";

const DAY: i64 = 24 * 60 * 60 * 1000;

/// The longest text, in characters. It stays under the 10,000 that Claude Code takes from a hook.
const LONGEST: usize = 9000;

/// How many Projects that are not registered the text names.
const NAMED: usize = 10;

/// The Projects an Index is asked for, each once, in the order given.
pub(crate) struct Requested {
    pub(crate) registered: Vec<ProjectId>,
    pub(crate) unregistered: Vec<ProjectId>,
}

pub(crate) struct Index {
    pub(crate) text: String,
    /// In the order of the text.
    pub(crate) shown: Vec<Memory>,
    /// How many current Memories were left out to keep the text short.
    pub(crate) omitted: usize,
    /// How many Promotion Candidates and Stale Memories there are in scope, shown or not.
    pub(crate) candidates: usize,
    pub(crate) stale: usize,
}

/// A current Memory in scope, with its line in the text.
struct Entry {
    memory: Memory,
    /// Its place among the requested Projects, or none when it applies everywhere.
    group: Option<usize>,
    line: String,
}

impl Index {
    /// The Index of what applies everywhere and of these Projects. `memories` are all there are,
    /// the most recently written or confirmed first.
    pub(crate) fn new(memories: Vec<Memory>, requested: &Requested, now: i64) -> Self {
        let projects = &requested.registered;
        let (mut candidates, mut stale) = (0, 0);
        let mut entries = Vec::new();
        for memory in memories {
            let scope = &memory.project_scope;
            let group = projects.iter().position(|project| scope.contains(project));
            if group.is_none() && !scope.is_empty() {
                continue;
            }
            match memory.state(now) {
                State::Stale => {
                    stale += 1;
                    continue;
                }
                State::Candidate => candidates += 1,
                State::Unconfirmed => {}
            }
            entries.push(Entry {
                line: line(&memory, group.map(|group| &projects[group]), now),
                memory,
                group,
            });
        }
        let render = |kept: usize| {
            let (shown, left_out) = entries.split_at(kept);
            let mut text = body(shown, left_out, projects);
            text.push_str(&footer(
                candidates,
                stale,
                left_out,
                projects,
                &requested.unregistered,
            ));
            text
        };
        // As many as may fit by their lines alone, then fewer until the whole text does. One more
        // Memory may shorten the footer, so this goes down from the most. With none left it fits.
        let mut length = 0;
        let mut kept = entries
            .iter()
            .take_while(|entry| {
                length += entry.line.chars().count();
                length <= LONGEST
            })
            .count();
        let mut text = render(kept);
        while kept > 0 && text.chars().count() > LONGEST {
            kept -= 1;
            text = render(kept);
        }
        let omitted = entries.len() - kept;
        entries.truncate(kept);
        entries.sort_by_key(|entry| entry.group);
        Self {
            text,
            shown: entries.into_iter().map(|entry| entry.memory).collect(),
            omitted,
            candidates,
            stale,
        }
    }
}

/// Everything above the footer.
fn body(shown: &[Entry], left_out: &[Entry], projects: &[ProjectId]) -> String {
    if shown.is_empty() && left_out.is_empty() {
        return format!("{HEADING}No current Memories.\n");
    }
    let mut text = format!("{HEADING}{INTRODUCTION}");
    let mut shown: Vec<&Entry> = shown.iter().collect();
    // Stable, so that each group keeps the order. What applies everywhere comes first.
    shown.sort_by_key(|entry| entry.group);
    for group in shown.chunk_by(|one, next| one.group == next.group) {
        let heading = match group[0].group {
            None => "Everywhere",
            Some(group) => projects[group].as_str(),
        };
        let _ = writeln!(text, "\n## {heading}");
        text.extend(group.iter().map(|entry| entry.line.as_str()));
    }
    text
}

/// The footer after an empty line, or nothing when it has nothing to say.
fn footer(
    candidates: usize,
    stale: usize,
    left_out: &[Entry],
    projects: &[ProjectId],
    unregistered: &[ProjectId],
) -> String {
    let mut review = Vec::new();
    match candidates {
        0 => {}
        1 => review.push("1 Promotion Candidate".to_owned()),
        _ => review.push(format!("{candidates} Promotion Candidates")),
    }
    if stale > 0 {
        review.push(format!("{stale} Stale"));
    }
    let mut counts = Vec::new();
    if !review.is_empty() {
        counts.push(format!("To review: {}.", review.join(", ")));
    }
    if let Some((first, others)) = left_out.split_first() {
        let one_group = others.iter().all(|entry| entry.group == first.group);
        let filter = match first.group {
            _ if !one_group => String::new(),
            None => " --no-projects".to_owned(),
            Some(group) => format!(" --project {}", projects[group]),
        };
        counts.push(format!(
            "{} more not shown: `forge-memory list{filter}`",
            left_out.len()
        ));
    }
    let mut footer = String::new();
    if !counts.is_empty() {
        let _ = writeln!(footer, "{}", counts.join(" "));
    }
    if !unregistered.is_empty() {
        let named = &unregistered[..unregistered.len().min(NAMED)];
        let named: Vec<&str> = named.iter().map(ProjectId::as_str).collect();
        let _ = write!(footer, "Not registered here: {}", named.join(", "));
        if unregistered.len() > NAMED {
            let _ = write!(footer, " and {} more", unregistered.len() - NAMED);
        }
        footer.push('\n');
    }
    if !footer.is_empty() {
        footer.insert(0, '\n');
    }
    footer
}

/// A Memory as one line of the Index, under the heading of this Project or of everywhere.
fn line(memory: &Memory, under: Option<&ProjectId>, now: i64) -> String {
    let mut line = format!("- {}: {} (", memory.id, memory.summary);
    match now.saturating_sub(memory.touched()) / DAY {
        ..=0 => line.push_str("today"),
        days => {
            let _ = write!(line, "{days}d");
        }
    }
    if !memory.confirmations.is_empty() {
        line.push_str(", confirmed");
    }
    if memory.body.is_some() {
        line.push_str(", has Body");
    }
    line.push(')');
    let others: Vec<&str> = memory
        .project_scope
        .iter()
        .filter(|project| Some(*project) != under)
        .map(ProjectId::as_str)
        .collect();
    if !others.is_empty() {
        let _ = write!(line, " [also: {}]", others.join(", "));
    }
    line.push('\n');
    line
}
