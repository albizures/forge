//! The daemon as a systemd user service: what only the Operator may change.
mod install;
mod systemctl;
mod unit;

pub(crate) use install::install;
pub(crate) use systemctl::Systemctl;

use crate::{
    failure::{Failure, Word},
    identity,
    paths::Env,
};

const UNIT: &str = "broker.service";

/// Shows the daemon's log.
pub(crate) const JOURNAL: &str = "journalctl --user -u broker";

/// Refuses an agent, and a system whose service manager is not systemd.
pub(crate) fn check_caller(command: &str, env: &Env) -> Result<(), Failure> {
    if identity::is_agent(env) {
        return Err(Failure::refused(format!(
            "AI_AGENT is set, and only the Operator may {command} the daemon."
        ))
        .next(format!(
            "tell your user to run forge-broker daemon {command} in a shell of their own."
        )));
    }
    check_system(command, std::env::consts::OS)
}

fn check_system(command: &str, system: &str) -> Result<(), Failure> {
    if system == "linux" {
        return Ok(());
    }
    Err(Failure::new(
        Word::Unsupported,
        format!("forge-broker daemon {command} needs systemd, which {system} does not have."),
    )
    .next("run the daemon in the foreground with forge-broker daemon run."))
}

#[cfg(test)]
mod tests {
    use super::check_system;

    #[test]
    fn only_linux_is_supported() {
        check_system("install", "linux").unwrap();
        let refused = check_system("restart", "macos").unwrap_err();
        assert_eq!(
            refused.to_string(),
            "unsupported: forge-broker daemon restart needs systemd, which macos does not have.\n\
             next: run the daemon in the foreground with forge-broker daemon run."
        );
        assert_eq!(refused.word.exit_code(), 6);
    }
}
