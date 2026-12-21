//! Application-owned operations and persistence contracts.

pub mod checkout;
pub mod checks;
pub mod completion;
pub mod findings;
mod ids;
pub mod prerequisites;
pub mod scheme;
pub use ids::ProjectId;
mod projects;
pub use projects::{Project, ProjectAdded, ProjectRepository};
pub mod opening;
mod record_planning;
pub use record_planning::{DraftParent, Readiness, RecordReadiness};

/// The initial lifecycle status of a Record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordStatus {
    Open,
    InProgress,
    Done,
}

/// The currently supported kind of typed Record Relationship.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordRelationshipKind {
    /// The `tree` link: the `from` Record is the child of the `to` Record.
    ChildOf,
    /// The only prerequisite link: the `from` Record cannot start until the `to` Record is Done.
    WaitsFor,
    GeneratedBy,
    /// Non-hierarchical membership of a Spec or Wayfinder in an Initiative.
    PartOf,
}

impl RecordRelationshipKind {
    const ALL: [Self; 4] = [
        Self::ChildOf,
        Self::WaitsFor,
        Self::GeneratedBy,
        Self::PartOf,
    ];

    /// Whether this kind is a prerequisite link, as Waits-For is.
    #[must_use]
    pub fn is_prerequisite(self) -> bool {
        self == Self::WaitsFor
    }

    /// The Kind's name in `default@1`: stored, sent and shown.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ChildOf => "child-of",
            Self::WaitsFor => "waits-for",
            Self::GeneratedBy => "generated-by",
            Self::PartOf => "part-of",
        }
    }

    /// The Kind named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }

    /// The Behaviour `default@1` builds this Kind on.
    #[must_use]
    pub fn behaviour(self) -> scheme::Behaviour {
        match self {
            Self::ChildOf => scheme::Behaviour::Tree,
            Self::WaitsFor => scheme::Behaviour::Prerequisite,
            Self::GeneratedBy => scheme::Behaviour::Origin,
            Self::PartOf => scheme::Behaviour::Group,
        }
    }
}

/// A typed Relationship between two Records, read from its dependent side.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordRelationship {
    pub kind: RecordRelationshipKind,
    /// The Behaviour the Kind is built on, kept with the link.
    pub behaviour: scheme::Behaviour,
    /// The dependent side: the child, the blocked Record, the member or the generated Record.
    pub from_id: u64,
    /// The other side: the parent, the prerequisite, the group or the generator.
    pub to_id: u64,
}

impl RecordRelationship {
    /// A link of `kind` from `from_id` to `to_id`, with the Kind's Behaviour.
    #[must_use]
    pub fn new(kind: RecordRelationshipKind, from_id: u64, to_id: u64) -> Self {
        Self {
            kind,
            behaviour: kind.behaviour(),
            from_id,
            to_id,
        }
    }
}

/// The name of a Record Type, chosen when a Record opens and immutable. It is the same Record Type
/// in every Scheme Version that declares it; what it may do comes from the Record's own version.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RecordType(String);

impl RecordType {
    /// A type name, which is lowercase kebab-case as every Scheme Version declares them.
    ///
    /// # Errors
    ///
    /// `unknown-record-type` when `name` is no type name at all.
    pub fn new(name: &str) -> Result<Self, RegistrationError> {
        if scheme::is_name(name) {
            Ok(Self(name.to_owned()))
        } else {
            Err(RegistrationError::new(
                "unknown-record-type",
                format!("{name:?} is no Record Type name; a type name is lowercase kebab-case"),
            ))
        }
    }

    /// The name stored, sent and shown.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for RecordType {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for RecordType {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl std::fmt::Display for RecordType {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A unit of work whose immutable type governs its scope and hierarchy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    /// Opaque, positive identity assigned by persistence.
    pub id: u64,
    /// Immutable type selected at opening.
    pub record_type: RecordType,
    /// The Scheme Version that declares its type, fixed at opening.
    pub scheme: scheme::SchemeVersionId,
    /// Its type as its own Scheme Version declares it: Capabilities and settings.
    pub type_def: scheme::RecordTypeDef,
    /// Required Markdown content, separate from its structured metadata.
    pub body: String,
    /// Immutable, lexically ordered Project Scope selected at opening.
    pub project_scope: Vec<ProjectId>,
    /// The Record's lifecycle status.
    pub status: RecordStatus,
    /// Optional explanation recorded when the Record was completed; cleared on reopen.
    pub completion_resolution: Option<String>,
    /// All Relationships incident to this Record.
    pub relationships: Vec<RecordRelationship>,
    /// Where its work happens, for a type with Checkout; Done keeps it.
    pub checkout: Option<checkout::Checkout>,
}

impl Record {
    /// Refuses a write to a Capability its type does not turn on in its own Scheme Version.
    ///
    /// # Errors
    ///
    /// `capability-not-enabled`, naming the type and the version.
    pub fn require(&self, capability: scheme::Capability) -> Result<(), RegistrationError> {
        if self.type_def.has(capability) {
            return Ok(());
        }
        let name = match capability {
            scheme::Capability::Checks => "Checks",
            scheme::Capability::Findings => "Findings",
            scheme::Capability::Checkout => "Checkout",
        };
        Err(RegistrationError::new(
            "capability-not-enabled",
            format!(
                "a {} on {} has no {name}, so Record {} takes none",
                self.record_type, self.scheme, self.id
            ),
        ))
    }
}

/// A Record before persistence assigns its identity and initial status: what `record open` asks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewRecord {
    pub record_type: RecordType,
    pub body: String,
    /// The Project Scope asked for, sorted and free of duplicates. `None` takes the parent's whole
    /// scope, and is refused without a parent.
    pub project_scope: Option<Vec<ProjectId>>,
    /// The parent it opens under, if any.
    pub parent: Option<NewParent>,
}

