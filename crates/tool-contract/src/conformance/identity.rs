//! The identity checks: valid, named after the binary, of this contract version, and stable.

use std::path::Path;
use std::time::Duration;

use super::{Evidence, Failure, Rule, file_name};
use crate::client::{self, IdentityError};
use crate::{CONTRACT_VERSION, Identity, ToolName};

/// How long one `contract identity` run may take.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Checks the identity rules and returns the identity and the Tool Name.
pub(super) fn check(binary: &Path) -> Result<(Identity, ToolName), Failure> {
    let first = client::identity_output(binary, TIMEOUT).map_err(|error| match error {
        IdentityError::UnsupportedContract { found } => contract_mismatch(found),
        other => failure(Rule::IdentityIsJson, other),
    })?;
    let identity = first.identity;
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
    let second = client::identity_output(binary, TIMEOUT)
        .map_err(|error| failure(Rule::IdentityIsStable, error))?;
    if first.stdout != second.stdout {
        return Err(Failure::new(
            Rule::IdentityIsStable,
            Evidence::Mismatch {
                expected: first.stdout,
                found: second.stdout,
            },
        ));
    }
    Ok((identity, name))
}

/// The failure of `rule` for a run that gave no identity.
fn failure(rule: Rule, error: IdentityError) -> Failure {
    let evidence = match error {
        IdentityError::Failed(exit) => Evidence::Exit(exit),
        other => Evidence::Other(other.to_string()),
    };
    Failure::new(rule, evidence)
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
