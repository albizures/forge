//! Shared prerequisite endpoint policy; adapters do not reinterpret intent.
use crate::{Record, RegistrationError};

/// Validate completion-prerequisite endpoints.
///
/// # Errors
/// Rejects incompatible Record Types or Task-to-Grilling Project Scope.
pub fn validate_endpoints(
    blocked: &Record,
    prerequisite: &Record,
) -> Result<(), RegistrationError> {
    let (blocked_type, prerequisite_type) = (
        blocked.record_type.as_str(),
        prerequisite.record_type.as_str(),
    );
    let eligible = blocked_type == prerequisite_type && matches!(blocked_type, "task" | "spec")
        || blocked_type == "task"
            && prerequisite_type == "grilling"
            && (blocked.project_scope.is_empty() && prerequisite.project_scope.is_empty()
                || blocked.project_scope.len() == 1
                    && prerequisite
                        .project_scope
                        .contains(&blocked.project_scope[0]));
    if eligible {
        Ok(())
    } else {
        Err(RegistrationError::new(
            "invalid-relationship",
            "completion prerequisites require same-type Task or Spec Records, or a Task scoped within a Grilling",
        ))
    }
}
