//! Projects: a Slug in one Workspace with an optional Remote URL, named by a Project Reference.
//! Records keeps no folder for a Project, never reads git and never infers a Project from a cwd.
use crate::{Added, Application, RegistrationError, ids};

/// A Project registered in a Workspace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Project {
    /// Immutable owning Workspace.
    pub workspace_id: String,
    /// Immutable Slug, unique within the owning Workspace.
    pub slug: String,
    /// A caller-supplied label, stored as typed and never checked against git.
    pub remote_url: Option<String>,
}

impl Project {
    /// The Project Reference, `<workspace-id>/<slug>`, that Project Scope carries.
    #[must_use]
    pub fn reference(&self) -> String {
        format!("{}/{}", self.workspace_id, self.slug)
    }
}

/// An unambiguous Project Reference, rendered as `<workspace>/<slug>`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectReference {
    pub workspace_id: String,
    pub slug: String,
}

impl ProjectReference {
    /// Constructs a qualified immutable identity.
    /// # Errors
    /// Returns `invalid-project-reference` for an invalid Workspace Id or Slug.
    pub fn new(workspace_id: &str, slug: &str) -> Result<Self, RegistrationError> {
        if !ids::is_valid_id(workspace_id) || !ids::is_valid_id(slug) {
            return Err(invalid_reference(&format!("{workspace_id}/{slug}")));
        }
        Ok(Self {
            workspace_id: workspace_id.into(),
            slug: slug.into(),
        })
    }

    /// Parses a qualified reference without inferring a Workspace from process state.
    /// # Errors
    /// Returns `invalid-project-reference` for anything but `<workspace>/<slug>`.
    pub fn parse(value: &str) -> Result<Self, RegistrationError> {
        let (workspace, slug) = value
            .split_once('/')
            .ok_or_else(|| invalid_reference(value))?;
        Self::new(workspace, slug).map_err(|_| invalid_reference(value))
    }

    #[must_use]
    pub fn qualified(&self) -> String {
        format!("{}/{}", self.workspace_id, self.slug)
    }
}

fn invalid_reference(value: &str) -> RegistrationError {
    RegistrationError::new(
        "invalid-project-reference",
        format!(
            "{value:?} is no Project Reference: name a Project <workspace>/<slug>, or by its Slug in the selected Workspace"
        ),
    )
}

/// Durable Project registrations, partitioned by Workspace.
#[allow(clippy::missing_errors_doc)]
pub trait ProjectRepository: Send + Sync {
    /// Returns a registered Project, or `project-not-found`.
    fn project(&self, reference: &ProjectReference) -> Result<Project, RegistrationError>;
    /// Registers a new Project. A Slug taken in the Workspace by the same Remote URL is the same
    /// Project: that changes nothing and answers `added: false`. A taken Slug with another
    /// Remote URL is `project-exists`.
    fn add_project(&self, project: &Project) -> Result<Added<Project>, RegistrationError> {
        let _ = project;
        Err(unsupported())
    }
    /// Lists one Workspace's Projects in Slug order.
    fn projects(&self, workspace: &str) -> Result<Vec<Project>, RegistrationError> {
        let _ = workspace;
        Err(unsupported())
    }
    /// Sets or clears the Remote URL; nothing else of a Project can change.
    fn set_remote_url(
        &self,
        reference: &ProjectReference,
        remote_url: Option<&str>,
    ) -> Result<Project, RegistrationError> {
        let _ = (reference, remote_url);
        Err(unsupported())
    }
    /// Removes a Project, refused with `project-in-use` in the same transaction while any Record
    /// has it in its Project Scope.
    fn remove_project(&self, reference: &ProjectReference) -> Result<(), RegistrationError> {
        let _ = reference;
        Err(unsupported())
    }
}

fn unsupported() -> RegistrationError {
    RegistrationError::new("unsupported", "Project registration is unavailable")
}

impl Application {
    /// Registers `slug` in `workspace`; an exact repeat is a no-op.
    /// # Errors
    /// Returns `invalid-id`, `unknown-workspace`, `project-exists` or storage failures.
    pub fn add_project(
        &self,
        workspace: &str,
        slug: &str,
        remote_url: Option<&str>,
    ) -> Result<Added<Project>, RegistrationError> {
        ids::check_slug(slug)?;
        self.records.add_project(&Project {
            workspace_id: self.workspace(workspace)?.id,
            slug: slug.into(),
            remote_url: remote_url.map(Into::into),
        })
    }

    /// Lists a Workspace's Projects.
    /// # Errors
    /// Returns `unknown-workspace` or storage failures.
    pub fn projects(&self, workspace: &str) -> Result<Vec<Project>, RegistrationError> {
        self.records.projects(&self.workspace(workspace)?.id)
    }

    /// Resolves a Project for the scope of a Record in `workspace`: a qualified reference must
    /// name `workspace`, a bare Slug is in it. Never inferred from a folder.
    /// # Errors
    /// Returns `cross-workspace-record` for a Project of another Workspace, since a Record's
    /// Projects share its Workspace; invalid references or `project-not-found`.
    pub fn select_record_project(
        &self,
        workspace: &str,
        project: &str,
    ) -> Result<Project, RegistrationError> {
        let reference = project_reference(workspace, project).map_err(|error| {
            if error.code == "workspace-conflict" {
                RegistrationError::new(
                    "cross-workspace-record",
                    format!(
                        "Project `{project}` is not in Workspace `{workspace}`; a Record's Projects share its Workspace"
                    ),
                )
            } else {
                error
            }
        })?;
        self.records.project(&reference)
    }

    /// Sets the Remote URL, or clears it with `None`.
    /// # Errors
    /// Returns `workspace-conflict`, reference, `project-not-found` or storage failures.
    pub fn edit_project(
        &self,
        workspace: &str,
        project: &str,
        remote_url: Option<&str>,
    ) -> Result<Project, RegistrationError> {
        self.records
            .set_remote_url(&project_reference(workspace, project)?, remote_url)
    }

    /// Removes an unused Project and returns its reference.
    /// # Errors
    /// Returns `workspace-conflict`, reference, `project-not-found`, `project-in-use` or storage
    /// failures.
    pub fn remove_project(
        &self,
        workspace: &str,
        project: &str,
    ) -> Result<ProjectReference, RegistrationError> {
        let reference = project_reference(workspace, project)?;
        self.records.remove_project(&reference)?;
        Ok(reference)
    }
}

/// A qualified reference names its own Workspace, which must be `workspace`; a bare Slug is in
/// `workspace`.
fn project_reference(
    workspace: &str,
    project: &str,
) -> Result<ProjectReference, RegistrationError> {
    if !project.contains('/') {
        return ProjectReference::new(workspace, project);
    }
    let reference = ProjectReference::parse(project)?;
    if reference.workspace_id != workspace {
        return Err(RegistrationError::new(
            "workspace-conflict",
            format!(
                "Project `{project}` is not in the selected Workspace `{workspace}`; Workspace selectors must agree"
            ),
        ));
    }
    Ok(reference)
}
