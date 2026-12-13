//! Adding Memories, and showing, listing, editing, confirming and removing them.
use super::{Caller, Stopped};
use crate::{
    clock,
    failure::Failure,
    ids::ProjectId,
    memory::{Body, State},
    paths::printable,
    wire::memory::{
        AddMemory, BodyEdit, ConfirmMemory, EditMemory, ListMemories, ListedMemory, Memory,
        RemoveMemory, ScopeFilter, ShowMemories,
    },
};
use serde_json::json;
use std::{ffi::OsString, fmt::Write as _, os::unix::ffi::OsStringExt};

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("scope").required(true).args(["project", "no_projects"])))]
pub(super) struct AddArgs {
    /// The fact, on one line of at most 200 characters
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    summary: String,
    /// Detail in Markdown, at most 4,096 bytes; `-` reads it from standard input
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    body: Option<OsString>,
    /// A Project it applies to. Repeat it for several
    #[arg(long, value_name = "ID")]
    project: Vec<String>,
    /// It applies everywhere
    #[arg(long)]
    no_projects: bool,
    /// Who writes it, at most 100 characters
    #[arg(long, value_name = "TEXT")]
    author: Option<String>,
}

#[derive(clap::Args)]
pub(super) struct ShowArgs {
    /// The Memory Identifiers
    #[arg(required = true, value_name = "ID")]
    ids: Vec<i64>,
}

#[derive(clap::Args)]
pub(super) struct ListArgs {
    /// Only those whose Project Scope names this Project, not those that apply everywhere
    #[arg(long, value_name = "ID")]
    project: Option<String>,
    /// Only those that apply everywhere
    #[arg(long, conflicts_with = "project")]
    no_projects: bool,
    /// Only those in this state
    #[arg(long)]
    state: Option<State>,
    /// Only those whose Summary or Body holds this text, in any case
    #[arg(long, allow_hyphen_values = true)]
    text: Option<String>,
}

#[derive(clap::Args)]
#[command(
    group(clap::ArgGroup::new("change").required(true).multiple(true)
        .args(["summary", "body", "no_body", "project", "no_projects"])),
    group(clap::ArgGroup::new("new_text").multiple(true).args(["summary", "body", "no_body"])),
)]
pub(super) struct EditArgs {
    /// The Memory Identifier
    id: i64,
    /// The new fact, on one line of at most 200 characters
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    summary: Option<String>,
    /// The new detail in Markdown, at most 4,096 bytes; `-` reads it from standard input
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    body: Option<OsString>,
    /// Remove the Body
    #[arg(long, conflicts_with = "body")]
    no_body: bool,
    /// A Project it applies to from now on, instead of all those it named. Repeat it for several
    #[arg(long, value_name = "ID")]
    project: Vec<String>,
    /// It applies everywhere from now on
    #[arg(long, conflicts_with = "project")]
    no_projects: bool,
    /// Who writes the new text, at most 100 characters. Without it, the new text has no author
    #[arg(long, value_name = "TEXT", requires = "new_text")]
    author: Option<String>,
}

#[derive(clap::Args)]
pub(super) struct ConfirmArgs {
    /// The Memory Identifier
    id: i64,
    /// Who confirms it, at most 100 characters
    #[arg(long, value_name = "TEXT")]
    author: Option<String>,
}

#[derive(clap::Args)]
pub(super) struct RemoveArgs {
    /// The Memory Identifier
    id: i64,
}

pub(super) fn add(args: AddArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let body = body(args.body, caller)?;
    let memory = caller.client()?.call(&AddMemory {
        summary: args.summary,
        body: body.map(Body::into_string),
        project_scope: args.project,
        author: args.author,
    })?;
    caller.show(&json!({"memory": memory}), || {
        format!(
            "added Memory {}: {}\n",
            memory.described.id, memory.described.summary
        )
    })
}

/// A Body as it was given, or standard input for `-`. It is checked here as well as in the daemon,
/// because only text can be sent, and no more of it than the daemon takes.
fn body(given: Option<OsString>, caller: &mut Caller<'_>) -> Result<Option<Body>, Failure> {
    let bytes = match given {
        None => return Ok(None),
        Some(text) if text == "-" => {
            let mut bytes = Vec::new();
            caller.stdin.read_to_end(&mut bytes).map_err(|error| {
                Failure::refused(format!("standard input cannot be read ({error})."))
            })?;
            bytes
        }
        Some(text) => text.into_vec(),
    };
    Body::parse(bytes)
}

pub(super) fn show(args: ShowArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let memories = caller.client()?.call(&ShowMemories { ids: args.ids })?;
    caller.show(&json!({"memories": memories}), || {
        memories.iter().map(whole).collect()
    })
}

