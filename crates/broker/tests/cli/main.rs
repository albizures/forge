//! The real `broker` CLI against a real daemon: what an agent or the Operator can observe.
#![cfg(unix)]

mod agents;
mod identity;
mod lost_answers;
mod output;
mod register;
mod running_daemon;
mod storage;
mod support;
mod transport;
mod versions;