/// The parent a new Record opens under, and the `tree` Kind of the link when more than one allows
/// the pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewParent {
    pub id: u64,
    pub kind: Option<String>,
}

/// Which Records a listing keeps, by their Project Scope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScopeFilter {
    /// Only Records whose Project Scope includes this Project.
    Project(ProjectId),
    /// Only Projectless Records: those with an empty Project Scope.
    NoProjects,
}

/// Optional discovery constraints for Records.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordListFilter {
    pub scope: Option<ScopeFilter>,
    pub status: Option<RecordStatus>,
    pub record_type: Option<RecordType>,
}

/// Opaque stable identity assigned to a Forge-authored Record Update.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RecordUpdateId(pub u64);

/// The minimal fact recorded for a successful Record mutation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordUpdate {
    pub id: RecordUpdateId,
    /// Unix milliseconds when Forge committed this update.
    pub created_at_millis: u64,
    pub kind: RecordUpdateKind,
}

/// Opaque stable identity assigned to a Record Comment.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RecordCommentId(pub u64);

/// Immutable free-text discussion attached to a Record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordComment {
    pub id: RecordCommentId,
    pub created_at_millis: u64,
    pub author: Option<String>,
    pub body: String,
}

/// The change represented by a Record Update. Deliberately excludes content snapshots.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecordUpdateKind {
    Created,
    BodyEdited,
    /// In Progress or Done back to Open, with the explanation and the cleared resolution.
    Reopened {
        from: RecordStatus,
        message: String,
        previous_resolution: Option<String>,
    },
    CheckAdded {
        check_id: u64,
    },
    /// Content-free: the Check is gone.
    CheckDeleted {
        check_id: u64,
    },
    FindingRaised {
        finding_id: u64,
    },
    FindingResolved {
        finding_id: u64,
    },
    FindingReopened {
        finding_id: u64,
    },
    StatusTransition {
        from: RecordStatus,
        to: RecordStatus,
    },
    RelationshipAdded {
        related_record_id: u64,
        relationship_kind: RecordRelationshipKind,
    },
    RelationshipRemoved {
        related_record_id: u64,
        relationship_kind: RecordRelationshipKind,
    },
    CommentAdded {
        comment_id: RecordCommentId,
    },
    CommentDeleted {
        comment_id: RecordCommentId,
    },
    /// A Task's Checkout was set, replaced or cleared: the old and new values, either empty.
    Checkout {
        from: Option<checkout::Checkout>,
        to: Option<checkout::Checkout>,
    },
}

/// A domain error which can safely be shown to a user.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistrationError {
    /// Stable, transport-friendly category.
    pub code: &'static str,
    /// Actionable explanation.
    pub message: String,
}

impl RegistrationError {
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Persistence operations for generic Records.
pub trait RecordRepository: ProjectRepository {
    /// Whether an Open Record may start: its unfinished direct prerequisites and its Open parent
    /// of a Draft Type. `start` refuses on the same answer.
    /// # Errors
    /// Returns scope, storage, or unsupported-operation failures.
    fn readiness(&self, _record: u64) -> Result<Readiness, RegistrationError> {
        Err(RegistrationError::new(
            "unsupported",
            "Record readiness unavailable",
        ))
    }

    /// Add a Check note to a Record and log a `check-added` Update.
    /// # Errors
    /// Returns scope, storage or unsupported-operation errors.
    fn add_check(
        &self,
        _record: u64,
        _input: &checks::NewCheck,
    ) -> Result<checks::Check, RegistrationError> {
        Err(RegistrationError::new(
            "unsupported",
            "Checks are not supported",
        ))
    }
    /// Delete a new Check and log a content-free `check-deleted` Update.
    /// # Errors
    /// Returns `check-not-found`, scope or storage errors.
    fn delete_check(&self, _check: u64) -> Result<checks::Check, RegistrationError> {
        Err(RegistrationError::new(
            "unsupported",
            "Checks are not supported",
        ))
    }
    /// A Record's Checks, newest first.
    /// # Errors
    /// Returns scope, storage or unsupported-operation errors.
    fn list_checks(&self, _record: u64) -> Result<Vec<checks::Check>, RegistrationError> {
        Err(RegistrationError::new(
            "unsupported",
            "Checks are not supported",
        ))
    }
    /// Raise a Finding with its first activity and a `finding-raised` Update.
    /// # Errors
    /// Returns scope, storage or unsupported-operation errors.
    fn raise_finding(
        &self,
        _record: u64,
        _input: &findings::FindingNote,
    ) -> Result<findings::Finding, RegistrationError> {
        Err(RegistrationError::new(
            "unsupported",
            "Findings are not supported",
        ))
    }
    /// Resolve or reopen a Finding with an activity and an Update.
    /// # Errors
    /// Returns `finding-not-found`, `finding-open`, `finding-resolved`, scope or storage
    /// errors.
    fn change_finding(
        &self,
        _finding: u64,
        _to: findings::FindingState,
        _input: &findings::FindingNote,
    ) -> Result<findings::Finding, RegistrationError> {
        Err(RegistrationError::new(
            "unsupported",
            "Findings are not supported",
        ))
    }
    /// A Record's Findings, newest first, each with its activities newest first.
    /// # Errors
    /// Returns scope, storage or unsupported-operation errors.
    fn list_findings(&self, _record: u64) -> Result<Vec<findings::Finding>, RegistrationError> {
        Err(RegistrationError::new(
            "unsupported",
            "Findings are not supported",
        ))
    }

