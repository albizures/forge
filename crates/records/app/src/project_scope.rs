//! Changing a Record's Project Scope after it opens, one Project at a time. Pure: the store reads
//! the Record and those it relies on in its IMMEDIATE transaction, asks [`decide_addition`] or
//! [`decide_removal`], and writes the change with its Update in the same transaction. A refused
//! addition asks the store, through `links_of` and still in that transaction, for the links of the
//! Records further up, to say what to do first.
use crate::{
    Application, ProjectId, Record, RecordRelationship, RecordStatus, RecordType,
    RegistrationError, opening, project_not_found, relationships,
    scheme::{Behaviour, SchemeVersion},
};

/// A Record after a Project Scope change, and whether anything changed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectScopeChanged {
    pub record: Record,
    pub changed: bool,
}

/// A link of one Record, seen from that Record: the one that changes, or one it depends on. One
/// side may have to stay within the other.
#[derive(Clone, Debug)]
pub struct ScopeLink {
    pub link: RecordRelationship,
    /// The Record at the other side.
    pub other: Record,
    /// The Scheme Version that decides the link.
    pub version: SchemeVersion,
}

fn refuse_done(record: &Record) -> Result<(), RegistrationError> {
    if record.status == RecordStatus::Done {
        return Err(RegistrationError::new(
            "record-done",
            format!(
                "Record {} is Done; reopen it to change its Project Scope",
                record.id
            ),
        ));
    }
    Ok(())
}

/// Decides whether `project` joins the Project Scope of `record`: `false` when it is there
/// already. `registered` says whether the Project is on the Board, and `links_of` gives a Record's
/// links to the Records it depends on: a parent, a prerequisite, a group or a generator.
///
/// # Errors
///
/// `record-done`, `project-not-found`, `record-projectless`, `project-count` or `scope-mismatch`,
/// in that order, or a failure of `links_of`.
pub fn decide_addition(
    record: &Record,
    project: &ProjectId,
    registered: bool,
    links_of: impl Fn(&Record) -> Result<Vec<ScopeLink>, RegistrationError>,
) -> Result<bool, RegistrationError> {
    let id = record.id;
    refuse_done(record)?;
    if !registered {
        return Err(project_not_found(project));
    }
    if record.project_scope.contains(project) {
        return Ok(false);
    }
    if record.project_scope.is_empty() {
        return Err(RegistrationError::new(
            "record-projectless",
            format!(
                "Record {id} was opened without Projects and stays so; open another Record for work in {project}"
            ),
        ));
    }
    let projects = record.project_scope.len() + 1;
    if let Some(takes) = opening::broken_count(&record.declared_type, projects) {
        return Err(RegistrationError::new(
            "project-count",
            format!(
                "a {} on {} takes {takes}, and Record {id} has one; open another Record for work in {project}",
                record.record_type, record.scheme
            ),
        ));
    }
    let lacking = lacking(record, project, &links_of(record)?);
    let Some(ScopeLink {
        link, other: to, ..
    }) = lacking.first()
    else {
        return Ok(true);
    };
    let mut steps = Vec::new();
    let mut obstacle = None;
    for outward in &lacking {
        obstacle = plan_addition(
            &outward.other,
            project,
            &links_of,
            &mut vec![id],
            &mut steps,
        )?;
        if obstacle.is_some() {
            break;
        }
    }
    let advice = if let Some(obstacle) = obstacle {
        let why = obstacle.describe(project);
        format!("{why}; open another Record for work in {project}")
    } else {
        let steps: Vec<String> = steps.iter().map(|step| step.describe(project)).collect();
        format!("first {}", steps.join(", then "))
    };
    Err(RegistrationError::new(
        "scope-mismatch",
        format!(
            "{} {} lacks {project}, and Record {id} is linked to it by {}, which keeps its Projects among that Record's; {advice}",
            to.record_type, to.id, link.kind
        ),
    ))
}

/// The `links` of `record` to Records that must have `project` before it can, and lack it.
fn lacking(record: &Record, project: &ProjectId, links: &[ScopeLink]) -> Vec<ScopeLink> {
    links
        .iter()
        .filter(|outward| {
            relationships::keeps_within(&outward.version, &outward.link, record, &outward.other)
                && !outward.other.project_scope.contains(project)
        })
        .cloned()
        .collect()
}

/// What to do to one Record so that another can have a Project.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    Reopen(u64),
    Add(u64),
}

impl Step {
    fn describe(self, project: &ProjectId) -> String {
        match self {
            Self::Reopen(record) => format!("reopen Record {record}"),
            Self::Add(record) => format!("add {project} to Record {record}"),
        }
    }
}

/// Why no steps give a Record a Project while its links stay as they are.
#[derive(Debug)]
enum Obstacle {
    /// This Record is at its Project Count, which `takes` puts in words.
    ProjectCount {
        id: u64,
        record_type: RecordType,
        takes: &'static str,
    },
    /// Records that each need another of them to have the Project first.
    Circle,
}

