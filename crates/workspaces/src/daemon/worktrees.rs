//! Creating, inspecting and listing Managed Worktrees. A create runs in the mutation lane: its
//! row is committed before git runs, git runs outside every transaction, and the row then moves
//! on with what git did. A create that did not finish is repaired by the next.
use super::{Shared, select};
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind},
    layout, linked,
    paths::printable,
    repositories, safety,
    store::{Begun, Registration, Stored},
    wire::{
        workspace::Workspace,
        worktree::{
            CreateWorktree, HookSucceeded, ListWorktrees, SetupHook, ShowWorktree, State, Worktree,
            WorktreeCreated, WorktreeList,
        },
    },
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(super) fn create(
    shared: &Shared,
    request: &CreateWorktree,
) -> Result<WorktreeCreated, Failure> {
    let id = Id::parse(Kind::Worktree, &request.id)?;
    let project = select::project(shared, &request.scope, &request.project)?;
    let repository = repository(&project)?;
    linked::check_branch(&shared.git, &repository, &request.branch)?;
    if let Some(base) = &request.base {
        linked::check_base(base)?;
    }
    let _lane = shared.mutation_lane();
    let root = PathBuf::from(&project.workspace.root);
    let path = layout::check(&root, &project.slug, &id)?;
    let wanted = Wanted {
        branch: &request.branch,
        base: request.base.as_deref(),
    };
    match shared
        .store
        .worktree(&project.workspace, &project.slug, &id)?
    {
        None => make(shared, &project, &id, &repository, &path, &wanted),
        Some(state @ (State::Ready | State::HookPending)) => {
            existing(shared, &project, &id, state, (&repository, &path), &wanted)
        }
        Some(state @ (State::Creating | State::CleanupRequired)) => {
            repair(shared, &project, &id, &repository, state, &wanted)
        }
    }
}

/// Records that the Setup Hook of a `hook-pending` Managed Worktree succeeded, where the caller
/// ran it.
pub(super) fn hook_succeeded(
    shared: &Shared,
    request: &HookSucceeded,
) -> Result<Worktree, Failure> {
    let id = Id::parse(Kind::Worktree, &request.id)?;
    let project = select::project(shared, &request.scope, &request.project)?;
    let _lane = shared.mutation_lane();
    let (workspace, slug) = (&project.workspace, &project.slug);
    let reference = reference(workspace, slug);
    match shared.store.worktree(workspace, slug, &id)? {
        Some(State::HookPending) => {
            shared
                .store
                .move_worktree(workspace, slug, &id, State::HookPending, State::Ready)?;
            tracing::info!(workspace = %workspace.id, project = %slug, worktree = %id, "setup hook succeeded");
        }
        // Moved already, by this report sent before.
        Some(State::Ready) => {}
        Some(state) => {
            return Err(Failure::refused(format!(
                "the Managed Worktree {reference} {id} is {}, not hook-pending, so its Setup Hook cannot have succeeded in it.",
                state.text()
            )));
        }
        None => {
            return Err(Failure::new(
                Word::UnknownWorktree,
                format!("the Project {reference} has no Managed Worktree {id}."),
            ));
        }
    }
    let repository = present_repository(&project.workspace, &project.repository);
    Ok(shown(
        shared,
        &Stored {
            workspace: project.workspace,
            slug: project.slug,
            id,
            state: State::Ready,
        },
        repository.as_deref(),
    ))
}

pub(super) fn info(shared: &Shared, request: &ShowWorktree) -> Result<Worktree, Failure> {
    let id = Id::parse(Kind::Worktree, &request.id)?;
    let project = select::project(shared, &request.scope, &request.project)?;
    let Some(state) = shared
        .store
        .worktree(&project.workspace, &project.slug, &id)?
    else {
        return Err(unknown(&project, &id));
    };
    let repository = present_repository(&project.workspace, &project.repository);
    Ok(shown(
        shared,
        &Stored {
            workspace: project.workspace,
            slug: project.slug,
            id,
            state,
        },
        repository.as_deref(),
    ))
}