    /// Opens a Record of any type in one IMMEDIATE transaction that reads the Current Scheme
    /// Version and pins the Record to it, or, under a parent, to the version that decides the link
    /// (see [`opening::pin_child`]).
    ///
    /// # Errors
    ///
    /// Returns a user-facing validation or storage failure.
    fn open_record(&self, record: &NewRecord) -> Result<Record, RegistrationError>;
    /// Lists Records matching Project Scope membership and lifecycle status.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when storage fails.
    fn list_records(&self, filter: &RecordListFilter) -> Result<Vec<Record>, RegistrationError>;
    /// Returns the Record identified by `id`.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when the Record is absent or storage fails.
    fn show_record(&self, id: u64) -> Result<Record, RegistrationError>;
    /// Persists a non-Done Record Body.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when the Record is Done, absent, or storage fails.
    fn edit_record(&self, id: u64, body: &str) -> Result<Record, RegistrationError>;
    /// Advances a Record from Open to In Progress.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error for an invalid transition, absent Record, or storage failure.
    fn start_record(&self, id: u64) -> Result<Record, RegistrationError>;

    /// Returns an In Progress or Done Record to Open, logging `message` and clearing the
    /// Completion Resolution into the same Update.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when reopening is unsupported, the transition is invalid,
    /// a Done Record's parent is Done, the Record is absent, or storage fails.
    fn reopen_record(&self, id: u64, message: &str) -> Result<Record, RegistrationError> {
        let _ = (id, message);
        Err(RegistrationError::new(
            "reopen-unavailable",
            "Task reopen persistence is unavailable",
        ))
    }
    /// Completes an Open or In Progress Record. From Open a resolution is required.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error for an invalid transition, unfinished children, a
    /// missing resolution from Open, an absent Record, or storage failure.
    fn done_record(
        &self,
        id: u64,
        completion_resolution: Option<&str>,
    ) -> Result<Record, RegistrationError>;
    /// Inspect immutable override evidence; historical ordinary completions have none.
    ///
    /// # Errors
    /// Returns scope or storage errors.
    fn forced_completion(
        &self,
        _id: u64,
    ) -> Result<Option<completion::ForcedCompletion>, RegistrationError> {
        Ok(None)
    }
    /// Adds a typed directional Relationship from `from_id` to `to_id`.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error for invalid Relationship changes.
    fn relate_records(
        &self,
        from_id: u64,
        to_id: u64,
        kind: RecordRelationshipKind,
    ) -> Result<Record, RegistrationError>;
    /// Removes a typed directional Relationship from `from_id` to `to_id`.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when the requested Relationship is absent.
    fn unrelate_records(
        &self,
        from_id: u64,
        to_id: u64,
        kind: RecordRelationshipKind,
    ) -> Result<Record, RegistrationError>;
    /// Reads the Task, decides by [`checkout::CheckoutChange::applies_to`], and writes the
    /// change with its `checkout` Update in one transaction.
    ///
    /// # Errors
    ///
    /// Returns `record-not-found`, the change's refusals, or a storage failure.
    fn change_checkout(
        &self,
        task: u64,
        change: &checkout::CheckoutChange,
    ) -> Result<checkout::CheckoutChanged, RegistrationError> {
        let _ = (task, change);
        Err(RegistrationError::new(
            "unsupported",
            "Checkouts are not supported",
        ))
    }
    /// Lists the Record's updates newest first, using identity to break timestamp ties.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error if the Record is absent or storage fails.
    fn list_record_updates(&self, id: u64) -> Result<Vec<RecordUpdate>, RegistrationError>;
    /// Adds an immutable Comment, including to a Done Record.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when the Record is absent or storage fails.
    fn add_record_comment(
        &self,
        id: u64,
        body: &str,
        author: Option<&str>,
    ) -> Result<RecordComment, RegistrationError>;
    /// Lists current (not deleted) Comments newest first.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when the Record is absent or storage fails.
    fn list_record_comments(&self, id: u64) -> Result<Vec<RecordComment>, RegistrationError>;

    /// Deletes a Comment without retaining its content.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when the Comment is absent or storage fails.
    fn delete_record_comment(
        &self,
        id: u64,
        comment_id: RecordCommentId,
    ) -> Result<(), RegistrationError>;
}

/// The application boundary for operations shared by all transports.
pub struct Application {
    records: Box<dyn RecordRepository>,
}

impl Application {
    /// Creates an application from its infrastructure boundaries.
    #[must_use]
    pub fn new(records: Box<dyn RecordRepository>) -> Self {
        Self { records }
    }

    /// Opens a Record of any type, under a parent or not.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error for a blank body, a Project named twice, a refused type,
    /// parent, Kind or scope, or a storage failure.
    pub fn open_record(&self, mut record: NewRecord) -> Result<Record, RegistrationError> {
        Self::require_body(&record.body)?;
        record.project_scope = record.project_scope.map(Self::checked_scope).transpose()?;
        self.records.open_record(&record)
    }

    /// Lists Records matching the supplied optional discovery filters.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when storage fails.
    pub fn list_records(
        &self,
        scope: Option<ScopeFilter>,
        status: Option<RecordStatus>,
        record_type: Option<RecordType>,
    ) -> Result<Vec<Record>, RegistrationError> {
        self.records.list_records(&RecordListFilter {
            scope,
            status,
            record_type,
        })
    }

    /// Returns a Record by its opaque identity.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error if the Record is absent.
    pub fn show_record(&self, id: u64) -> Result<Record, RegistrationError> {
        self.records.show_record(id)
    }

    /// Edits a Record Body before it is Done.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error for blank Bodies or completed Records.
    pub fn edit_record(&self, id: u64, body: &str) -> Result<Record, RegistrationError> {
        if body.trim().is_empty() {
            return Err(RegistrationError::new(
                "invalid-body",
                "record body must not be blank",
            ));
        }
        self.records.edit_record(id, body)
    }

