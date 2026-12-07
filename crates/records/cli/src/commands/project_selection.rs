//! Resolve user-facing Project selectors once, before any mutating request.
use super::{Command, GrillingCommand, RecordCommand, SpecCommand, TaskCommand, WayfinderCommand};
use crate::{Caller, failure::Failure, requests::request_select_project};

pub(super) async fn qualify(command: &mut Command, caller: &Caller<'_>) -> Result<(), Failure> {
    let projects: Vec<&mut String> = match command {
        Command::Spec {
            command: SpecCommand::Open(args),
        } => vec![&mut args.project],
        Command::Wayfinder {
            command: WayfinderCommand::Open(args),
        } => args.project.iter_mut().collect(),
        Command::Grilling {
            command: GrillingCommand::Open(args),
        } => args.project.iter_mut().flatten().collect(),
        Command::Task {
            command: TaskCommand::Open(args),
        } => args.project.iter_mut().collect(),
        Command::Task {
            command: TaskCommand::UnderWayfinder(args),
        } => args.project.iter_mut().collect(),
        Command::Record {
            command: RecordCommand::Open(args),
        } => args.project.iter_mut().collect(),
        Command::Record {
            command: RecordCommand::List(args),
        } => args.project.iter_mut().collect(),
        _ => return Ok(()),
    };
    if projects.is_empty() {
        return Ok(());
    }
    let client = caller.client()?;
    let cwd = caller.cwd()?;
    // Resolve every selector before the command is executed, so a rejected scope
    // cannot leave a partially applied mutation behind.
    for project in projects {
        *project = request_select_project(
            &client,
            &cwd,
            caller.workspace.clone(),
            Some(project.clone()),
        )
        .await?
        .reference;
    }
    Ok(())
}
