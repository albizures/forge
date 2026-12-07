//! The real `forge-workspaces` CLI against a real daemon: what an agent, the Operator or a
//! supervisor can observe.
#![cfg(unix)]

mod contract;
mod daemon_status;
mod output;
mod restore;
mod running_daemon;
mod storage;
mod support;
mod transport;
mod unavailable;
mod versions;
mod workspaces;
