//! The real `broker` CLI against a real daemon: what an agent or the Operator can observe.
#![cfg(unix)]

mod agents;
mod conversations;
mod daemon_install;
mod daemon_restart;
mod daemon_status;
mod history;
mod identity;
mod inbox;
mod lost_answers;
mod output;
mod read;
mod register;
mod running_daemon;
mod send;
mod storage;
mod support;
mod takeover;
mod transport;
mod versions;
