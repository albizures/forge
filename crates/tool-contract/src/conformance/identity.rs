//! The identity checks: valid, named after the binary, of this contract version, and stable.

use std::path::Path;
use std::time::Duration;

use super::{Evidence, Failure, Rule, file_name};
use crate::client::{self, IdentityError, process};
use crate::{CONTRACT_VERSION, Identity, ToolName};

/// How long one `contract identity` run may take.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Checks the identity rules and returns the identity and the Tool Name.
pub(super) fn check(binary: &Path) -> Result<(Identity, ToolName), Failure> {
    let identity = client::identity(binary, TIMEOUT).map_err(|error| match error {
        IdentityError::UnsupportedContract { found } => contract_mismatch(found),
        IdentityError::Failed(exit) => Failure::new(Rule::IdentityIsJson, Evidence::Exit(exit)),
        other => Failure::new(Rule::IdentityIsJson, Evidence::Other(other.to_string())),
    })?;
    let name = ToolName::new(&identity.name).map_err(|error| {
        Failure::new(
            Rule::IdentityName,
            Evidence::Other(format!("`name` {:?}: {error}", identity.name)),
        )
    })?;
    let program = name.program_name();
    let found = file_name(binary);
    if found != program {
        return Err(Failure::new(
            Rule::IdentityName,
            Evidence::Mismatch {
                expected: program,
                found,
            },
        ));
    }
    let first = output(binary)?;
    let second = output(binary)?;
    if first != second {
        return Err(Failure::new(
            Rule::IdentityIsStable,
            Evidence::Mismatch {
                expected: first,
                found: second,
            },
        ));
    }
    Ok((identity, name))
}

/// What one `contract identity` run prints on stdout.
fn output(binary: &Path) -> Result<String, Failure> {
    let args = ["contract".as_ref(), "identity".as_ref()];
    let finished = process::run(binary, &args, TIMEOUT).map_err(|error| {
        let evidence = match error {
            process::RunError::Spawn(error) => {
                format!("could not run `contract identity`: {error}")
            }
            process::RunError::TimedOut(timeout) => {
                format!("`contract identity` gave no answer within {timeout:?} and was killed")
            }
        };
        Failure::new(Rule::IdentityIsStable, Evidence::Other(evidence))
    })?;
    if !finished.status.success() {
        return Err(Failure::new(
            Rule::IdentityIsStable,
            Evidence::Exit(finished.into()),
        ));
    }
    Ok(String::from_utf8_lossy(&finished.stdout).into_owned())
}

/// The failure of an identity naming contract version `found`.
fn contract_mismatch(found: u32) -> Failure {
    Failure::new(
        Rule::IdentityContract,
        Evidence::Mismatch {
            expected: CONTRACT_VERSION.to_string(),
            found: found.to_string(),
        },
    )
}