impl Obstacle {
    fn describe(&self, project: &ProjectId) -> String {
        match self {
            Self::ProjectCount {
                id,
                record_type,
                takes,
            } => format!("{record_type} {id} takes {takes} and has one"),
            Self::Circle => {
                format!("Records that depend on one another cannot gain {project} one at a time")
            }
        }
    }
}

/// Adds to `steps` what must be done, in order, before `record`, which lacks `project`, has it.
/// Returns the obstacle instead when there is one. `dependents` are the Records that wait for this one to
/// have it first.
fn plan_addition(
    record: &Record,
    project: &ProjectId,
    links_of: &impl Fn(&Record) -> Result<Vec<ScopeLink>, RegistrationError>,
    dependents: &mut Vec<u64>,
    steps: &mut Vec<Step>,
) -> Result<Option<Obstacle>, RegistrationError> {
    let id = record.id;
    if steps.contains(&Step::Add(id)) {
        return Ok(None);
    }
    // Links of one Behaviour form no cycle, but a parent may wait for its own child.
    if dependents.contains(&id) {
        return Ok(Some(Obstacle::Circle));
    }
    if let Some(takes) =
        opening::broken_count(&record.declared_type, record.project_scope.len() + 1)
    {
        return Ok(Some(Obstacle::ProjectCount {
            id,
            record_type: record.record_type.clone(),
            takes,
        }));
    }
    dependents.push(id);
    for outward in lacking(record, project, &links_of(record)?) {
        let obstacle = plan_addition(&outward.other, project, links_of, dependents, steps)?;
        if obstacle.is_some() {
            return Ok(obstacle);
        }
    }
    dependents.pop();
    plan_reopening(record, links_of, steps)?;
    steps.push(Step::Add(id));
    Ok(None)
}

/// Adds to `steps` the reopening of `record` if it is Done, after that of its parent, which must
/// not be Done by then.
fn plan_reopening(
    record: &Record,
    links_of: &impl Fn(&Record) -> Result<Vec<ScopeLink>, RegistrationError>,
    steps: &mut Vec<Step>,
) -> Result<(), RegistrationError> {
    let reopening = Step::Reopen(record.id);
    if record.status != RecordStatus::Done || steps.contains(&reopening) {
        return Ok(());
    }
    for outward in links_of(record)? {
        if outward.link.behaviour == Behaviour::Tree {
            plan_reopening(&outward.other, links_of, steps)?;
        }
    }
    steps.push(reopening);
    Ok(())
}

/// Decides whether `project` may leave the Project Scope of `record`. `registered` says whether the
/// Project is on the Board, and `links` are the links of the Records that depend on this one: its
/// children, those waiting for it, its members and what it generated.
///
/// # Errors
///
/// `record-done`, `project-not-found`, `project-not-in-scope`, `last-project` or `scope-mismatch`,
/// in that order.
pub fn decide_removal(
    record: &Record,
    project: &ProjectId,
    registered: bool,
    links: &[ScopeLink],
) -> Result<(), RegistrationError> {
    let id = record.id;
    refuse_done(record)?;
    if !registered {
        return Err(project_not_found(project));
    }
    if !record.project_scope.contains(project) {
        return Err(RegistrationError::new(
            "project-not-in-scope",
            format!("Record {id} does not have {project} in its Project Scope"),
        ));
    }
    if record.project_scope.len() == 1 {
        return Err(RegistrationError::new(
            "last-project",
            format!(
                "{project} is the only Project of Record {id}, and a Project Scope never becomes empty"
            ),
        ));
    }
    let holder = links.iter().find(|inward| {
        relationships::keeps_within(&inward.version, &inward.link, &inward.other, record)
            && inward.other.project_scope.contains(project)
    });
    if let Some(ScopeLink {
        link, other: from, ..
    }) = holder
    {
        return Err(RegistrationError::new(
            "scope-mismatch",
            format!(
                "{} {} has {project}, and is linked to Record {id} by {}, which keeps its Projects among that Record's; Record {id} keeps {project} while Record {} has it and is linked to it",
                from.record_type, from.id, link.kind, from.id
            ),
        ));
    }
    Ok(())
}

impl Application {
    /// Adds a Project to a Record's Project Scope; one it holds already changes nothing.
    ///
    /// # Errors
    ///
    /// Returns `record-not-found`, `record-done`, `project-not-found`, `record-projectless`,
    /// `project-count`, `scope-mismatch` or a storage failure.
    pub fn add_record_project(
        &self,
        record: u64,
        project: &ProjectId,
    ) -> Result<ProjectScopeChanged, RegistrationError> {
        self.records.add_record_project(record, project)
    }

    /// Removes a Project from a Record's Project Scope.
    ///
    /// # Errors
    ///
    /// Returns `record-not-found`, `record-done`, `project-not-found`, `project-not-in-scope`,
    /// `last-project`, `scope-mismatch` or a storage failure.
    pub fn remove_record_project(
        &self,
        record: u64,
        project: &ProjectId,
    ) -> Result<ProjectScopeChanged, RegistrationError> {
        self.records.remove_record_project(record, project)
    }
}
