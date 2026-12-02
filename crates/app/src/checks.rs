//! Checks: optional, immutable notes recording one named pass or fail judgement on a
//! Record. They never refuse or change any operation.
use crate::{Application, RegistrationError};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Fail,
}

impl Verdict {
    /// The stored and displayed name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
        }
    }

    /// The Verdict named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Pass, Self::Fail]
            .into_iter()
            .find(|verdict| verdict.as_str() == name)
    }
}

/// Rejects a given but blank author.
pub(crate) fn author_is_blank(author: Option<&str>) -> bool {
    author.is_some_and(|a| a.trim().is_empty())
}

/// A plain name and value kept from history, such as a migrated Check's commit.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Label {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub id: u64,
    pub record_id: u64,
    pub name: String,
    pub verdict: Verdict,
    pub message: String,
    pub author: Option<String>,
    pub created_at_millis: u64,
    /// Plain labels kept by the upgrade; empty for new Checks.
    pub labels: Vec<Label>,
    /// A migrated Check whose verdict a past invalidation cancelled.
    pub invalidated: bool,
    /// Migrated Checks cannot be deleted.
    pub migrated: bool,
}

/// The current verdict of one Check name: the newest Check of that name, compared
/// trimmed and ignoring case. `verdict` is absent when that Check was invalidated.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CurrentVerdict {
    pub name: String,
    pub verdict: Option<Verdict>,
    pub check_id: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NewCheck {
    pub name: String,
    pub verdict: Verdict,
    pub message: String,
    #[serde(default)]
    pub author: Option<String>,
}

impl NewCheck {
    /// # Errors
    /// Rejects a blank name, text or author.
    pub fn validate(&self) -> Result<(), RegistrationError> {
        if self.name.trim().is_empty()
            || self.message.trim().is_empty()
            || author_is_blank(self.author.as_deref())
        {
            return Err(RegistrationError::new(
                "invalid-check",
                "a Check needs a nonblank name and text, and an author, if given, must be nonblank",
            ));
        }
        Ok(())
    }
}

/// The key under which Check names are compared.
#[must_use]
pub fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The current verdict per name, in name order, from a Record's Checks in any order.
#[must_use]
pub fn current_verdicts(checks: &[Check]) -> Vec<CurrentVerdict> {
    let mut newest = std::collections::BTreeMap::<String, &Check>::new();
    for check in checks {
        let entry = newest.entry(name_key(&check.name)).or_insert(check);
        if check.id > entry.id {
            *entry = check;
        }
    }
    newest
        .into_values()
        .map(|check| CurrentVerdict {
            name: check.name.trim().to_owned(),
            verdict: (!check.invalidated).then_some(check.verdict),
            check_id: check.id,
        })
        .collect()
}

impl Application {
    /// Add a Check to any Record, at any status.
    ///
    /// # Errors
    /// Rejects invalid input, a Record outside the Workspace or storage failures.
    pub fn add_check(&self, record: u64, input: &NewCheck) -> Result<Check, RegistrationError> {
        input.validate()?;
        self.records.add_check(record, input)
    }

    /// Delete a Check added by mistake, leaving a content-free Update.
    ///
    /// # Errors
    /// Rejects a missing or migrated Check, or storage failures.
    pub fn delete_check(&self, check: u64) -> Result<Check, RegistrationError> {
        self.records.delete_check(check)
    }

    /// A Record's Checks, newest first.
    ///
    /// # Errors
    /// Rejects a Record outside the Workspace or storage failures.
    pub fn list_checks(&self, record: u64) -> Result<Vec<Check>, RegistrationError> {
        self.records.list_checks(record)
    }
}
