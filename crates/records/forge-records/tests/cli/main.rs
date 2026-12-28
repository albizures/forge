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
mod migration;
mod named_links;
mod one_board;
mod output;
mod projects;
mod record_contract;
mod record_notes;
mod record_open;
mod record_projects;
mod record_types;
mod recursive_help;
mod relate_kinds;
mod restore;
mod running_daemon;
mod schemes;
mod scope;
mod storage;
mod support;
mod transport;
mod unavailable;
mod updates;
mod versions;
mod waits_for;