pub(super) fn list(shared: &Shared, request: &ListWorktrees) -> Result<WorktreeList, Failure> {
    let (workspace, slug) = match &request.project {
        Some(selector) => {
            let project = select::project(shared, &request.scope, selector)?;
            (project.workspace, Some(project.slug))
        }
        None => (select::workspace(shared, &request.scope)?, None),
    };
    let repositories: BTreeMap<Id, Option<PathBuf>> = shared
        .store
        .projects(&workspace)?
        .into_iter()
        .map(|project| {
            let repository = present_repository(&workspace, &project.repository);
            (project.slug, repository)
        })
        .collect();
    let worktrees = shared
        .store
        .worktrees(&workspace, slug.as_ref())?
        .iter()
        .map(|stored| {
            let repository = repositories.get(&stored.slug).cloned().flatten();
            shown(shared, stored, repository.as_deref())
        })
        .collect();
    Ok(WorktreeList {
        workspace: workspace.id,
        worktrees,
    })
}

/// What a create asks for.
pub(super) struct Wanted<'a> {
    pub(super) branch: &'a str,
    pub(super) base: Option<&'a str>,
}

/// Makes a Managed Worktree that has no row: the branch and base rules, the layout, a committed
/// `creating` row, then git.
fn make(
    shared: &Shared,
    project: &Registration,
    id: &Id,
    repository: &Path,
    path: &Path,
    wanted: &Wanted<'_>,
) -> Result<WorktreeCreated, Failure> {
    let reference = reference(&project.workspace, &project.slug);
    if std::fs::symlink_metadata(path).is_ok() {
        return Err(Failure::new(
            Word::WorktreePathOccupied,
            format!(
                "{} already holds something, and the Project {reference} has no Managed Worktree {id} there.",
                printable(&path.display().to_string())
            ),
        )
        // Adopting a linked worktree found there is recover's job.
        .hint(format!("forge-workspaces worktree recover {reference} {id}")));
    }
    branch_rules(shared, repository, wanted)?;
    let root = Path::new(&project.workspace.root);
    layout::prepare(root, &project.slug)?;
    // What was just made is checked as what was there.
    layout::check(root, &project.slug, id)?;
    if shared.store.begin_worktree(project, id)? != Begun::New {
        return Err(Failure::refused(format!(
            "the Managed Worktree {reference} {id} appeared while this ran. Run it again."
        )));
    }
    run_git(shared, project, id, repository, path, wanted)
}

/// Repairs a Managed Worktree whose create did not finish, `cleanup-required` after a failed git
/// step or `creating` after a crash: deletes what is left at its fixed path and git's
/// registration of it, then starts again.
fn repair(
    shared: &Shared,
    project: &Registration,
    id: &Id,
    repository: &Path,
    state: State,
    wanted: &Wanted<'_>,
) -> Result<WorktreeCreated, Failure> {
    branch_rules(shared, repository, wanted)?;
    let root = Path::new(&project.workspace.root);
    layout::prepare(root, &project.slug)?;
    linked::discard(&shared.git, Some(repository), root, &project.slug, id)?;
    // A crash from here on leaves it `creating`, which the next create repairs the same way.
    if state == State::CleanupRequired {
        shared.store.move_worktree(
            &project.workspace,
            &project.slug,
            id,
            State::CleanupRequired,
            State::Creating,
        )?;
    }
    tracing::info!(workspace = %project.workspace.id, project = %project.slug, worktree = %id, "repairing an unfinished create");
    let path = layout::check(root, &project.slug, id)?;
    run_git(shared, project, id, repository, &path, wanted)
}

