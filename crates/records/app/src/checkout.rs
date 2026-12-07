//! A Task's Checkout: where its work happens, as a Machine and the canonical path of a folder on
//! it. Records stores and reports it, and never creates, checks or compares what it names.
use crate::{Record, RecordStatus, RecordType, RegistrationError};

/// A Machine and a path on it. Both are opaque: records never interprets or compares them
/// beyond equality of the whole value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Checkout {
    /// A label naming the computer, by default its short host name.
    pub machine: String,
    /// The canonical absolute path of a folder on that Machine.
    pub path: String,
}

/// A wanted change to a Task's Checkout.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckoutChange {
    /// The new Checkout, or none to clear it.
    pub to: Option<Checkout>,
    /// Whether a different Checkout may be replaced.
    pub replace: bool,
    /// For a set, the Workspace of the Workspace Marker above the path, which must be the Task's.
    pub marker_workspace: Option<String>,
}

/// A Task after a Checkout change, and whether anything changed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckoutChanged {
    pub record: Record,
    pub changed: bool,
}

impl CheckoutChange {
    /// Whether `record` should change, by the rules a Checkout keeps: Tasks only, in the
    /// Workspace of the marker, while Open or In Progress; the same value again changes nothing;
    /// a different value needs `replace`; clearing nothing changes nothing.
    ///
    /// # Errors
    /// `checkout-not-task`, `checkout-other-workspace`, `record-done` or `checkout-exists`.
    pub fn applies_to(&self, record: &Record) -> Result<bool, RegistrationError> {
        let id = record.id;
        if record.record_type != RecordType::Task {
            return Err(RegistrationError::new(
                "checkout-not-task",
                format!(
                    "Record {id} is a {}; only a Task holds a Checkout",
                    type_name(record.record_type)
                ),
            ));
        }
        if let Some(marker) = self
            .marker_workspace
            .as_deref()
            .filter(|marker| *marker != record.workspace_id)
        {
            return Err(RegistrationError::new(
                "checkout-other-workspace",
                format!(
                    "the path is linked to Workspace {marker}, but Task {id} belongs to Workspace {}",
                    record.workspace_id
                ),
            ));
        }
        if record.status == RecordStatus::Done {
            return Err(RegistrationError::new(
                "record-done",
                format!("Task {id} is Done; reopen it to change its Checkout"),
            ));
        }
        match (&record.checkout, &self.to) {
            (current, wanted) if current == wanted => Ok(false),
            (Some(current), Some(_)) if !self.replace => Err(RegistrationError::new(
                "checkout-exists",
                format!(
                    "Task {id} already has the Checkout {} {}; pass --replace to change it",
                    current.machine, current.path
                ),
            )),
            _ => Ok(true),
        }
    }
}

/// Checks a Checkout's own shape: a non-blank Machine and an absolute path. The path is a
/// string only; nothing looks at the filesystem.
///
/// # Errors
/// `invalid-machine` or `invalid-path`.
pub(crate) fn check(checkout: &Checkout) -> Result<(), RegistrationError> {
    if checkout.machine.trim().is_empty() {
        return Err(RegistrationError::new(
            "invalid-machine",
            "a Checkout's Machine must not be blank",
        ));
    }
    if !checkout.path.starts_with('/') {
        return Err(RegistrationError::new(
            "invalid-path",
            format!(
                "a Checkout's path must be absolute, not {:?}",
                checkout.path
            ),
        ));
    }
    Ok(())
}

fn type_name(record_type: RecordType) -> &'static str {
    match record_type {
        RecordType::Generic => "generic Record",
        RecordType::Spec => "Spec",
        RecordType::Task => "Task",
        RecordType::Wayfinder => "Wayfinder",
        RecordType::Grilling => "Grilling",
        RecordType::Initiative => "Initiative",
    }
}