    /// Advances a Record from Open to In Progress.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when the transition is invalid.
    pub fn start_record(&self, id: u64) -> Result<Record, RegistrationError> {
        self.records.start_record(id)
    }

    /// Returns an In Progress or Done Record to Open with a required explanation.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error for a blank explanation, an invalid transition or a
    /// Done Record whose parent is Done.
    pub fn reopen_record(&self, id: u64, message: &str) -> Result<Record, RegistrationError> {
        if message.trim().is_empty() {
            return Err(RegistrationError::new(
                "invalid-message",
                "reopening requires a nonblank explanation",
            ));
        }
        self.records.reopen_record(id, message)
    }

    /// Inspect durable operator override evidence.
    ///
    /// # Errors
    /// Returns scope or storage errors.
    pub fn forced_completion(
        &self,
        id: u64,
    ) -> Result<Option<completion::ForcedCompletion>, RegistrationError> {
        self.records.show_record(id)?;
        self.records.forced_completion(id)
    }

    /// Completes an Open or In Progress Record. A Resolution is required from Open and
    /// optional from In Progress; only unfinished children refuse completion.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error for an invalid transition, a blank or missing
    /// Resolution, or unfinished children.
    pub fn done_record(
        &self,
        id: u64,
        completion_resolution: Option<&str>,
    ) -> Result<Record, RegistrationError> {
        if completion_resolution.is_some_and(|resolution| resolution.trim().is_empty()) {
            return Err(RegistrationError::new(
                "invalid-resolution",
                "completion resolution must not be blank",
            ));
        }
        self.records.done_record(id, completion_resolution)
    }

    /// Adds a typed directional Relationship.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error for invalid Relationship changes.
    pub fn relate_records(
        &self,
        from_id: u64,
        to_id: u64,
        kind: RecordRelationshipKind,
    ) -> Result<Record, RegistrationError> {
        self.records.relate_records(from_id, to_id, kind)
    }

    /// Removes a typed directional Relationship.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error when the requested Relationship is absent.
    pub fn unrelate_records(
        &self,
        from_id: u64,
        to_id: u64,
        kind: RecordRelationshipKind,
    ) -> Result<Record, RegistrationError> {
        self.records.unrelate_records(from_id, to_id, kind)
    }

    fn require_body(body: &str) -> Result<(), RegistrationError> {
        if body.trim().is_empty() {
            return Err(RegistrationError::new(
                "invalid-body",
                "record body must not be blank",
            ));
        }
        Ok(())
    }

    /// A Project Scope in order, of distinct Projects.
    fn checked_scope(mut projects: Vec<ProjectId>) -> Result<Vec<ProjectId>, RegistrationError> {
        projects.sort();
        if projects.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(RegistrationError::new(
                "duplicate-project",
                "a Project Scope must not name a Project twice",
            ));
        }
        Ok(projects)
    }

    /// Sets a Task's Checkout, or replaces it with `replace`.
    ///
    /// # Errors
    ///
    /// Returns `invalid-machine`, `invalid-path`, `record-not-found`, `capability-not-enabled`,
    /// `record-done`, `checkout-exists` or a storage failure.
    pub fn set_checkout(
        &self,
        task: u64,
        to: checkout::Checkout,
        replace: bool,
    ) -> Result<checkout::CheckoutChanged, RegistrationError> {
        checkout::check(&to)?;
        self.records.change_checkout(
            task,
            &checkout::CheckoutChange {
                to: Some(to),
                replace,
            },
        )
    }

    /// Clears a Task's Checkout; clearing none changes nothing.
    ///
    /// # Errors
    ///
    /// Returns `record-not-found`, `capability-not-enabled`, `record-done` or a storage failure.
    pub fn clear_checkout(
        &self,
        task: u64,
    ) -> Result<checkout::CheckoutChanged, RegistrationError> {
        self.records.change_checkout(
            task,
            &checkout::CheckoutChange {
                to: None,
                replace: true,
            },
        )
    }

    /// Lists a Record's Forge-authored Update Log newest first.
    ///
    /// # Errors
    ///
    /// Returns a user-facing error if the Record is absent or storage fails.
    pub fn list_record_updates(&self, id: u64) -> Result<Vec<RecordUpdate>, RegistrationError> {
        self.records.list_record_updates(id)
    }

    /// Adds a non-blank immutable Comment to a Record.
    ///
    /// # Errors
    ///
    /// Returns a validation, Record lookup, or storage error.
    pub fn add_record_comment(
        &self,
        id: u64,
        body: &str,
        author: Option<&str>,
    ) -> Result<RecordComment, RegistrationError> {
        if body.trim().is_empty() {
            return Err(RegistrationError::new(
                "invalid-comment",
                "comment must not be blank",
            ));
        }
        if author.is_some_and(|author| author.trim().is_empty()) {
            return Err(RegistrationError::new(
                "invalid-comment-author",
                "comment author must not be blank",
            ));
        }
        self.records.add_record_comment(id, body, author)
    }

    /// Lists current Comments newest first.
    ///
    /// # Errors
    ///
    /// Returns a Record lookup or storage error.
    pub fn list_record_comments(&self, id: u64) -> Result<Vec<RecordComment>, RegistrationError> {
        self.records.list_record_comments(id)
    }

    /// Deletes a Comment from a Record.
    ///
    /// # Errors
    ///
    /// Returns a Record/Comment lookup or storage error.
    pub fn delete_record_comment(&self, id: u64, comment_id: u64) -> Result<(), RegistrationError> {
        self.records
            .delete_record_comment(id, RecordCommentId(comment_id))
    }
}