/// Refuses `--base` for a branch that exists, and a new branch without one.
fn branch_rules(shared: &Shared, repository: &Path, wanted: &Wanted<'_>) -> Result<(), Failure> {
    let exists = linked::branch_exists(&shared.git, repository, wanted.branch)?;
    match (exists, wanted.base) {
        (true, Some(_)) => Err(base_for_existing(wanted.branch)),
        (false, None) => Err(Failure::new(
            Word::BaseRequired,
            format!(
                "the branch {} does not exist, so --base must say what it starts from.",
                printable(wanted.branch)
            ),
        )),
        _ => Ok(()),
    }
}

/// Runs `git worktree add` for a Managed Worktree whose row is `creating`, and moves the row on
/// with what git did: `cleanup-required` if it failed.
fn run_git(
    shared: &Shared,
    project: &Registration,
    id: &Id,
    repository: &Path,
    path: &Path,
    wanted: &Wanted<'_>,
) -> Result<WorktreeCreated, Failure> {
    let reference = reference(&project.workspace, &project.slug);
    let added = linked::add(&shared.git, repository, path, wanted.branch, wanted.base);
    let said = match added {
        Ok(Ok(())) => None,
        Ok(Err(said)) => Some(said),
        Err(failure) => Some(failure.message),
    };
    let (workspace, slug) = (&project.workspace, &project.slug);
    if let Some(said) = said {
        if let Err(failure) =
            shared
                .store
                .move_worktree(workspace, slug, id, State::Creating, State::CleanupRequired)
        {
            tracing::error!(
                result = failure.word.text(),
                "a failed create was not recorded"
            );
        }
        return Err(Failure::new(
            Word::GitFailed,
            format!(
                "git could not make the Managed Worktree {reference} {id}. git said: {}",
                printable(&said)
            ),
        ));
    }
    let state = if project.setup_hook.is_some() {
        State::HookPending
    } else {
        State::Ready
    };
    shared
        .store
        .move_worktree(workspace, slug, id, State::Creating, state)?;
    tracing::info!(workspace = %workspace.id, project = %slug, worktree = %id, "worktree created");
    Ok(WorktreeCreated {
        worktree: shown(
            shared,
            &Stored {
                workspace: workspace.clone(),
                slug: slug.clone(),
                id: id.clone(),
                state,
            },
            Some(repository),
        ),
        new: true,
        setup_hook: setup_hook(project, id, repository, path, wanted),
    })
}

/// A rerun on a Managed Worktree git has made: unchanged if it has the branch at its HEAD. A
/// `hook-pending` one is answered with its Setup Hook to run again, with the rerun's branch and
/// base, or becomes `ready` if its Project no longer has one.
fn existing(
    shared: &Shared,
    project: &Registration,
    id: &Id,
    state: State,
    (repository, path): (&Path, &Path),
    wanted: &Wanted<'_>,
) -> Result<WorktreeCreated, Failure> {
    let root = Path::new(&project.workspace.root);
    // Rewrites the `.gitignore` if it went missing.
    layout::prepare(root, &project.slug)?;
    let head = linked::branch(&shared.git, path);
    if head.as_deref() != Some(wanted.branch) {
        let has = head.map_or_else(
            || "no branch".to_owned(),
            |head| format!("the branch {}", printable(&head)),
        );
        let reference = reference(&project.workspace, &project.slug);
        return Err(Failure::new(
            Word::BranchMismatch,
            format!(
                "the Managed Worktree {reference} {id} has {has} at its HEAD, not {}.",
                printable(wanted.branch)
            ),
        )
        .hint(format!("forge-workspaces worktree info {reference} {id}")));
    }
    let (state, setup_hook) = match state {
        State::HookPending => {
            if let Some(hook) = setup_hook(project, id, repository, path, wanted) {
                (state, Some(hook))
            } else {
                // Its Project's hook was cleared since: nothing is left to run.
                let (workspace, slug) = (&project.workspace, &project.slug);
                shared.store.move_worktree(
                    workspace,
                    slug,
                    id,
                    State::HookPending,
                    State::Ready,
                )?;
                tracing::info!(workspace = %workspace.id, project = %slug, worktree = %id, "worktree ready without a setup hook");
                (State::Ready, None)
            }
        }
        _ if wanted.base.is_some() => return Err(base_for_existing(wanted.branch)),
        _ => (state, None),
    };
    Ok(WorktreeCreated {
        worktree: shown(
            shared,
            &Stored {
                workspace: project.workspace.clone(),
                slug: project.slug.clone(),
                id: id.clone(),
                state,
            },
            present_repository(&project.workspace, &project.repository).as_deref(),
        ),
        new: false,
        setup_hook,
    })
}

