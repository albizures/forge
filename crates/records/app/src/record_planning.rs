//! Workflow Readiness: whether an Open Record may start. `start` and `ready` give the
//! same answer because both read the repository's `readiness`.
use crate::{Application, Record, RecordStatus, RecordType, RegistrationError, ScopeFilter};

/// Why an Open Record may not start yet. It may start when both are empty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Readiness {
    /// Direct prerequisites that are not Done, by ID. Chains are not followed.
    pub blocked_by: Vec<u64>,
    /// The parent Spec, while it is Open and so still a draft.
    pub open_parent_spec: Option<u64>,
}

impl Readiness {
    #[must_use]
    pub fn may_start(&self) -> bool {
        self.blocked_by.is_empty() && self.open_parent_spec.is_none()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordReadiness {
    pub record: Record,
    pub readiness: Readiness,
}

impl Application {
    /// Lists the selected Workspace's Open Records that may start, optionally only those in
    /// `scope`, including planning and human-in-the-loop Records, or those that may not start yet.
    /// Generic Records are never listed.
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
            let included = match record.record_type {
                RecordType::Task => true,
                RecordType::Grilling => include_hitl,
                RecordType::Spec | RecordType::Wayfinder | RecordType::Initiative => planning,
                RecordType::Generic => false,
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
