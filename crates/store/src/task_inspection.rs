//! Bounded read-only activity projection. No provider/resource identities leave storage.
use super::{SqliteProjectRepository, load_record, storage_error};
use forge_app::{RegistrationError, task_inspection::TaskActivity};

impl SqliteProjectRepository {
    pub(super) fn inspect_task_activity(
        &self,
        record_id: u64,
    ) -> Result<TaskActivity, RegistrationError> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Project storage lock is poisoned"))?;
        let tx = connection.transaction().map_err(storage_error)?;
        load_record(&tx, record_id)?;
        let stack = super::stacks::load(&tx, record_id)?
            .map(|stack| {
                let mut inspection = forge_app::task_inspection::StackInspection {
                    predecessor: stack.predecessor,
                    expected_commit: stack.base_commit,
                    verified_predecessor_commit: None,
                    problem: None,
                };
                if let Some(predecessor) = stack.predecessor {
                    let observed = super::stacks::load(&tx, predecessor)?.map(|previous| {
                        let work = super::outcomes::state(&tx, predecessor)?;
                        previous.verified_commit(&work).map(str::to_owned)
                    });
                    match observed {
                        Some(Ok(commit)) => {
                            if inspection
                                .expected_commit
                                .as_ref()
                                .is_some_and(|expected| expected != &commit)
                            {
                                inspection.problem = Some(
                                    "prepared input differs from verified predecessor result"
                                        .into(),
                                );
                            }
                            inspection.verified_predecessor_commit = Some(commit);
                        }
                        Some(Err(error)) => inspection.problem = Some(error.message),
                        None => {
                            inspection.problem =
                                Some("predecessor Stack evidence is absent".into());
                        }
                    }
                }
                Ok::<_, RegistrationError>(inspection)
            })
            .transpose()?;
        tx.commit().map_err(storage_error)?;
        Ok(TaskActivity { stack })
    }
}