/// The Project's Setup Hook, if it has one, with the variables it runs with in this worktree.
pub(super) fn setup_hook(
    project: &Registration,
    id: &Id,
    repository: &Path,
    path: &Path,
    wanted: &Wanted<'_>,
) -> Option<SetupHook> {
    let command = project.setup_hook.clone()?;
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let variables = [
        ("WORKSPACE", project.workspace.id.to_string()),
        ("PROJECT", reference(&project.workspace, &project.slug)),
        ("SLUG", project.slug.to_string()),
        ("WORKTREE_ID", id.to_string()),
        ("WORKTREE_PATH", text(path)),
        ("REPOSITORY_PATH", text(repository)),
        ("BRANCH", wanted.branch.to_owned()),
        ("BASE", wanted.base.unwrap_or_default().to_owned()),
    ]
    .into_iter()
    .map(|(name, value)| (format!("FORGE_WORKSPACES_{name}"), value))
    .collect::<BTreeMap<_, _>>();
    Some(SetupHook { command, variables })
}

fn base_for_existing(branch: &str) -> Failure {
    Failure::new(
        Word::BranchExists,
        format!(
            "the branch {} exists and is checked out as it is, so --base cannot be given. Leave out --base.",
            printable(branch)
        ),
    )
}

/// The Project's Repository, refused if it is gone.
pub(super) fn repository(project: &Registration) -> Result<PathBuf, Failure> {
    let path = repositories::absolute(&project.workspace.root, &project.repository);
    if !repositories::is_present(Path::new(&path)) {
        return Err(Failure::new(
            Word::RepositoryMissing,
            format!(
                "the Repository of the Project {} is missing from {}, so no Managed Worktree can be made from it.",
                reference(&project.workspace, &project.slug),
                printable(&path)
            ),
        ));
    }
    Ok(PathBuf::from(path))
}

/// The Project has no Managed Worktree with this Worktree Id.
pub(super) fn unknown(project: &Registration, id: &Id) -> Failure {
    let reference = reference(&project.workspace, &project.slug);
    Failure::new(
        Word::UnknownWorktree,
        format!("the Project {reference} has no Managed Worktree {id}."),
    )
    .hint(format!(
        "forge-workspaces worktree list --project {reference}"
    ))
}

pub(super) fn reference(workspace: &Workspace, slug: &Id) -> String {
    format!("{}/{slug}", workspace.id)
}

/// The Repository of a Project, if it is still there.
pub(super) fn present_repository(workspace: &Workspace, relative: &str) -> Option<PathBuf> {
    let path = PathBuf::from(repositories::absolute(&workspace.root, relative));
    repositories::is_present(&path).then_some(path)
}

/// A Managed Worktree as its caller sees it, with its branch and safety assessed now. The
/// Repository is its Project's, none if missing.
pub(super) fn shown(shared: &Shared, stored: &Stored, repository: Option<&Path>) -> Worktree {
    let root = Path::new(&stored.workspace.root);
    let path = layout::worktree_path(root, &stored.slug, &stored.id);
    Worktree {
        project: reference(&stored.workspace, &stored.slug),
        workspace: stored.workspace.id.clone(),
        slug: stored.slug.clone(),
        id: stored.id.clone(),
        branch: linked::branch(&shared.git, &path),
        path: path.to_string_lossy().into_owned(),
        state: stored.state,
        safety: safety::assess(&shared.git, root, &stored.slug, &stored.id, repository),
    }
}
