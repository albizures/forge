//! Shared dispatch setup over the Workspace `test` and its Project `test/api`.
#![allow(dead_code)] // Each test binary uses the parts it needs.
use forge_app::{
    DispatchWorkspace, RecordRepository, RecordType, WorkspaceDispatchRepository,
    agent_profiles::ResourceCatalog,
    check_templates::{CheckCriterion, TemplateReplacement},
};
use forge_store::SqliteProjectRepository;
use std::path::Path;

/// Writes the profile file `name` in `workspace` and registers it for `kind`.
pub fn register_profile(
    store: &SqliteProjectRepository,
    kind: RecordType,
    operator_home: &Path,
    workspace: &Path,
    name: &str,
    contents: &str,
) -> u32 {
    let path = format!(".agents/profiles/{name}");
    std::fs::create_dir_all(workspace.join(".agents/profiles")).unwrap();
    std::fs::write(workspace.join(&path), contents).unwrap();
    let policy = ResourceCatalog::discover(operator_home, workspace)
        .unwrap()
        .resolve(workspace, &path)
        .unwrap();
    store
        .register_agent_profile("test", kind, &policy)
        .unwrap()
        .revision
}

/// Creates a Check Template of exactly `checks`, in order, each pinned to `profile_revision`.
pub fn pin_checks(store: &SqliteProjectRepository, checks: &[&str], profile_revision: u32) {
    store
        .replace_check_template(
            "test/api",
            &TemplateReplacement {
                expected_version: 0,
                actor: "operator".into(),
                message: "Pin a profile".into(),
                criteria: checks
                    .iter()
                    .map(|name| CheckCriterion {
                        name: (*name).into(),
                        description: (*name).into(),
                        profile_revision: Some(profile_revision),
                    })
                    .collect(),
            },
        )
        .unwrap();
}

/// Binds the Workspace to the provider workspace `id` and returns the provider generation.
pub fn bind_provider(store: &SqliteProjectRepository, id: &str) -> u64 {
    let generation = store
        .workspace_dispatch_configuration("test")
        .unwrap()
        .provider_generation;
    store
        .retain_verified_workspace_binding(
            "test",
            Some(&DispatchWorkspace { id: id.into() }),
            generation,
        )
        .unwrap();
    generation
}
