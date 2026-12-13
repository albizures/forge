//! Projects: a Project Id with an optional Remote URL, on the Profile's one board.
//! Records keeps no folder for a Project, never reads git and never infers a Project from a cwd.
use crate::{Application, RegistrationError, ids};

/// A registered Project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Project {
    /// Its Project Id, immutable and unique.
    pub id: String,
    /// A caller-supplied label, stored as typed and never checked against git.
    pub remote_url: Option<String>,
}

/// What registering did: `added` is false when the same facts were registered already, as by an
/// earlier attempt, and nothing changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added<T> {
    pub item: T,
    pub added: bool,
}

/// Durable Project registrations.
#[allow(clippy::missing_errors_doc)]
pub trait ProjectRepository: Send + Sync {
    /// Registers a new Project. An id taken with the same Remote URL is the same Project: that
    /// changes nothing and answers `added: false`. A taken id with another Remote URL is
    /// `project-exists`.
    fn add_project(&self, project: &Project) -> Result<Added<Project>, RegistrationError> {
        let _ = project;
        Err(unsupported())
    }
    /// Lists every Project in id order.
    fn projects(&self) -> Result<Vec<Project>, RegistrationError> {
        Err(unsupported())
    }
    /// Sets or clears the Remote URL, or fails with `project-not-found`; nothing else of a
    /// Project can change.
    fn set_remote_url(
        &self,
        id: &str,
        remote_url: Option<&str>,
    ) -> Result<Project, RegistrationError> {
        let _ = (id, remote_url);
        Err(unsupported())
    }
    /// Removes a Project, refused with `project-in-use` in the same transaction while any Record
    /// has it in its Project Scope.
    fn remove_project(&self, id: &str) -> Result<(), RegistrationError> {
        let _ = id;
        Err(unsupported())
    }
}

fn unsupported() -> RegistrationError {
    RegistrationError::new("unsupported", "Project registration is unavailable")
}

impl Application {
    /// Registers a Project; an exact repeat is a no-op.
    /// # Errors
    /// Returns `invalid-id`, `project-exists` or storage failures.
    pub fn add_project(
        &self,
        id: &str,
        remote_url: Option<&str>,
    ) -> Result<Added<Project>, RegistrationError> {
        ids::check_project_id(id)?;
        self.records.add_project(&Project {
            id: id.into(),
            remote_url: remote_url.map(Into::into),
        })
    }

    /// Lists every Project.
    /// # Errors
    /// Returns storage failures.
    pub fn projects(&self) -> Result<Vec<Project>, RegistrationError> {
        self.records.projects()
    }

    /// Sets the Remote URL, or clears it with `None`.
    /// # Errors
    /// Returns `invalid-id`, `project-not-found` or storage failures.
    pub fn edit_project(
        &self,
        id: &str,
        remote_url: Option<&str>,
    ) -> Result<Project, RegistrationError> {
        ids::check_project_id(id)?;
        self.records.set_remote_url(id, remote_url)
    }

    /// Removes an unused Project.
    /// # Errors
    /// Returns `invalid-id`, `project-not-found`, `project-in-use` or storage failures.
    pub fn remove_project(&self, id: &str) -> Result<(), RegistrationError> {
        ids::check_project_id(id)?;
        self.records.remove_project(id)
    }
}
