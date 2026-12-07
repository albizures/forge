//! Findings: optional notes describing one problem on a Record, Open or Resolved, with an
//! append-only activity history. They never refuse or change any operation.
use crate::{
    Application, RegistrationError,
    checks::{Label, author_is_blank},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FindingState {
    Open,
    Resolved,
}

impl FindingState {
    /// The stored name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Resolved => "resolved",
        }
    }

    /// The state named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Open, Self::Resolved]
            .into_iter()
            .find(|state| state.as_str() == name)
    }

    /// The activity that moves a Finding into this state.
    #[must_use]
    pub fn entering_action(self) -> FindingAction {
        match self {
            Self::Open => FindingAction::Reopen,
            Self::Resolved => FindingAction::Resolve,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FindingAction {
    Raise,
    Resolve,
    Reopen,
    /// A migrated activity that changed no state; its old action name is a label.
    Note,
}

impl FindingAction {
    /// The stored name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Raise => "raise",
            Self::Resolve => "resolve",
            Self::Reopen => "reopen",
            Self::Note => "note",
        }
    }

    /// The action named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Raise, Self::Resolve, Self::Reopen, Self::Note]
            .into_iter()
            .find(|action| action.as_str() == name)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FindingActivity {
    pub id: u64,
    pub finding_id: u64,
    pub action: FindingAction,
    pub message: String,
    pub author: Option<String>,
    pub created_at_millis: u64,
    pub labels: Vec<Label>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub id: u64,
    pub record_id: u64,
    pub state: FindingState,
    /// The text it was raised with.
    pub message: String,
    pub author: Option<String>,
    pub created_at_millis: u64,
    /// Plain labels kept by the upgrade; empty for new Findings.
    pub labels: Vec<Label>,
    /// A migrated Resolved Finding cannot be reopened.
    pub migrated: bool,
    /// Newest first.
    pub activities: Vec<FindingActivity>,
}

/// Text and optional author for raising, resolving or reopening a Finding.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FindingNote {
    pub message: String,
    #[serde(default)]
    pub author: Option<String>,
}

impl FindingNote {
    /// # Errors
    /// Rejects blank text or a blank author.
    pub fn validate(&self) -> Result<(), RegistrationError> {
        if self.message.trim().is_empty() || author_is_blank(self.author.as_deref()) {
            return Err(RegistrationError::new(
                "invalid-finding",
                "a Finding needs nonblank text, and an author, if given, must be nonblank",
            ));
        }
        Ok(())
    }
}

impl Application {
    /// Raise a Finding on any Record, at any status.
    ///
    /// # Errors
    /// Rejects invalid input, a Record outside the Workspace or storage failures.
    pub fn raise_finding(
        &self,
        record: u64,
        input: &FindingNote,
    ) -> Result<Finding, RegistrationError> {
        input.validate()?;
        self.records.raise_finding(record, input)
    }

    /// Resolve an Open Finding, or reopen a Resolved one, with an explanation.
    ///
    /// # Errors
    /// Rejects invalid input, a Finding already in `to`, reopening a migrated Finding,
    /// or storage failures.
    pub fn change_finding(
        &self,
        finding: u64,
        to: FindingState,
        input: &FindingNote,
    ) -> Result<Finding, RegistrationError> {
        input.validate()?;
        self.records.change_finding(finding, to, input)
    }

    /// A Record's Findings, newest first, each with its activities.
    ///
    /// # Errors
    /// Rejects a Record outside the Workspace or storage failures.
    pub fn list_findings(
        &self,
        record: u64,
        open_only: bool,
    ) -> Result<Vec<Finding>, RegistrationError> {
        let mut findings = self.records.list_findings(record)?;
        if open_only {
            findings.retain(|f| f.state == FindingState::Open);
        }
        Ok(findings)
    }

    /// The open Finding count and the current verdict per Check name.
    ///
    /// # Errors
    /// Rejects a Record outside the Workspace or storage failures.
    pub fn record_notes(&self, record: u64) -> Result<RecordNotes, RegistrationError> {
        Ok(RecordNotes {
            open_findings: self
                .list_findings(record, true)?
                .len()
                .try_into()
                .unwrap_or(u64::MAX),
            checks: crate::checks::current_verdicts(&self.list_checks(record)?),
        })
    }
}

/// What `record show` and the browser say about a Record's notes.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct RecordNotes {
    pub open_findings: u64,
    pub checks: Vec<crate::checks::CurrentVerdict>,
}
