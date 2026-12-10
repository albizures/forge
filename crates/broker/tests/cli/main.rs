//! The real `broker` CLI against a real daemon: what an agent or the Operator can observe.
#![cfg(unix)]

mod agents;
mod block;
mod calls;
mod contract;
mod conversations;
mod daemon;
mod daemon_status;
mod ended;
mod ended_reports;
mod guide;
mod herdr_failures;
mod history;
mod identity;
mod inbox;
mod lost_answers;
mod no_session;
mod output;
mod read;
mod reclaim;
mod register;
mod restore;
mod restricted;
mod retire;
mod retired;
mod route;
mod running_daemon;
mod send;
#[cfg(target_os = "linux")]
mod spawn;
#[cfg(target_os = "linux")]
mod spawn_failed;
#[cfg(target_os = "linux")]
mod spawn_hidden;
#[cfg(target_os = "linux")]
mod spawn_operator;
#[cfg(target_os = "linux")]
mod spawn_prompt;
#[cfg(target_os = "linux")]
mod spawn_refused;
#[cfg(target_os = "linux")]
mod spawn_replace;
#[cfg(target_os = "linux")]
mod spawn_result;
#[cfg(target_os = "linux")]
mod spawn_storage;
#[cfg(target_os = "linux")]
mod spawn_trust;
#[cfg(target_os = "linux")]
mod spawn_uncertain;
mod storage;
mod support;
mod takeover;
mod token_messaging;
mod token_register;
mod transport;
mod trust;
mod versions;
mod wait_ended;
mod wait_hints;
mod wait_identity;
mod wait_problems;
mod wait_restarts;
mod wait_timeouts;
mod waiters;
mod waiting;
