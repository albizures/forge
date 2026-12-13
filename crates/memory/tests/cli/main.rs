//! The real `forge-memory` CLI against a real daemon: what an agent, the Operator or a
//! supervisor can observe.
#![cfg(unix)]

mod contract;
mod daemon_status;
mod docs;
mod index;
mod memories;
mod output;
mod projects;
mod restore;
mod running_daemon;
mod session_start;
mod storage;
mod support;
mod transport;
mod unavailable;
mod versions;
