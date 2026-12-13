//! forge-memory: the Tool that keeps Memories, the provisional facts that agents learn in one
//! session and need in later ones, and the Projects they apply to.
//!
//! [`run`] is the CLI and [`Daemon`] the daemon; the binary only connects them to the process.
#![cfg(unix)]

mod build;
mod cli;
mod client;
mod clock;
mod daemon;
mod failure;
mod ids;
mod index;
mod limits;
mod memory;
mod paths;
mod store;
mod wire;

pub use build::Build;
pub use cli::{Invocation, run};
pub use clock::Clock;
pub use daemon::{Daemon, DaemonConfig};
pub use failure::{Failure, Word};
pub use limits::Limits;
