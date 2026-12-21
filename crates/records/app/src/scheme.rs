//! Record Schemes: the Record Types, Capabilities and Relationship Kinds of a Board, declared in
//! numbered Scheme Versions (ADR-0018). This module is pure. It reads a Scheme file into a
//! [`SchemeDefinition`], checks a new definition against the earlier versions, writes the
//! canonical JSON that is stored and the canonical TOML that is shown, and answers the questions
//! the rules ask of a version.
//!
//! The Scheme only chooses from what Rust offers: the four [`Behaviour`]s and the closed settings
//! here are fixed, and a Scheme never expresses a rule of its own.
use crate::{RecordRelationshipKind, RecordType, RegistrationError, scheme_versions};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::Arc,
};

mod parse;
mod write;

pub(crate) use parse::is_name;
pub use parse::parse;

/// The only Record Scheme name in v1.
pub const SCHEME_NAME: &str = "default";

/// The Built-in Scheme's version 1 as a readable Scheme file. [`DEFAULT_1_JSON`] is the frozen
/// form that Boards get; a test keeps the two equal.
pub const DEFAULT_1_TOML: &str = include_str!("scheme/default-1.toml");

/// The frozen canonical definition of `default@1`, authoritative for migrated and new Boards.
pub const DEFAULT_1_JSON: &str = include_str!("scheme/default-1.json");

/// Which Scheme Version a Record is pinned to, shown as `default@1`.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct SchemeVersionId {
    pub name: String,
    pub version: u32,
}

impl SchemeVersionId {
    /// `default@1`, which every Board has.
    #[must_use]
    pub fn default_1() -> Self {
        Self {
            name: SCHEME_NAME.into(),
            version: 1,
        }
    }
}

impl fmt::Display for SchemeVersionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}@{}", self.name, self.version)
    }
}

/// A registered Scheme Version: its id and its definition, which the rules always read together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchemeVersion {
    pub id: SchemeVersionId,
    pub definition: Arc<SchemeDefinition>,
}

impl SchemeVersion {
    /// `default@1`, which every Board has.
    #[must_use]
    pub fn default_1() -> Self {
        Self {
            id: SchemeVersionId::default_1(),
            definition: Arc::new(SchemeDefinition::default_1()),
        }
    }

    /// The type `record_type` as this version declares it.
    ///
    /// # Errors
    ///
    /// `unknown-record-type`, naming the version and its types.
    pub fn record_type(
        &self,
        record_type: &RecordType,
    ) -> Result<&RecordTypeDef, RegistrationError> {
        self.definition.record_type(record_type).ok_or_else(|| {
            RegistrationError::new(
                "unknown-record-type",
                format!(
                    "{} has no type {record_type}; its types are {}",
                    self.id,
                    self.definition.type_names().collect::<Vec<_>>().join(", ")
                ),
            )
        })
    }

    /// The Kind `kind` as this version declares it.
    ///
    /// # Errors
    ///
    /// `unknown-kind`, naming the version and its Kinds.
    pub fn kind(&self, kind: &RecordRelationshipKind) -> Result<&KindDef, RegistrationError> {
        self.definition.kind(kind).ok_or_else(|| {
            RegistrationError::new(
                "unknown-kind",
                format!(
                    "{} has no Kind {kind}; its Kinds are {}",
                    self.id,
                    self.definition.kind_names().collect::<Vec<_>>().join(", ")
                ),
            )
        })
    }
}

/// One version of a Record Scheme, as validated and with every default written out.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SchemeDefinition {
    scheme: String,
    types: BTreeMap<String, RecordTypeDef>,
    kinds: BTreeMap<String, KindDef>,
}

/// A Record Type as one Scheme Version declares it: its Capabilities and closed settings.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct RecordTypeDef {
    capabilities: BTreeSet<Capability>,
    projects: ProjectCount,
    ready: ReadyGroup,
    draft: bool,
    parent_required: bool,
}

