//! Projects: a Slug in one Workspace with an optional Remote URL, named by a Project Reference.
//! Records keeps no folder for a Project, never reads git and never infers a Project from a cwd.
use crate::{Application, RegistrationError, ids};
use std::path::Path;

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
        if workspace_id.is_empty()
            || !workspace_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
            || !ids::follows_the_rule(slug)
        {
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

/// Refuses a canonical Workspace root that lies in, or is, any folder named `.forge`, so Forge's
/// own folders are never registered. Callers resolve symlinks first.
/// # Errors
/// Returns `reserved-root` naming the root.
pub fn refuse_forge_folder(root: &Path, what: &str) -> Result<(), RegistrationError> {
    if root
        .components()
        .any(|component| component.as_os_str() == ".forge")
    {
        return Err(RegistrationError::new(
            "reserved-root",
            format!(
                "{what} `{}` lies under a folder named .forge, which holds Forge's own files",
                root.display()
            ),
        ));
    }
    Ok(())
}

/// Durable Project registrations, partitioned by Workspace.
#[allow(clippy::missing_errors_doc)]
pub trait ProjectRepository: Send + Sync {
    /// Returns a registered Project, or `project-not-found`.
    fn project(&self, reference: &ProjectReference) -> Result<Project, RegistrationError>;
    /// Registers a new Project; a taken Slug in the Workspace is `project-exists`.
    fn add_project(&self, project: &Project) -> Result<Project, RegistrationError> {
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
    /// Registers `slug` in the selected Workspace.
    /// # Errors
    /// Returns selection, `invalid-id`, `project-exists` or storage failures.
    pub fn add_project(
        &self,
        workspace: Option<&str>,
        slug: &str,
        remote_url: Option<&str>,
        cwd: &Path,
    ) -> Result<Project, RegistrationError> {
        ids::check_slug(slug)?;
        let workspace = self.select_workspace(workspace, None, cwd)?;
        self.records.add_project(&Project {
            workspace_id: workspace.id,
            slug: slug.into(),
            remote_url: remote_url.map(Into::into),
        })
    }

    /// Lists the selected Workspace's Projects.
    /// # Errors
    /// Returns selection or storage failures.
    pub fn projects(
        &self,
        workspace: Option<&str>,
        cwd: &Path,
    ) -> Result<Vec<Project>, RegistrationError> {
        let workspace = self.select_workspace(workspace, None, cwd)?;
        self.records.projects(&workspace.id)
    }

    /// Resolves a Project: a qualified reference names its Workspace, a bare Slug is in the
    /// selected Workspace. Never inferred from the cwd's folder.
    /// # Errors
    /// Returns conflicting selectors, missing selection, invalid references or `project-not-found`.
    pub fn select_project(
        &self,
        workspace: Option<&str>,
        project: &str,
        cwd: &Path,
    ) -> Result<Project, RegistrationError> {
        let reference = self.project_reference(workspace, project, cwd)?;
        self.records.project(&reference)
    }

    /// Sets the Remote URL, or clears it with `None`.
    /// # Errors
    /// Returns selection, reference, `project-not-found` or storage failures.
    pub fn edit_project(
        &self,
        workspace: Option<&str>,
        project: &str,
        remote_url: Option<&str>,
        cwd: &Path,
    ) -> Result<Project, RegistrationError> {
        let reference = self.project_reference(workspace, project, cwd)?;
        self.records.set_remote_url(&reference, remote_url)
    }

    /// Removes an unused Project and returns its reference.
    /// # Errors
    /// Returns selection, reference, `project-not-found`, `project-in-use` or storage failures.
    pub fn remove_project(
        &self,
        workspace: Option<&str>,
        project: &str,
        cwd: &Path,
    ) -> Result<ProjectReference, RegistrationError> {
        let reference = self.project_reference(workspace, project, cwd)?;
        self.records.remove_project(&reference)?;
        Ok(reference)
    }

    /// A qualified reference names its own Workspace, which must agree with `--workspace`;
    /// a bare Slug is in the selected Workspace.
    fn project_reference(
        &self,
        workspace: Option<&str>,
        project: &str,
        cwd: &Path,
    ) -> Result<ProjectReference, RegistrationError> {
        let qualified = project
            .contains('/')
            .then(|| ProjectReference::parse(project))
            .transpose()?;
        let selected = self.select_workspace(
            workspace,
            qualified
                .as_ref()
                .map(|reference| reference.workspace_id.as_str()),
            cwd,
        )?;
        qualified.map_or_else(|| ProjectReference::new(&selected.id, project), Ok)
    }
}
