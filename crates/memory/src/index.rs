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

/// A line of the text, and the current Memory in scope that it shows.
struct Line {
    memory: Memory,
    /// Its place among the requested Projects, or none when it applies everywhere.
    group: Option<usize>,
    text: String,
}

/// Everything in scope, from which the text takes as much as fits.
struct InScope<'a> {
    requested: &'a Requested,
    /// The most recently written or confirmed first.
    lines: Vec<Line>,
    candidates: usize,
    stale: usize,
}

impl Index {
    /// The Index of what applies everywhere and of these Projects. `memories` are all there are,
    /// the most recently written or confirmed first.
    pub(crate) fn new(memories: Vec<Memory>, requested: &Requested, now: i64) -> Self {
        let mut scope = InScope::of(memories, requested, now);
        // As many as may fit by their lines alone, then fewer until the whole text does. One more
        // Memory may shorten the footer, so this goes down from the most. With none left it fits.
        let mut length = 0;
        let mut kept = scope
            .lines
            .iter()
            .take_while(|line| {
                length += line.text.chars().count();
                length <= LONGEST
            })
            .count();
        let mut text = scope.text(kept);
        while kept > 0 && text.chars().count() > LONGEST {
            kept -= 1;
            text = scope.text(kept);
        }
        let omitted = scope.lines.len() - kept;
        scope.lines.truncate(kept);
        scope.lines.sort_by_key(|line| line.group);
        Self {
            text,
            shown: scope.lines.into_iter().map(|line| line.memory).collect(),
            omitted,
            candidates: scope.candidates,
            stale: scope.stale,
        }
    }
}

impl<'a> InScope<'a> {
    fn of(memories: Vec<Memory>, requested: &'a Requested, now: i64) -> Self {
        let projects = &requested.registered;
        let (mut candidates, mut stale) = (0, 0);
        let mut lines = Vec::new();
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
            lines.push(Line {
                text: line(&memory, group.map(|group| &projects[group]), now),
                memory,
                group,
            });
        }
        Self {
            requested,
            lines,
            candidates,
            stale,
        }
    }

    /// The whole text when it shows only the first so many Memories.
    fn text(&self, kept: usize) -> String {
        let (shown, left_out) = self.lines.split_at(kept);
        self.groups(shown) + &self.footer(left_out)
    }

    /// Everything above the footer.
    fn groups(&self, shown: &[Line]) -> String {
        if self.lines.is_empty() {
            return format!("{HEADING}No current Memories.\n");
        }
        let mut text = format!("{HEADING}{INTRODUCTION}");
        let mut shown: Vec<&Line> = shown.iter().collect();
        // Stable, so that each group keeps the order. What applies everywhere comes first.
        shown.sort_by_key(|line| line.group);
        for group in shown.chunk_by(|one, next| one.group == next.group) {
            let heading = match group[0].group {
                None => "Everywhere",
                Some(group) => self.requested.registered[group].as_str(),
            };
            let _ = writeln!(text, "\n## {heading}");
            text.extend(group.iter().map(|line| line.text.as_str()));
        }
        text
    }

    /// The footer after an empty line, or nothing when it has nothing to say.
    fn footer(&self, left_out: &[Line]) -> String {
        let unregistered = &self.requested.unregistered;
        let mut review = Vec::new();
        match self.candidates {
            0 => {}
            1 => review.push("1 Promotion Candidate".to_owned()),
            _ => review.push(format!("{} Promotion Candidates", self.candidates)),
        }
        if self.stale > 0 {
            review.push(format!("{} Stale", self.stale));
        }
        let mut counts = Vec::new();
        if !review.is_empty() {
            counts.push(format!("To review: {}.", review.join(", ")));
        }
        if let Some((first, others)) = left_out.split_first() {
            let one_group = others.iter().all(|line| line.group == first.group);
            let filter = match first.group {
                _ if !one_group => String::new(),
                None => " --no-projects".to_owned(),
                Some(group) => format!(" --project {}", self.requested.registered[group]),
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