/// A Relationship Kind: its Behaviour and the type pairs it may join, read from the dependent
/// side. Each Behaviour carries only the pair setting it has.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "behaviour", rename_all = "kebab-case", deny_unknown_fields)]
pub enum KindDef {
    Tree { pairs: Vec<TreePair> },
    Prerequisite { pairs: Vec<PrerequisitePair> },
    Group { pairs: Vec<Pair> },
    Origin { pairs: Vec<Pair> },
}

/// A pair of a `group` or `origin` Kind.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub from: TypeRef,
    pub to: TypeRef,
}

/// A pair of a `tree` Kind. Only a `relink` pair may be related or unrelated after opening.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TreePair {
    pub from: TypeRef,
    pub to: TypeRef,
    pub relink: bool,
}

/// A pair of a `prerequisite` Kind.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PrerequisitePair {
    pub from: TypeRef,
    pub to: TypeRef,
    pub scope: PairScope,
}

/// One side of a pair: a declared Record Type, or `*` for any type.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum TypeRef {
    Any,
    Named(String),
}

/// The four fixed Relationship Behaviours.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Behaviour {
    Tree,
    Prerequisite,
    Group,
    Origin,
}

/// An optional feature a Record Type turns on. Comments are not one: every Record has them.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    Checks,
    Findings,
    Checkout,
}

/// How many Projects a Record Type allows in a Record's Project Scope.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectCount {
    #[default]
    Any,
    AtMostOne,
    One,
}

/// Which listing of `ready` includes a Record Type.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReadyGroup {
    #[default]
    Work,
    Hitl,
    Planning,
    Never,
}

/// What a `prerequisite` pair asks of the Prerequisite Record's Project Scope.
#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum PairScope {
    /// Any Project Scope.
    #[default]
    Any,
    /// The subset rule from the Blocked Record to the Prerequisite Record: the blocked Record's
    /// Project Scope is a subset of the prerequisite's, and not empty when that is not.
    Within,
}

/// One pair of any Kind, with the settings its Behaviour gives it: `relink` is false and `scope`
/// is `any` where the Behaviour has no such setting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PairSettings<'a> {
    pub from: &'a TypeRef,
    pub to: &'a TypeRef,
    pub relink: bool,
    pub scope: PairScope,
}

/// A Kind that allows one (from, to) pair, with the pair settings that apply to it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AllowedKind<'a> {
    pub name: &'a str,
    pub behaviour: Behaviour,
    /// Whether a matching `tree` pair is `relink`; false for every other Behaviour.
    pub relink: bool,
    /// `within` when a matching `prerequisite` pair asks it; `any` for every other Behaviour.
    pub scope: PairScope,
}

/// One reason a Scheme file or definition is refused.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Problem {
    pub word: ProblemWord,
    /// Where in the Scheme file: a key path such as `kinds.child-of.pairs[2].to` (pairs count
    /// from 0), or `line:column` for a TOML syntax error.
    pub location: String,
    pub message: String,
}

/// Every Problem found, in the order the file gives them.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Problems(pub Vec<Problem>);

/// The word that names a [`Problem`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProblemWord {
    UnknownKey,
    InvalidValue,
    MissingKey,
    WrongSchemeName,
    UndeclaredType,
    NameClash,
    KindBehaviourChanged,
    SecondPrerequisiteKind,
    ParentRequiredWithoutTree,
}

impl SchemeDefinition {
    /// The `default@1` definition, from its frozen JSON.
    ///
    /// # Panics
    ///
    /// Never: a test proves the bundled JSON is a valid canonical definition.
    #[must_use]
    pub fn default_1() -> Self {
        Self::from_canonical_json(DEFAULT_1_JSON)
            .expect("the bundled default@1 JSON is a canonical definition")
    }

