//! The real `forge-records` CLI against a real daemon: what an agent, the Operator or a
//! supervisor can observe.
#![cfg(unix)]

mod contract;
mod daemon_never_starts_work;
mod daemon_status;
mod lifecycle;
mod output;
mod record_contract;
mod record_notes;
mod recursive_help;
mod restore;
mod running_daemon;
mod storage;
mod support;
mod transport;
mod unavailable;
mod versions;
mod waits_for;
mod workspace_guide;
mod workspace_projects;
mod workspace_records;
mod workspaces;
