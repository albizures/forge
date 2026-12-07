//! The real `forge-records` CLI against a real daemon: what an agent, the Operator or a
//! supervisor can observe.
#![cfg(unix)]

mod daemon_never_starts_work;
mod lifecycle;
mod record_contract;
mod record_notes;
mod recursive_help;
mod support;
mod waits_for;
mod workspace_guide;
mod workspace_projects;
mod workspace_records;
mod workspaces;
