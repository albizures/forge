//! `forge-fixture`, the fixture Tool: implements the whole Tool Contract over a toy store, so
//! forgeup's tests can prove it without a real Tool. Tests steer each build through a trailer
//! appended to the executable (see `trailer.rs`).

mod daemon;
mod restore;
mod store;
mod trailer;

use std::env;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use forge_tool_contract::{CONTRACT_VERSION, Identity};

use trailer::Build;

/// The fixture's Tool Name.
const NAME: &str = "fixture";

/// Exit code of a command given the wrong arguments.
const USAGE: u8 = 2;

fn main() -> ExitCode {
    let build = match env::current_exe().and_then(|exe| Build::of(&exe)) {
        Ok(build) => build,
        Err(error) => {
            eprintln!("forge-fixture: cannot read this build's trailer: {error}");
            return ExitCode::FAILURE;
        }
    };
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["contract", "identity"] => print_identity(&build),
        ["daemon", "run", "--dir", dir] => daemon::run(Path::new(dir), &build),
        ["contract", "restore", "--dir", dir] => restore::run(Path::new(dir), &build),
        _ => {
            eprintln!(
                "usage: forge-fixture contract identity | daemon run --dir <dir> | contract restore --dir <dir>"
            );
            ExitCode::from(USAGE)
        }
    }
}

/// This build's identity.
fn identity(build: &Build) -> Identity {
    Identity {
        name: NAME.to_owned(),
        version: build.version.clone(),
        commit: build.commit.clone(),
        dirty: build.dirty,
        contract: CONTRACT_VERSION,
    }
}

fn print_identity(build: &Build) -> ExitCode {
    let json = serde_json::to_string(&identity(build)).expect("an identity serializes");
    match writeln!(std::io::stdout(), "{json}") {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
