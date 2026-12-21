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
}

/// Whether a registration is kept, or only checked and rolled back.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Registration {
    Commit,
    CheckOnly,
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

impl Application {
    /// Registers a Scheme file's text as the next Scheme Version.
    ///
    /// # Errors
    ///
    /// `scheme-refused` with every Problem, `scheme-unchanged`, or a storage error.
    pub fn register_scheme(&self, text: &str) -> Result<SchemeVersionId, RegistrationError> {
        self.registration(text, Registration::Commit)
    }

    /// Runs every check [`Self::register_scheme`] runs, and says which version the text would
    /// become, registering nothing.
    ///
    /// # Errors
    ///
    /// As [`Self::register_scheme`].
    pub fn check_scheme(&self, text: &str) -> Result<SchemeVersionId, RegistrationError> {
        self.registration(text, Registration::CheckOnly)
    }

    fn registration(
        &self,
        text: &str,
        registration: Registration,
    ) -> Result<SchemeVersionId, RegistrationError> {
        let definition = scheme::parse(text).map_err(refused)?;
        self.records
            .register_scheme(&definition, text, registration)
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