pub(super) fn list(args: ListArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let scope = match args.project {
        Some(id) => Some(ScopeFilter::Project(id)),
        None => args.no_projects.then_some(ScopeFilter::Everywhere),
    };
    let request = ListMemories {
        scope,
        state: args.state,
        text: args.text,
    };
    let filtered = request.scope.is_some() || request.state.is_some() || request.text.is_some();
    let memories = caller.client()?.call(&request)?;
    caller.show(&json!({"memories": memories}), || {
        if !memories.is_empty() {
            table(&memories)
        } else if filtered {
            "no Memories match.\n".to_owned()
        } else {
            "no Memories are kept. Add one with forge-memory add.\n".to_owned()
        }
    })
}

/// Lines up Memories in columns under their headings. Summaries, the longest, come last.
fn table(memories: &[ListedMemory]) -> String {
    let headings = ["ID", "STATE", "BODY", "PROJECTS", "SUMMARY"].map(str::to_owned);
    let mut rows = vec![headings];
    rows.extend(memories.iter().map(|memory| {
        let described = &memory.described;
        [
            described.id.to_string(),
            described.state.text().to_owned(),
            if memory.has_body { "yes" } else { "no" }.to_owned(),
            scope(&described.project_scope),
            described.summary.clone(),
        ]
    }));
    // Every cell but the Summary is ASCII.
    let [id, state, body, projects] =
        [0, 1, 2, 3].map(|column| rows.iter().map(|row| row[column].len()).max().unwrap_or(0));
    let mut shown = String::new();
    for row in &rows {
        let _ = writeln!(
            shown,
            "{:id$}  {:state$}  {:body$}  {:projects$}  {}",
            row[0], row[1], row[2], row[3], row[4]
        );
    }
    shown
}

pub(super) fn edit(args: EditArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let body = if args.no_body || args.body.is_some() {
        // A blank one is no Body either.
        body(args.body, caller)?.map_or(BodyEdit::Remove, |body| {
            BodyEdit::Replace(body.into_string())
        })
    } else {
        BodyEdit::Keep
    };
    let edited = caller.client()?.call(&EditMemory {
        id: args.id,
        summary: args.summary,
        body,
        project_scope: (args.no_projects || !args.project.is_empty()).then_some(args.project),
        author: args.author,
    })?;
    caller.show(&edited, || {
        let previous = whole(&edited.previous);
        if edited.changed {
            format!("edited Memory {}. It was:\n{previous}", args.id)
        } else {
            format!("nothing changed in Memory {}. It is:\n{previous}", args.id)
        }
    })
}

pub(super) fn confirm(args: ConfirmArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let memory = caller.client()?.call(&ConfirmMemory {
        id: args.id,
        author: args.author,
    })?;
    caller.show(&json!({"memory": memory}), || {
        format!(
            "confirmed Memory {}: {}\n",
            memory.described.id, memory.described.summary
        )
    })
}

pub(super) fn remove(args: &RemoveArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let removed = caller.client()?.call(&RemoveMemory { id: args.id })?;
    caller.show(&json!({"removed": removed}), || {
        format!("removed Memory {}. It was:\n{}", args.id, whole(&removed))
    })
}

/// A complete Memory as text. Every line of its Body is indented, so that none can imitate
/// another Memory.
fn whole(memory: &Memory) -> String {
    let Memory { described, body } = memory;
    let mut text = format!(
        "--- Memory {}  {}\nsummary: {}\nprojects: {}\n",
        described.id,
        described.state.text(),
        described.summary,
        scope(&described.project_scope)
    );
    if let Some(author) = &described.author {
        let _ = writeln!(text, "author: {author}");
    }
    let _ = writeln!(text, "created: {}", clock::shown(described.created));
    let _ = writeln!(text, "written: {}", clock::shown(described.written));
    for confirmation in &described.confirmations {
        let _ = write!(text, "confirmed: {}", clock::shown(confirmation.at));
        if let Some(author) = &confirmation.author {
            let _ = write!(text, " by {author}");
        }
        text.push('\n');
    }
    if let Some(body) = body {
        text.push_str("body:\n");
        for line in body.lines() {
            // Escapes what could move back over the indentation.
            let parts: Vec<String> = line.split('\t').map(printable).collect();
            let _ = writeln!(text, "  {}", parts.join("\t"));
        }
    }
    text
}

/// A Project Scope as text. No Project Id has parentheses.
fn scope(projects: &[ProjectId]) -> String {
    if projects.is_empty() {
        return "(everywhere)".to_owned();
    }
    let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
    ids.join(", ")
}