    /// Reads a stored canonical definition. It is authoritative, so it is read as it is and never
    /// checked again as a Scheme file.
    ///
    /// # Errors
    ///
    /// When the text is not a canonical definition.
    pub fn from_canonical_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// The canonical JSON stored for a Scheme Version, with every default written out.
    ///
    /// # Panics
    ///
    /// Never: the definition holds only maps, strings, booleans and lists.
    #[must_use]
    pub fn to_canonical_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("a definition always serialises");
        text.push('\n');
        text
    }

    /// The canonical Scheme file shown for a Scheme Version: every default written out, types and
    /// Kinds in name order, pairs sorted. Parsing it gives this definition back.
    #[must_use]
    pub fn to_canonical_toml(&self) -> String {
        write::toml(self)
    }

    /// Checks that this definition may be registered after `earlier`, every registered version of
    /// the same Scheme oldest first, so that `earlier[i]` is version `i + 1`.
    ///
    /// A Kind name keeps its Behaviour across every earlier version. Only the last one, the
    /// Current Scheme Version, is compared whole, so an older version's file registers again.
    ///
    /// # Errors
    ///
    /// `scheme-unchanged` when it matches the Current Scheme Version, or `scheme-refused` with
    /// every Kind that changed its Behaviour.
    pub fn check_follows(&self, earlier: &[SchemeDefinition]) -> Result<(), RegistrationError> {
        if let Some(current) = earlier.last()
            && current == self
        {
            return Err(RegistrationError::new(
                "scheme-unchanged",
                format!("matches {}@{}", self.scheme, earlier.len()),
            ));
        }
        let mut problems = Vec::new();
        for (name, kind) in &self.kinds {
            let found = earlier.iter().enumerate().find_map(|(index, version)| {
                let before = version.kinds.get(name)?.behaviour();
                (before != kind.behaviour()).then_some((index + 1, before))
            });
            if let Some((version, before)) = found {
                problems.push(Problem {
                    word: ProblemWord::KindBehaviourChanged,
                    location: format!("kinds.{name}.behaviour"),
                    message: format!(
                        "{name} is {} in {}@{version}, and a Kind keeps its Behaviour",
                        before.as_str(),
                        self.scheme,
                    ),
                });
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(scheme_versions::refused(Problems(problems)))
        }
    }

    /// The Scheme's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.scheme
    }

    /// The Record Type `record_type`, if this version declares it.
    #[must_use]
    pub fn record_type(&self, record_type: &RecordType) -> Option<&RecordTypeDef> {
        self.types.get(record_type.as_str())
    }

    /// Every declared Record Type name, in name order.
    pub fn type_names(&self) -> impl Iterator<Item = &str> {
        self.types.keys().map(String::as_str)
    }

    /// The Kind `kind`, if this version declares it.
    #[must_use]
    pub fn kind(&self, kind: &RecordRelationshipKind) -> Option<&KindDef> {
        self.kinds.get(kind.as_str())
    }

    /// Every declared Kind name, in name order.
    pub fn kind_names(&self) -> impl Iterator<Item = &str> {
        self.kinds.keys().map(String::as_str)
    }

    /// The Kinds that allow a link from a Record of type `from` to one of type `to`, in name
    /// order. When several pairs of one Kind match, it is `relink` if any is, and `within` if any
    /// is.
    #[must_use]
    pub fn kinds_allowing(&self, from: &RecordType, to: &RecordType) -> Vec<AllowedKind<'_>> {
        self.kinds
            .iter()
            .filter_map(|(name, kind)| {
                let matching: Vec<PairSettings<'_>> = kind
                    .pairs()
                    .into_iter()
                    .filter(|pair| pair.from.matches(from) && pair.to.matches(to))
                    .collect();
                let scope = matching.iter().map(|pair| pair.scope).max()?;
                Some(AllowedKind {
                    name,
                    behaviour: kind.behaviour(),
                    relink: matching.iter().any(|pair| pair.relink),
                    scope,
                })
            })
            .collect()
    }
}

impl RecordTypeDef {
    /// The Capabilities this type turns on.
    #[must_use]
    pub fn capabilities(&self) -> &BTreeSet<Capability> {
        &self.capabilities
    }

    /// Whether this type turns `capability` on.
    #[must_use]
    pub fn has(&self, capability: Capability) -> bool {
        self.capabilities.contains(&capability)
    }

    #[must_use]
    pub fn projects(&self) -> ProjectCount {
        self.projects
    }

    #[must_use]
    pub fn ready(&self) -> ReadyGroup {
        self.ready
    }

    /// Whether this is a Draft Type.
    #[must_use]
    pub fn draft(&self) -> bool {
        self.draft
    }

