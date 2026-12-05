//! The one wording of a refusal that names daemons to stop first: "forge-a is running in
//! Profile p; stop it first: <command>", plural for several, running ones before enabled ones.

use crate::service::InstanceState;

/// Why an instance keeps a command from going ahead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Live {
    Running,
    Enabled,
}

impl Live {
    /// Running (or restarting) first, else enabled; `None` for a stopped, disabled instance.
    pub(crate) fn of(state: &InstanceState) -> Option<Self> {
        if state.state.is_running() {
            Some(Self::Running)
        } else if state.enabled {
            Some(Self::Enabled)
        } else {
            None
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Enabled => "enabled",
        }
    }
}

/// "`<names> is/are running and <names> is/are enabled <place>; stop it/them first: <command>`".
/// `live` names each program with why it counts; `place` is e.g. "in Profile p".
pub(crate) fn stop_first(live: &[(String, Live)], place: &str, command: &str) -> String {
    let clauses: Vec<String> = [Live::Running, Live::Enabled]
        .into_iter()
        .filter_map(|wanted| {
            let names: Vec<String> = live
                .iter()
                .filter(|(_, how)| *how == wanted)
                .map(|(name, _)| name.clone())
                .collect();
            let verb = if names.len() == 1 { "is" } else { "are" };
            (!names.is_empty()).then(|| format!("{} {verb} {}", and_list(&names), wanted.word()))
        })
        .collect();
    let pronoun = if live.len() == 1 { "it" } else { "them" };
    format!(
        "{} {place}; stop {pronoun} first: {command}",
        clauses.join(" and ")
    )
}

/// "a", "a and b", "a, b and c".
pub(crate) fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}