// Changed by ADR-0018 (Record Types come from a versioned Record Scheme): a Record Type is a
// validated name, no longer an enum, and a Record carries its type as its version declares it.
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A `default@1` type name.
    fn named(name: &str) -> RecordType {
        RecordType::new(name).unwrap()
    }

    /// A `default@1` type as that version declares it.
    fn declared(name: &str) -> scheme::RecordTypeDef {
        scheme::SchemeDefinition::default_1()
            .record_type(name)
            .cloned()
            .unwrap()
    }

    /// Opens Records as `record open` asks, for brevity.
    trait Opens {
        fn open_type(
            &self,
            record_type: &str,
            body: &str,
            scope: Vec<ProjectId>,
        ) -> Result<Record, RegistrationError>;
        fn open_generic(
            &self,
            body: &str,
            scope: Vec<ProjectId>,
        ) -> Result<Record, RegistrationError> {
            self.open_type("generic", body, scope)
        }
        fn open_under(
            &self,
            record_type: &str,
            body: &str,
            parent: u64,
            scope: Option<Vec<ProjectId>>,
        ) -> Result<Record, RegistrationError>;
    }

    impl Opens for Application {
        fn open_type(
            &self,
            record_type: &str,
            body: &str,
            scope: Vec<ProjectId>,
        ) -> Result<Record, RegistrationError> {
            self.open_record(NewRecord {
                record_type: named(record_type),
                body: body.into(),
                project_scope: Some(scope),
                parent: None,
            })
        }
        fn open_under(
            &self,
            record_type: &str,
            body: &str,
            parent: u64,
            scope: Option<Vec<ProjectId>>,
        ) -> Result<Record, RegistrationError> {
            self.open_record(NewRecord {
                record_type: named(record_type),
                body: body.into(),
                project_scope: scope,
                parent: Some(NewParent {
                    id: parent,
                    kind: None,
                }),
            })
        }
    }

    struct Repository {
        records: Mutex<Vec<Record>>,
        comments: Mutex<Vec<RecordComment>>,
    }
    impl ProjectRepository for Repository {}
    impl RecordRepository for Repository {
        // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): one open
        // for every type, deciding the parent link and scope by the rules of `opening`.
        fn open_record(&self, record: &NewRecord) -> Result<Record, RegistrationError> {
            let definition = scheme::SchemeDefinition::default_1();
            let version = scheme::SchemeVersionId::default_1();
            let parent = record
                .parent
                .as_ref()
                .map(|parent| self.show_record(parent.id))
                .transpose()?;
            let kind = match (&record.parent, &parent) {
                (Some(asked), Some(parent)) => Some(
                    opening::pin_child(
                        (&version, &definition),
                        parent,
                        &definition,
                        &record.record_type,
                        asked.kind.as_deref(),
                    )?
                    .kind,
                ),
                _ => None,
            };
            let project_scope =
                opening::project_scope(parent.as_ref(), record.project_scope.as_deref())?;
            let mut records = self.records.lock().unwrap();
            let id = (records.len() + 1) as u64;
            let relationships: Vec<RecordRelationship> = parent
                .iter()
                .zip(kind)
                .map(|(parent, kind)| {
                    RecordRelationship::new(
                        RecordRelationshipKind::from_name(&kind).unwrap(),
                        id,
                        parent.id,
                    )
                })
                .collect();
            for relationship in &relationships {
                records
                    .iter_mut()
                    .find(|record| record.id == relationship.to_id)
                    .unwrap()
                    .relationships
                    .push(relationship.clone());
            }
            let opened = Record {
                id,
                record_type: record.record_type.clone(),
                type_def: declared(record.record_type.as_str()),
                scheme: version,
                body: record.body.clone(),
                project_scope,
                status: RecordStatus::Open,
                completion_resolution: None,
                relationships,
                checkout: None,
            };
            records.push(opened.clone());
            Ok(opened)
        }
        fn list_records(
            &self,
            filter: &RecordListFilter,
        ) -> Result<Vec<Record>, RegistrationError> {
            Ok(self
                .records
                .lock()
                .unwrap()
                .iter()
                .filter(|record| {
                    filter.scope.as_ref().is_none_or(|scope| match scope {
                        ScopeFilter::Project(project) => record.project_scope.contains(project),
                        ScopeFilter::NoProjects => record.project_scope.is_empty(),
                    }) && filter.status.is_none_or(|status| record.status == status)
                        && filter
                            .record_type
                            .as_ref()
                            .is_none_or(|record_type| record.record_type == *record_type)
                })
                .cloned()
                .rev()
                .collect())
        }
        fn show_record(&self, id: u64) -> Result<Record, RegistrationError> {
            self.records
                .lock()
                .unwrap()
                .iter()
                .find(|record| record.id == id)
                .cloned()
                .ok_or_else(|| RegistrationError::new("record-not-found", "Record does not exist"))
        }
        fn edit_record(&self, id: u64, body: &str) -> Result<Record, RegistrationError> {
            let mut records = self.records.lock().unwrap();
            let record = records
                .iter_mut()
                .find(|record| record.id == id)
                .ok_or_else(|| {
                    RegistrationError::new("record-not-found", "Record does not exist")
                })?;
            if record.status == RecordStatus::Done {
                return Err(RegistrationError::new(
                    "invalid-status-transition",
                    "Record is Done",
                ));
            }
            record.body = body.into();
            Ok(record.clone())
        }
        fn start_record(&self, id: u64) -> Result<Record, RegistrationError> {
            let mut records = self.records.lock().unwrap();
            let unfinished = records
                .iter()
                .find(|record| record.id == id)
                .ok_or_else(|| RegistrationError::new("record-not-found", "Record does not exist"))?
                .relationships
                .iter()
                .filter(|relationship| {
                    relationship.kind.is_prerequisite() && relationship.from_id == id
                })
                .filter_map(|relationship| {
                    records
                        .iter()
                        .find(|record| record.id == relationship.to_id)
                        .filter(|record| record.status != RecordStatus::Done)
                        .map(|record| record.id)
                })
                .collect::<Vec<_>>();
            if !unfinished.is_empty() {
                return Err(RegistrationError::new(
                    "dependencies-not-done",
                    format!(
                        "direct prerequisite Records are not Done: {}",
                        unfinished
                            .iter()
                            .map(u64::to_string)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
            let record = records
                .iter_mut()
                .find(|record| record.id == id)
                .ok_or_else(|| {
                    RegistrationError::new("record-not-found", "Record does not exist")
                })?;
            if record.status != RecordStatus::Open {
                return Err(RegistrationError::new(
                    "invalid-status-transition",
                    "invalid transition",
                ));
            }
            record.status = RecordStatus::InProgress;
            Ok(record.clone())
        }
        fn done_record(
            &self,
            id: u64,
            completion_resolution: Option<&str>,
        ) -> Result<Record, RegistrationError> {
            let mut records = self.records.lock().unwrap();
            let index = records
                .iter()
                .position(|record| record.id == id)
                .ok_or_else(|| {
                    RegistrationError::new("record-not-found", "Record does not exist")
                })?;
            if records[index].status != RecordStatus::InProgress {
                return Err(RegistrationError::new(
                    "invalid-status-transition",
                    "invalid transition",
                ));
            }
            if records[index].relationships.iter().any(|relationship| {
                (relationship.kind == RecordRelationshipKind::ChildOf && relationship.to_id == id)
                    && records
                        .iter()
                        .find(|record| record.id == relationship.from_id)
                        .is_some_and(|child| child.status != RecordStatus::Done)
            }) {
                return Err(RegistrationError::new(
                    "children-not-done",
                    "all child Records must be Done before completing a parent",
                ));
            }
            records[index].status = RecordStatus::Done;
            records[index].completion_resolution = completion_resolution.map(str::to_owned);
            Ok(records[index].clone())
        }
        #[allow(clippy::too_many_lines)]
        fn relate_records(
            &self,
            child_id: u64,
            parent_id: u64,
            kind: RecordRelationshipKind,
        ) -> Result<Record, RegistrationError> {
            if child_id == parent_id {
                return Err(RegistrationError::new(
                    "invalid-relationship",
                    "a Record cannot be its own parent",
                ));
            }
            let mut records = self.records.lock().unwrap();
            let child = records
                .iter()
                .position(|record| record.id == child_id)
                .ok_or_else(|| {
                    RegistrationError::new("record-not-found", "Record does not exist")
                })?;
            let parent = records
                .iter()
                .position(|record| record.id == parent_id)
                .ok_or_else(|| {
                    RegistrationError::new("record-not-found", "Record does not exist")
                })?;
            if kind.is_prerequisite() {
                if records[child].status != RecordStatus::Open {
                    return Err(RegistrationError::new(
                        "blocked-record-not-open",
                        "a dependency may change only while its blocked Record is Open",
                    ));
                }
                if records[child].record_type != records[parent].record_type
                    || !matches!(records[child].record_type.as_str(), "task" | "spec")
                {
                    return Err(RegistrationError::new(
                        "invalid-relationship",
                        "prerequisites require same-type Task or Spec Records",
                    ));
                }
                let relationship = RecordRelationship::new(kind, child_id, parent_id);
                records[child].relationships.push(relationship.clone());
                records[parent].relationships.push(relationship);
                return Ok(records[child].clone());
            }
            if records[child].record_type != named("generic")
                || !matches!(records[parent].record_type.as_str(), "generic" | "task")
            {
                return Err(RegistrationError::new(
                    "invalid-relationship",
                    "only a Generic Record may be attached to a Generic or Task parent after opening",
                ));
            }
            if records[child].project_scope != records[parent].project_scope {
                return Err(RegistrationError::new(
                    "scope-mismatch",
                    "parent and child Records must have identical Project Scopes",
                ));
            }
            if records.iter().any(|record| {
                record.relationships.iter().any(|relationship| {
                    relationship.kind == RecordRelationshipKind::ChildOf
                        && relationship.from_id == child_id
                })
            }) {
                return Err(RegistrationError::new(
                    "child-already-related",
                    "a child Record can have only one parent",
                ));
            }
            let mut pending = vec![child_id];
            while let Some(current) = pending.pop() {
                if current == parent_id {
                    return Err(RegistrationError::new(
                        "relationship-cycle",
                        "parent/child Relationships cannot form a cycle",
                    ));
                }
                pending.extend(
                    records
                        .iter()
                        .flat_map(|record| record.relationships.iter())
                        .filter(|relationship| {
                            relationship.kind == RecordRelationshipKind::ChildOf
                                && relationship.to_id == current
                        })
                        .map(|relationship| relationship.from_id),
                );
            }
            let relationship =
                RecordRelationship::new(RecordRelationshipKind::ChildOf, child_id, parent_id);
            records[child].relationships.push(relationship.clone());
            records[parent].relationships.push(relationship);
            Ok(records[child].clone())
        }
        fn unrelate_records(
            &self,
            child_id: u64,
            parent_id: u64,
            kind: RecordRelationshipKind,
        ) -> Result<Record, RegistrationError> {
            if kind != RecordRelationshipKind::ChildOf {
                return Err(RegistrationError::new(
                    "invalid-relationship",
                    "test repository supports parent/child only",
                ));
            }
            let mut records = self.records.lock().unwrap();
            let child = records
                .iter()
                .position(|record| record.id == child_id)
                .ok_or_else(|| {
                    RegistrationError::new("record-not-found", "Record does not exist")
                })?;
            let parent = records
                .iter()
                .position(|record| record.id == parent_id)
                .ok_or_else(|| {
                    RegistrationError::new("record-not-found", "Record does not exist")
                })?;
            if records[child].record_type != named("generic")
                || records[parent].record_type != named("generic")
            {
                return Err(RegistrationError::new(
                    "invalid-relationship",
                    "only Generic Record Relationships may be removed",
                ));
            }
            let exists = records[child].relationships.iter().any(|relationship| {
                relationship.kind == RecordRelationshipKind::ChildOf
                    && relationship.to_id == parent_id
                    && relationship.from_id == child_id
            });
            if !exists {
                return Err(RegistrationError::new(
                    "relationship-not-found",
                    "parent/child Relationship does not exist",
                ));
            }
            for index in [child, parent] {
                records[index].relationships.retain(|relationship| {
                    !(relationship.kind == RecordRelationshipKind::ChildOf
                        && relationship.to_id == parent_id
                        && relationship.from_id == child_id)
                });
            }
            Ok(records[child].clone())
        }
        fn list_record_updates(&self, id: u64) -> Result<Vec<RecordUpdate>, RegistrationError> {
            self.show_record(id)?;
            Ok(vec![])
        }
        fn add_record_comment(
            &self,
            id: u64,
            body: &str,
            author: Option<&str>,
        ) -> Result<RecordComment, RegistrationError> {
            self.show_record(id)?;
            let mut comments = self.comments.lock().unwrap();
            let comment = RecordComment {
                id: RecordCommentId((comments.len() + 1) as u64),
                created_at_millis: 0,
                author: author.map(str::to_owned),
                body: body.to_owned(),
            };
            comments.push(comment.clone());
            Ok(comment)
        }
        fn list_record_comments(&self, id: u64) -> Result<Vec<RecordComment>, RegistrationError> {
            self.show_record(id)?;
            Ok(self
                .comments
                .lock()
                .unwrap()
                .iter()
                .cloned()
                .rev()
                .collect())
        }
        fn delete_record_comment(
            &self,
            id: u64,
            comment_id: RecordCommentId,
        ) -> Result<(), RegistrationError> {
            self.show_record(id)?;
            let mut comments = self.comments.lock().unwrap();
            let before = comments.len();
            comments.retain(|comment| comment.id != comment_id);
            if comments.len() == before {
                return Err(RegistrationError::new(
                    "comment-not-found",
                    "Comment does not exist",
                ));
            }
            Ok(())
        }
    }
    fn application() -> Application {
        Application::new(Box::new(Repository {
            records: Mutex::new(vec![]),
            comments: Mutex::new(vec![]),
        }))
    }

    #[test]
    fn opening_requires_a_non_blank_body_and_a_distinct_scope() {
        assert_eq!(
            application().open_generic(" \n", vec![]).unwrap_err().code,
            "invalid-body"
        );
        assert_eq!(
            application()
                .open_generic(
                    "body",
                    vec!["alpha".parse().unwrap(), "alpha".parse().unwrap()]
                )
                .unwrap_err()
                .code,
            "duplicate-project"
        );
    }

    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type
    // opens through one `open_record`, a parent the pair does not allow is `pair-not-allowed`, and
    // a child under a parent takes its whole scope or part of it.
    #[test]
    fn typed_records_have_immutable_opening_rules_and_hierarchy() {
        let app = application();
        let alpha: ProjectId = "alpha".parse().unwrap();
        let spec = app.open_type("spec", "spec", vec![alpha.clone()]).unwrap();
        assert_eq!(spec.record_type, named("spec"));
        assert_eq!(spec.project_scope, [alpha.clone()]);

        let wayfinder = app
            .open_type("wayfinder", "wayfinder", vec![alpha.clone()])
            .unwrap();
        let wayfinder_task = app
            .open_under("task", "wayfinder child", wayfinder.id, None)
            .unwrap();
        assert_eq!(wayfinder_task.project_scope, [alpha.clone()]);
        let multi_wayfinder = app
            .open_type(
                "wayfinder",
                "multi",
                vec!["beta".parse().unwrap(), alpha.clone()],
            )
            .unwrap();
        assert_eq!(
            multi_wayfinder.project_scope,
            [alpha.clone(), "beta".parse().unwrap()]
        );
        assert_eq!(
            app.open_under(
                "task",
                "outside",
                multi_wayfinder.id,
                Some(vec!["gamma".parse().unwrap()])
            )
            .unwrap_err()
            .code,
            "scope-mismatch"
        );

        let standalone = app.open_type("task", "standalone", vec![]).unwrap();
        assert_eq!(standalone.record_type, named("task"));
        assert!(standalone.project_scope.is_empty());
        let task = app.open_under("task", "child", spec.id, None).unwrap();
        assert_eq!(task.record_type, named("task"));
        assert_eq!(task.project_scope, [alpha]);
        // Changed by "How do existing Records and skills move to default@1?" (issue 09): a
        // Relationship is read from its dependent side, and `parent_id` is gone.
        assert_eq!(task.relationships[0].to_id, spec.id);
        assert_eq!(
            app.open_under("task", "invalid", standalone.id, None)
                .unwrap_err()
                .code,
            "pair-not-allowed"
        );
        assert_eq!(
            app.relate_records(task.id, spec.id, RecordRelationshipKind::ChildOf)
                .unwrap_err()
                .code,
            "invalid-relationship"
        );
        assert_eq!(
            app.unrelate_records(task.id, spec.id, RecordRelationshipKind::ChildOf)
                .unwrap_err()
                .code,
            "invalid-relationship"
        );

        app.start_record(spec.id).unwrap();
        assert_eq!(
            app.done_record(spec.id, None).unwrap_err().code,
            "children-not-done"
        );
    }

    #[test]
    fn application_rejects_starts_with_unfinished_direct_prerequisites() {
        let app = application();
        let blocked = app.open_type("task", "blocked", vec![]).unwrap();
        let prerequisite = app.open_type("task", "prerequisite", vec![]).unwrap();
        app.relate_records(
            blocked.id,
            prerequisite.id,
            RecordRelationshipKind::WaitsFor,
        )
        .unwrap();

        assert_eq!(
            app.start_record(blocked.id).unwrap_err().code,
            "dependencies-not-done"
        );
        app.start_record(prerequisite.id).unwrap();
        app.done_record(prerequisite.id, None).unwrap();
        assert_eq!(
            app.start_record(blocked.id).unwrap().status,
            RecordStatus::InProgress
        );
    }

    #[test]
    fn lists_records_by_scope_membership_and_status_newest_first() {
        let app = application();
        let alpha = app
            .open_generic("alpha", vec!["alpha".parse().unwrap()])
            .unwrap();
        let beta = app
            .open_generic(
                "both",
                vec!["alpha".parse().unwrap(), "beta".parse().unwrap()],
            )
            .unwrap();
        let unscoped = app.open_generic("unscoped", vec![]).unwrap();
        app.start_record(beta.id).unwrap();

        assert_eq!(
            app.list_records(
                Some(ScopeFilter::Project("alpha".parse().unwrap())),
                None,
                None
            )
            .unwrap()
            .into_iter()
            .map(|record| record.id)
            .collect::<Vec<_>>(),
            vec![beta.id, alpha.id]
        );
        assert_eq!(
            app.list_records(None, Some(RecordStatus::Open), None)
                .unwrap()
                .into_iter()
                .map(|record| record.id)
                .collect::<Vec<_>>(),
            vec![unscoped.id, alpha.id]
        );
    }

    #[test]
    fn record_content_and_lifecycle_advance_once_and_completion_is_immutable() {
        let app = application();
        let record = app.open_generic("original", vec![]).unwrap();
        assert_eq!(
            app.edit_record(record.id, "revised").unwrap().body,
            "revised"
        );
        assert_eq!(
            app.done_record(record.id, None).unwrap_err().code,
            "invalid-status-transition"
        );
        assert_eq!(
            app.start_record(record.id).unwrap().status,
            RecordStatus::InProgress
        );
        let done = app.done_record(record.id, Some("completed")).unwrap();
        assert_eq!(done.status, RecordStatus::Done);
        assert_eq!(done.completion_resolution.as_deref(), Some("completed"));
        assert_eq!(
            app.edit_record(record.id, "later").unwrap_err().code,
            "invalid-status-transition"
        );
        assert_eq!(
            app.done_record(record.id, Some("other")).unwrap_err().code,
            "invalid-status-transition"
        );
        assert_eq!(
            app.done_record(record.id, Some(" ")).unwrap_err().code,
            "invalid-resolution"
        );
    }

    #[test]
    fn relationships_are_nested_and_gate_parent_completion() {
        let app = application();
        let parent = app.open_generic("parent", vec![]).unwrap();
        let child = app.open_generic("child", vec![]).unwrap();
        let grandchild = app.open_generic("grandchild", vec![]).unwrap();
        assert_eq!(
            app.relate_records(child.id, parent.id, RecordRelationshipKind::ChildOf)
                .unwrap()
                .relationships
                .len(),
            1
        );
        app.relate_records(grandchild.id, child.id, RecordRelationshipKind::ChildOf)
            .unwrap();
        assert_eq!(
            app.relate_records(parent.id, grandchild.id, RecordRelationshipKind::ChildOf)
                .unwrap_err()
                .code,
            "relationship-cycle"
        );
        app.start_record(parent.id).unwrap();
        assert_eq!(
            app.done_record(parent.id, None).unwrap_err().code,
            "children-not-done"
        );
        for record_id in [grandchild.id, child.id] {
            app.start_record(record_id).unwrap();
            app.done_record(record_id, Some("complete")).unwrap();
        }
        assert_eq!(
            app.done_record(parent.id, None).unwrap().status,
            RecordStatus::Done
        );
        assert_eq!(
            app.unrelate_records(child.id, parent.id, RecordRelationshipKind::ChildOf)
                .unwrap()
                .relationships
                .len(),
            1
        );
    }

    #[test]
    fn comments_require_meaningful_content_and_are_immutable() {
        let app = application();
        let record = app.open_generic("record", vec![]).unwrap();
        assert_eq!(
            app.add_record_comment(record.id, " ", None)
                .unwrap_err()
                .code,
            "invalid-comment"
        );
        assert_eq!(
            app.add_record_comment(record.id, "text", Some(" "))
                .unwrap_err()
                .code,
            "invalid-comment-author"
        );
        let comment = app
            .add_record_comment(record.id, "text", Some("agent"))
            .unwrap();
        assert_eq!(
            app.list_record_comments(record.id).unwrap(),
            vec![comment.clone()]
        );
        app.delete_record_comment(record.id, comment.id.0).unwrap();
        assert!(app.list_record_comments(record.id).unwrap().is_empty());
    }

    #[test]
    fn opening_assigns_open_status_and_sorts_scope() {
        assert_eq!(
            application()
                .open_generic(
                    "body",
                    vec!["zeta".parse().unwrap(), "alpha".parse().unwrap()]
                )
                .unwrap(),
            Record {
                id: 1,
                record_type: named("generic"),
                type_def: declared("generic"),
                scheme: scheme::SchemeVersionId::default_1(),
                body: "body".into(),
                project_scope: vec!["alpha".parse().unwrap(), "zeta".parse().unwrap()],
                status: RecordStatus::Open,
                completion_resolution: None,
                relationships: vec![],
                checkout: None,
            }
        );
    }
}
