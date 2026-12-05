//! The Forge Tool Contract's values and types.
//!
//! `docs/tool-contract.md` is the normative text; this crate implements it. Where the two
//! disagree, one has a bug, and both are fixed in the same change.

use std::time::Duration;

/// The Tool Contract version this crate implements.
pub const CONTRACT_VERSION: u32 = 1;

/// The path of the status query, sent as `GET` on the Tool's socket.
pub const STATUS_PATH: &str = "/contract/status";

/// The exit code of `daemon run` when restarting cannot help: a failed migration or a refused
/// store. No other case and no other command uses it.
pub const NEEDS_OPERATOR_EXIT_CODE: i32 = 8;

/// How long a Tool has, from SIGTERM or SIGINT, to stop and exit 0.
pub const STOP_DEADLINE: Duration = Duration::from_secs(30);

/// The longest socket path a Tool binds, in bytes (the 108-byte `sun_path` limit less its NUL).
/// A longer path is an ordinary failure before bind, never truncated.
pub const SOCKET_PATH_MAX_BYTES: usize = 107;

pub mod client;
#[cfg(feature = "conformance")]
pub mod conformance;
mod tool_name;
mod wire;

pub use tool_name::{ToolName, ToolNameError};
pub use wire::{Identity, Status};
