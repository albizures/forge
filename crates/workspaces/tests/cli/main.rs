//! The real `forge-workspaces` CLI against a real daemon: what an agent, the Operator or a
//! supervisor can observe.
#![cfg(unix)]

mod contract;
mod daemon_status;
mod docs;
mod doctor;
mod existing;
mod here;
mod moves;
mod output;
mod project_links;
mod projects;
mod recover;
mod repairs;
mod restore;
mod root_links;
mod running_daemon;
mod safety;
mod selectors;
mod setup_hooks;
mod storage;
mod support;
mod transport;
mod unavailable;
mod versions;
mod workspaces;
mod worktrees;
