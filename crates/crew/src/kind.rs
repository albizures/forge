//! The Agent Kinds crew starts and the Terminals it shows them in. Adding a Kind is a code change
//! here.
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// A coding-agent program crew starts.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Kind {
    /// Claude Code
    Claude,
    /// Pi
    Pi,
}

/// How an Agent is shown.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Terminal {
    /// In a new herdr tab, where it can wait for more work
    Herdr,
    /// Detached, in the Kind's one-shot mode, with its output in a per-Start log
    Headless,
}

impl Kind {
    pub(crate) const ALL: [Self; 2] = [Self::Claude, Self::Pi];

    /// Its program's name, which is also the name of its launcher.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Pi => "pi",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The variable that names its account folder.
    pub(crate) const fn account_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CONFIG_DIR",
            Self::Pi => "PI_CODING_AGENT_DIR",
        }
    }

    /// The flag for its one-shot mode, which takes the prompt as its value.
    const fn one_shot(self) -> &'static str {
        match self {
            Self::Claude | Self::Pi => "-p",
        }
    }

    /// Its arguments: the native flags, then the prompt, positional for a herdr tab and as the
    /// one-shot flag's value headless. An empty prompt is no positional argument.
    pub(crate) fn arguments(
        self,
        terminal: Terminal,
        flags: &[String],
        prompt: &str,
    ) -> Vec<String> {
        let mut arguments = flags.to_vec();
        match terminal {
            Terminal::Headless => {
                arguments.extend([self.one_shot().to_owned(), prompt.to_owned()]);
            }
            Terminal::Herdr if prompt.is_empty() => {}
            Terminal::Herdr => arguments.push(prompt.to_owned()),
        }
        arguments
    }

    /// Finds its program on a `PATH`, passing over crew's own launchers: any candidate that is
    /// this very binary.
    pub(crate) fn find(self, path: Option<&OsStr>) -> Option<PathBuf> {
        let own = std::env::current_exe().and_then(fs::canonicalize).ok();
        std::env::split_paths(path?)
            .filter(|directory| directory.is_absolute())
            .map(|directory| directory.join(self.name()))
            .find(|candidate| is_executable(candidate) && fs::canonicalize(candidate).ok() != own)
    }
}

impl Terminal {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Herdr => "herdr",
            Self::Headless => "headless",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        [Self::Herdr, Self::Headless]
            .into_iter()
            .find(|terminal| terminal.name() == name)
    }
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::{Kind, Terminal};

    #[test]
    fn the_prompt_follows_the_native_flags() {
        let flags = ["--model".to_owned(), "sonnet".to_owned()];
        assert_eq!(
            Kind::Claude.arguments(Terminal::Headless, &flags, "a\nb"),
            ["--model", "sonnet", "-p", "a\nb"]
        );
        assert_eq!(Kind::Pi.arguments(Terminal::Headless, &[], ""), ["-p", ""]);
        assert_eq!(
            Kind::Pi.arguments(Terminal::Herdr, &flags, "go"),
            ["--model", "sonnet", "go"]
        );
        assert_eq!(
            Kind::Claude.arguments(Terminal::Herdr, &flags, ""),
            ["--model", "sonnet"]
        );
    }
}
