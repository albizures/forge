//! Registering and inspecting the Scheme Versions of a Board (ADR-0018). The user registers a
//! Scheme file's text; Forge parses it, checks it against the earlier versions and numbers it.
use crate::{
    Application, RegistrationError,
    scheme::{self, Problems, SchemeDefinition, SchemeVersionId},
};

/// A Scheme Version as `scheme list` shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchemeVersionListing {
    pub id: SchemeVersionId,
    /// UTC, as ISO 8601.
    pub registered_at: String,
    /// Whether Forge built it in, so that it has no Scheme file.
    pub built_in: bool,
    /// Whether it is the Current Scheme Version.
    pub current: bool,
    /// How many Records pinned to it are not Done.
    pub open_records: u64,
}

/// A Scheme Version as `scheme show` shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredSchemeVersion {
    pub id: SchemeVersionId,
    /// UTC, as ISO 8601.
    pub registered_at: String,
    /// Whether it is the Current Scheme Version.
    pub current: bool,
    /// The stored canonical definition, authoritative for what the version means.
    pub definition: SchemeDefinition,
    /// The registered file's text word for word; `None` for a built-in version.
    pub source: Option<String>,
}

impl StoredSchemeVersion {
    /// Whether Forge built it in, so that it has no Scheme file.
    #[must_use]
    pub fn built_in(&self) -> bool {
        self.source.is_none()
    }

    /// The canonical Scheme file, after a header line naming the version, when it was
    /// registered, and whether it is built in or current.
    #[must_use]
    pub fn canonical_toml(&self) -> String {
        let mut header = format!("{}, registered {}", self.id, minutes(&self.registered_at));
        for marker in markers(self.built_in(), self.current) {
            header.push_str(", ");
            header.push_str(marker);
        }
        self.definition.to_canonical_toml(&header)
    }
}

/// `built-in` and `current`, those that hold.
#[must_use]
pub fn markers(built_in: bool, current: bool) -> Vec<&'static str> {
    [(built_in, "built-in"), (current, "current")]
        .into_iter()
        .filter_map(|(holds, marker)| holds.then_some(marker))
        .collect()
}

/// A stored registration time to the minute: `2026-12-22T14:30Z`.
#[must_use]
pub fn minutes(registered_at: &str) -> String {
    match registered_at.get(..16) {
        Some(minute) if registered_at.ends_with('Z') => format!("{minute}Z"),
        _ => registered_at.to_owned(),
    }
}

/// The refusal of a Scheme file, carrying every Problem found.
#[must_use]
pub fn refused(problems: Problems) -> RegistrationError {
    let count = problems.0.len();
    let noun = if count == 1 { "problem" } else { "problems" };
    RegistrationError::new(
        "scheme-refused",
        format!("nothing was registered, because of {count} {noun}"),
    )
    .with_problems(problems)
}

/// The refusal of a file whose definition matches the Current Scheme Version.
#[must_use]
pub fn unchanged(message: &str) -> RegistrationError {
    RegistrationError::new("scheme-unchanged", message)
}

impl Application {
    /// Registers a Scheme file's text as the next Scheme Version, or, with `commit` false, checks
    /// it and says which version it would become.
    ///
    /// # Errors
    ///
    /// `scheme-refused` with every Problem, `scheme-unchanged`, or a storage error.
    pub fn register_scheme(
        &self,
        text: &str,
        commit: bool,
    ) -> Result<SchemeVersionId, RegistrationError> {
        let definition = scheme::parse(text).map_err(refused)?;
        self.records.register_scheme(&definition, text, commit)
    }

    /// Every registered Scheme Version, oldest first.
    ///
    /// # Errors
    ///
    /// Returns a storage error.
    pub fn scheme_versions(&self) -> Result<Vec<SchemeVersionListing>, RegistrationError> {
        self.records.scheme_versions()
    }

    /// One Scheme Version, the Current Scheme Version when `version` is `None`.
    ///
    /// # Errors
    ///
    /// `unknown-scheme-version`, or a storage error.
    pub fn scheme_version(
        &self,
        name: &str,
        version: Option<u32>,
    ) -> Result<StoredSchemeVersion, RegistrationError> {
        self.records.scheme_version(name, version)
    }
}
