//! The real `forge-crew` CLI against a real daemon: what an agent, the Operator or a supervisor can
//! observe.
#![cfg(unix)]

mod contract;
mod daemon_status;
mod identity;
mod observe_stop;
mod observe_stop_herdr;
mod running_daemon;
mod start_headless;
mod start_herdr;
mod start_rules;
mod start_states;
mod start_workshop;
mod start_workshop_herdr;
mod support;
mod unavailable;
mod up;
mod versions;