    /// Whether this type is Parent Required.
    #[must_use]
    pub fn parent_required(&self) -> bool {
        self.parent_required
    }
}

impl KindDef {
    #[must_use]
    pub fn behaviour(&self) -> Behaviour {
        match self {
            Self::Tree { .. } => Behaviour::Tree,
            Self::Prerequisite { .. } => Behaviour::Prerequisite,
            Self::Group { .. } => Behaviour::Group,
            Self::Origin { .. } => Behaviour::Origin,
        }
    }

    /// Every pair with its settings, in canonical order.
    #[must_use]
    pub fn pairs(&self) -> Vec<PairSettings<'_>> {
        match self {
            Self::Tree { pairs } => pairs
                .iter()
                .map(|p| PairSettings {
                    from: &p.from,
                    to: &p.to,
                    relink: p.relink,
                    scope: PairScope::Any,
                })
                .collect(),
            Self::Prerequisite { pairs } => pairs
                .iter()
                .map(|p| PairSettings {
                    from: &p.from,
                    to: &p.to,
                    relink: false,
                    scope: p.scope,
                })
                .collect(),
            Self::Group { pairs } | Self::Origin { pairs } => pairs
                .iter()
                .map(|p| PairSettings {
                    from: &p.from,
                    to: &p.to,
                    relink: false,
                    scope: PairScope::Any,
                })
                .collect(),
        }
    }
}

impl TypeRef {
    /// Whether a Record of type `record_type` fits this side of a pair.
    #[must_use]
    pub fn matches(&self, record_type: &RecordType) -> bool {
        self.matches_name(record_type.as_str())
    }

    /// Whether a type named `name` fits this side of a pair.
    pub(crate) fn matches_name(&self, name: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Named(own) => own == name,
        }
    }

    /// The name as a Scheme file writes it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Any => "*",
            Self::Named(name) => name,
        }
    }
}

impl Serialize for TypeRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TypeRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Ok(if name == "*" {
            Self::Any
        } else {
            Self::Named(name)
        })
    }
}

impl Behaviour {
    pub const ALL: [Self; 4] = [Self::Tree, Self::Prerequisite, Self::Group, Self::Origin];

    /// The stored and displayed name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Prerequisite => "prerequisite",
            Self::Group => "group",
            Self::Origin => "origin",
        }
    }

    /// The Behaviour named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|behaviour| behaviour.as_str() == name)
    }
}

impl Capability {
    pub const ALL: [Self; 3] = [Self::Checks, Self::Findings, Self::Checkout];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checks => "checks",
            Self::Findings => "findings",
            Self::Checkout => "checkout",
        }
    }
}

/// The name as people read it: `Checks`, `Findings` or `Checkout`.
impl fmt::Display for Capability {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.as_str();
        let (first, rest) = name.split_at(1);
        write!(formatter, "{}{rest}", first.to_ascii_uppercase())
    }
}

impl ProjectCount {
    pub const ALL: [Self; 3] = [Self::Any, Self::AtMostOne, Self::One];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::AtMostOne => "at-most-one",
            Self::One => "one",
        }
    }
}

impl ReadyGroup {
    pub const ALL: [Self; 4] = [Self::Work, Self::Hitl, Self::Planning, Self::Never];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Hitl => "hitl",
            Self::Planning => "planning",
            Self::Never => "never",
        }
    }
}

impl PairScope {
    pub const ALL: [Self; 2] = [Self::Any, Self::Within];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Within => "within",
        }
    }
}

impl ProblemWord {
    /// The word as users and agents see it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnknownKey => "unknown-key",
            Self::InvalidValue => "invalid-value",
            Self::MissingKey => "missing-key",
            Self::WrongSchemeName => "wrong-scheme-name",
            Self::UndeclaredType => "undeclared-type",
            Self::NameClash => "name-clash",
            Self::KindBehaviourChanged => "kind-behaviour-changed",
            Self::SecondPrerequisiteKind => "second-prerequisite-kind",
            Self::ParentRequiredWithoutTree => "parent-required-without-tree",
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} {} {}",
            self.word.as_str(),
            self.location,
            self.message
        )
    }
}

impl Problems {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Problem> {
        self.0.iter()
    }
}
