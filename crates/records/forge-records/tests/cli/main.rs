//! The real `forge-records` CLI against a real daemon: what an agent, the Operator or a
//! supervisor can observe.
#![cfg(unix)]

mod by_id;
mod checkout;
mod contract;
mod daemon_never_starts_work;
mod daemon_status;
mod docs;
mod lifecycle;
mod markers;
mod output;
mod projects;
mod record_contract;
mod record_notes;
mod recursive_help;
mod restore;
mod running_daemon;
mod scope;
mod storage;
mod support;
mod transport;
mod unavailable;
mod versions;
mod waits_for;
mod workspace_records;
mod workspaces;
