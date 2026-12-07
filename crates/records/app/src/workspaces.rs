//! Workspaces: ids that partition Records and group Projects, with no root, no display name and
//! no machine-local facts. The CLI chooses one; the daemon is told which.
use crate::{Application, RegistrationError, ids};

/// A registered Workspace: its Workspace Id alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub id: String,
}

/// What registering did: `added` is false when the same facts were registered already, as by an
/// earlier attempt, and nothing changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added<T> {
    pub item: T,
    pub added: bool,
}

/// Durable Workspace registrations. Ids are unique and immutable.
pub trait WorkspaceRepository: Send + Sync {
    /// Registers an id. An id registered already is the same Workspace, since an id is all of
    /// one: that changes nothing and answers `added: false`.
    /// # Errors
    /// Returns storage errors.
    fn create_workspace(&self, id: &str) -> Result<Added<Workspace>, RegistrationError>;
    /// Returns a registered Workspace.
    /// # Errors
    /// Returns `unknown-workspace` or storage errors.
    fn workspace(&self, id: &str) -> Result<Workspace, RegistrationError>;
    /// Lists registrations in id order.
    /// # Errors
    /// Returns storage errors.
    fn workspaces(&self) -> Result<Vec<Workspace>, RegistrationError>;
    /// Removes a Workspace with its Projects, refused with `workspace-in-use` in the same
    /// transaction while any Record belongs to it.
    /// # Errors
    /// Returns `unknown-workspace`, `workspace-in-use` or storage errors.
    fn remove_workspace(&self, id: &str) -> Result<(), RegistrationError>;
}

impl Application {
    #[must_use]
    pub fn with_workspace_repository(mut self, repository: Box<dyn WorkspaceRepository>) -> Self {
        self.workspaces = Some(repository);
        self
    }

    fn workspace_repository(&self) -> Result<&dyn WorkspaceRepository, RegistrationError> {
        self.workspaces.as_deref().ok_or_else(|| {
            RegistrationError::new(
                "workspace-unavailable",
                "Workspace storage is not configured",
            )
        })
    }

    /// Registers a Workspace by its id; a repeat is a no-op.
    /// # Errors
    /// Returns `invalid-id` or storage errors.
    pub fn create_workspace(&self, id: &str) -> Result<Added<Workspace>, RegistrationError> {
        ids::check_workspace_id(id)?;
        self.workspace_repository()?.create_workspace(id)
    }
    /// Returns a Workspace by id.
    /// # Errors
    /// Returns `unknown-workspace` or storage errors.
    pub fn workspace(&self, id: &str) -> Result<Workspace, RegistrationError> {
        self.workspace_repository()?.workspace(id)
    }
    /// Lists every Workspace.
    /// # Errors
    /// Returns storage errors.
    pub fn workspaces(&self) -> Result<Vec<Workspace>, RegistrationError> {
        self.workspace_repository()?.workspaces()
    }
    /// Removes a Workspace and its Projects while no Record belongs to it.
    /// # Errors
    /// Returns `unknown-workspace`, `workspace-in-use` or storage errors.
    pub fn remove_workspace(&self, id: &str) -> Result<(), RegistrationError> {
        self.workspace_repository()?.remove_workspace(id)
    }
}
