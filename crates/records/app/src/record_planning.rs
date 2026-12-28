//! Workflow Readiness: whether an Open Record may start. `start` and `ready` give the
//! same answer because both read the repository's `readiness`.
use crate::{
    Application, NamedRecord, Record, RecordStatus, RecordType, RegistrationError, ScopeFilter,
    scheme::ReadyGroup,
};

/// Why an Open Record may not start yet. It may start when both are empty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Readiness {
    /// Direct prerequisites that are not Done, by ID. Chains are not followed.
    pub unfinished_prerequisites: Vec<NamedRecord>,
    /// The parent, while it is of a Draft Type and still Open.
    pub open_draft_parent: Option<DraftParent>,
}

/// An Open parent of a Draft Type, which keeps its children from starting.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftParent {
    pub id: u64,
    pub record_type: RecordType,
}

impl Readiness {
    #[must_use]
    pub fn may_start(&self) -> bool {
        self.unfinished_prerequisites.is_empty() && self.open_draft_parent.is_none()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordReadiness {
    pub record: Record,
    pub readiness: Readiness,
}

impl Application {
    /// Lists the Open Records that may start, optionally only those in `scope`, or those that may
    /// not start yet. Each type's Ready Group in its own Scheme Version decides: `work` is always
    /// listed, `hitl` with `include_hitl`, `planning` with `planning`, and `never` never.
    ///
    /// # Errors
    /// Returns a storage or relationship lookup error.
    pub fn ready_records(
        &self,
        scope: Option<ScopeFilter>,
        planning: bool,
        include_hitl: bool,
        blocked: bool,
    ) -> Result<Vec<RecordReadiness>, RegistrationError> {
        let records = self.list_records(scope, Some(RecordStatus::Open), None)?;
        let mut frontier = Vec::new();
        for record in records {
            let included = match record.declared_type.ready() {
                ReadyGroup::Work => true,
                ReadyGroup::Hitl => include_hitl,
                ReadyGroup::Planning => planning,
                ReadyGroup::Never => false,
            };
            if !included {
                continue;
            }
            let readiness = self.records.readiness(record.id)?;
            if blocked || readiness.may_start() {
                frontier.push(RecordReadiness { record, readiness });
            }
        }
        Ok(frontier)
    }
}
