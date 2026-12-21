//! Reading a Scheme file. The document is walked key by key with `toml_edit`, as crew and the
//! broker read their config, so that every problem is collected with its location instead of
//! stopping at the first.
use super::{
    Behaviour, Capability, KindDef, Pair, PairScope, PrerequisitePair, Problem, ProblemWord,
    Problems, ProjectCount, ReadyGroup, RecordTypeDef, SCHEME_NAME, SchemeDefinition, TreePair,
    TypeRef,
};
use std::collections::BTreeSet;
use toml_edit::{Item, TableLike, Value};

/// Reads a Scheme file into its definition, or returns every problem in it. A TOML syntax error
/// is returned alone, located by line and column.
///
/// # Errors
///
/// The [`Problems`] that refuse the file, never empty.
pub fn parse(text: &str) -> Result<SchemeDefinition, Problems> {
    let document = toml_edit::Document::parse(text).map_err(|error| syntax(text, &error))?;
    let mut walk = Walk::default();
    let root = document.as_table();
    let mut scheme = None;
    let (mut types, mut kinds) = (None, Vec::new());
    for (key, item) in root {
        match key {
            "scheme" => scheme = walk.scheme(item),
            "types" => types = Some(walk.types(item)),
            "kinds" => kinds = walk.kinds(item),
            _ => walk.unknown(key),
        }
    }
    if root.get("scheme").is_none() {
        walk.problem(
            ProblemWord::MissingKey,
            "scheme",
            "names no Scheme; write scheme = \"default\"",
        );
    }
    let types = types.unwrap_or_default();
    if types.is_empty() && !walk.types_invalid {
        walk.problem(
            ProblemWord::MissingKey,
            "types",
            "declares no Record Type; a Scheme Version needs at least one",
        );
    }
    walk.cross_check(&types, &kinds);
    if !walk.problems.is_empty() {
        return Err(Problems(walk.problems));
    }
    Ok(SchemeDefinition {
        scheme: scheme.unwrap_or_else(|| SCHEME_NAME.to_owned()),
        types: types
            .into_iter()
            .filter_map(|(name, definition)| Some((name, definition?)))
            .collect(),
        kinds: kinds
            .into_iter()
            .filter_map(|kind| Some((kind.name, kind.definition?)))
            .collect(),
    })
}

/// A TOML syntax error, located by its 1-based line and column.
fn syntax(text: &str, error: &toml_edit::TomlError) -> Problems {
    let offset = error.span().map_or(0, |span| span.start).min(text.len());
    let before = text.get(..offset).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit_once('\n')
        .map_or(before, |(_, last)| last)
        .chars()
        .count()
        + 1;
    let message = error.message().trim().to_owned();
    Problems(vec![Problem {
        word: ProblemWord::InvalidValue,
        location: format!("{line}:{column}"),
        message: format!("is not TOML: {message}"),
    }])
}

/// A Kind as read, kept in file order for the checks across Kinds.
struct ReadKind {
    name: String,
    behaviour: Option<Behaviour>,
    /// Each pair with its index in the file, for locations.
    pairs: Vec<(usize, TypeRef, TypeRef)>,
    /// `None` when the Kind has problems of its own.
    definition: Option<KindDef>,
}

#[derive(Default)]
struct Walk {
    problems: Vec<Problem>,
    /// Whether `types` was there but not a table, already reported.
    types_invalid: bool,
}

impl Walk {
    fn problem(&mut self, word: ProblemWord, location: &str, message: impl Into<String>) {
        self.problems.push(Problem {
            word,
            location: location.to_owned(),
            message: message.into(),
        });
    }

    fn unknown(&mut self, location: &str) {
        self.problem(
            ProblemWord::UnknownKey,
            location,
            "is not a key of a Scheme file",
        );
    }

    fn scheme(&mut self, item: &Item) -> Option<String> {
        let Some(name) = item.as_str() else {
            self.problem(ProblemWord::InvalidValue, "scheme", "is not text");
            return None;
        };
        if name != SCHEME_NAME {
            self.problem(
                ProblemWord::WrongSchemeName,
                "scheme",
                format!("is \"{name}\", and a Board's only Scheme is \"{SCHEME_NAME}\""),
            );
            return None;
        }
        Some(name.to_owned())
    }

    /// Every type the file declares, with its definition when it has no problems of its own.
    fn types(&mut self, item: &Item) -> Vec<(String, Option<RecordTypeDef>)> {
        let Some(table) = item.as_table_like() else {
            self.types_invalid = true;
            self.problem(ProblemWord::InvalidValue, "types", "is not a table");
            return Vec::new();
        };
        let mut types = Vec::new();
        for (name, item) in table.iter() {
            let location = format!("types.{name}");
            self.name(&location, name);
            let definition = if let Some(table) = item.as_table_like() {
                self.record_type(&location, table)
            } else {
                self.problem(ProblemWord::InvalidValue, &location, "is not a table");
                None
            };
            types.push((name.to_owned(), definition));
        }
        types
    }

    /// Checks a type or Kind name, which is lowercase kebab-case.
    fn name(&mut self, location: &str, name: &str) -> bool {
        let valid = is_name(name);
        if !valid {
            self.problem(
                ProblemWord::InvalidValue,
                location,
                format!("\"{name}\" is not a lowercase kebab-case name"),
            );
        }
        valid
    }

    fn record_type(&mut self, at: &str, table: &dyn TableLike) -> Option<RecordTypeDef> {
        let mut definition = RecordTypeDef::default();
        let before = self.problems.len();
        for (key, item) in table.iter() {
            let location = format!("{at}.{key}");
            match key {
                "capabilities" => {
                    if let Some(capabilities) = self.capabilities(&location, item) {
                        definition.capabilities = capabilities;
                    }
                }
                "projects" => {
                    if let Some(count) = self.choice(
                        &location,
                        item,
                        ProjectCount::ALL,
                        super::ProjectCount::as_str,
                    ) {
                        definition.projects = count;
                    }
                }
                "ready" => {
                    if let Some(group) =
                        self.choice(&location, item, ReadyGroup::ALL, super::ReadyGroup::as_str)
                    {
                        definition.ready = group;
                    }
                }
                "draft" => {
                    if let Some(draft) = self.flag(&location, item) {
                        definition.draft = draft;
                    }
                }
                "parent-required" => {
                    if let Some(required) = self.flag(&location, item) {
                        definition.parent_required = required;
                    }
                }
                _ => self.unknown(&location),
            }
        }
        (self.problems.len() == before).then_some(definition)
    }

    fn capabilities(&mut self, location: &str, item: &Item) -> Option<BTreeSet<Capability>> {
        let Some(array) = item.as_array() else {
            self.problem(
                ProblemWord::InvalidValue,
                location,
                "is not a list of checks, findings and checkout",
            );
            return None;
        };
        let mut capabilities = BTreeSet::new();
        for value in array {
            if let Some(capability) = value
                .as_str()
                .and_then(|name| Capability::ALL.into_iter().find(|c| c.as_str() == name))
            {
                capabilities.insert(capability);
            } else {
                self.problem(
                    ProblemWord::InvalidValue,
                    location,
                    format!(
                        "holds {}, which is not one of checks, findings, checkout",
                        describe_value(value)
                    ),
                );
                return None;
            }
        }
        Some(capabilities)
    }

    /// One of a closed set of text values.
    fn choice<T: Copy, const N: usize>(
        &mut self,
        location: &str,
        item: &Item,
        all: [T; N],
        name: impl Fn(T) -> &'static str,
    ) -> Option<T> {
        let found = item
            .as_str()
            .and_then(|text| all.into_iter().find(|value| name(*value) == text));
        if found.is_none() {
            let names: Vec<_> = all.into_iter().map(&name).collect();
            self.problem(
                ProblemWord::InvalidValue,
                location,
                format!(
                    "is {}, which is not one of {}",
                    describe(item),
                    names.join(", ")
                ),
            );
        }
        found
    }

    fn flag(&mut self, location: &str, item: &Item) -> Option<bool> {
        let flag = item.as_bool();
        if flag.is_none() {
            self.problem(
                ProblemWord::InvalidValue,
                location,
                format!("is {}, which is not true or false", describe(item)),
            );
        }
        flag
    }

    fn kinds(&mut self, item: &Item) -> Vec<ReadKind> {
        let Some(table) = item.as_table_like() else {
            self.problem(ProblemWord::InvalidValue, "kinds", "is not a table");
            return Vec::new();
        };
        let mut kinds = Vec::new();
        for (name, item) in table.iter() {
            let location = format!("kinds.{name}");
            let named = self.name(&location, name);
            let Some(table) = item.as_table_like() else {
                self.problem(ProblemWord::InvalidValue, &location, "is not a table");
                continue;
            };
            let mut kind = self.kind(name, &location, table);
            if !named {
                kind.definition = None;
            }
            kinds.push(kind);
        }
        kinds
    }

    fn kind(&mut self, name: &str, at: &str, table: &dyn TableLike) -> ReadKind {
        let before = self.problems.len();
        let behaviour = if let Some(item) = table.get("behaviour") {
            self.choice(&format!("{at}.behaviour"), item, Behaviour::ALL, |b| {
                b.as_str()
            })
        } else {
            self.problem(
                ProblemWord::MissingKey,
                &format!("{at}.behaviour"),
                "is needed: one of tree, prerequisite, group, origin",
            );
            None
        };
        let mut read = Vec::new();
        for (key, item) in table.iter() {
            match key {
                "behaviour" => {}
                "pairs" => read = self.pairs(&format!("{at}.pairs"), item, behaviour),
                _ => self.unknown(&format!("{at}.{key}")),
            }
        }
        if table.get("pairs").is_none() {
            self.problem(
                ProblemWord::MissingKey,
                &format!("{at}.pairs"),
                "is needed: the type pairs the Kind may join",
            );
        }
        let pairs = read
            .iter()
            .map(|(index, pair)| (*index, pair.from.clone(), pair.to.clone()))
            .collect();
        let definition = match behaviour {
            Some(behaviour) if self.problems.len() == before => Some(definition(
                behaviour,
                read.into_iter().map(|(_, pair)| pair),
            )),
            _ => None,
        };
        ReadKind {
            name: name.to_owned(),
            behaviour,
            pairs,
            definition,
        }
    }

    fn pairs(
        &mut self,
        at: &str,
        item: &Item,
        behaviour: Option<Behaviour>,
    ) -> Vec<(usize, ReadPair)> {
        let tables: Vec<Option<&dyn TableLike>> = if let Some(array) = item.as_array() {
            array
                .iter()
                .map(|value| value.as_inline_table().map(|t| t as &dyn TableLike))
                .collect()
        } else if let Some(array) = item.as_array_of_tables() {
            array.iter().map(|t| Some(t as &dyn TableLike)).collect()
        } else {
            self.problem(ProblemWord::InvalidValue, at, "is not a list of pairs");
            return Vec::new();
        };
        if tables.is_empty() {
            self.problem(
                ProblemWord::InvalidValue,
                at,
                "lists no pair, so the Kind could join nothing",
            );
        }
        let mut seen = BTreeSet::new();
        let mut pairs = Vec::new();
        for (index, table) in tables.into_iter().enumerate() {
            let location = format!("{at}[{index}]");
            let Some(table) = table else {
                self.problem(
                    ProblemWord::InvalidValue,
                    &location,
                    "is not a table such as { from = \"task\", to = \"spec\" }",
                );
                continue;
            };
            if let Some(pair) = self.pair(&location, table, behaviour) {
                if seen.insert((pair.from.clone(), pair.to.clone())) {
                    pairs.push((index, pair));
                } else {
                    self.problem(
                        ProblemWord::InvalidValue,
                        &location,
                        format!(
                            "repeats the pair {} -> {}",
                            pair.from.as_str(),
                            pair.to.as_str()
                        ),
                    );
                }
            }
        }
        pairs
    }

    fn pair(
        &mut self,
        at: &str,
        table: &dyn TableLike,
        behaviour: Option<Behaviour>,
    ) -> Option<ReadPair> {
        let before = self.problems.len();
        let (mut from, mut to) = (None, None);
        let (mut relink, mut scope) = (false, PairScope::Any);
        for (key, item) in table.iter() {
            let location = format!("{at}.{key}");
            match (key, behaviour) {
                ("from", _) => from = self.type_ref(&location, item),
                ("to", _) => to = self.type_ref(&location, item),
                ("relink", Some(Behaviour::Tree) | None) => {
                    relink = self.flag(&location, item).unwrap_or_default();
                }
                ("scope", Some(Behaviour::Prerequisite) | None) => {
                    scope = self
                        .choice(&location, item, PairScope::ALL, super::PairScope::as_str)
                        .unwrap_or_default();
                }
                ("relink", Some(_)) => self.problem(
                    ProblemWord::UnknownKey,
                    &location,
                    "is a setting of tree pairs only",
                ),
                ("scope", Some(_)) => self.problem(
                    ProblemWord::UnknownKey,
                    &location,
                    "is a setting of prerequisite pairs only",
                ),
                _ => self.unknown(&location),
            }
        }
        for key in ["from", "to"] {
            if table.get(key).is_none() {
                self.problem(
                    ProblemWord::MissingKey,
                    &format!("{at}.{key}"),
                    "is needed: a Record Type name or *",
                );
            }
        }
        if self.problems.len() != before {
            return None;
        }
        Some(ReadPair {
            from: from?,
            to: to?,
            relink,
            scope,
        })
    }

    fn type_ref(&mut self, location: &str, item: &Item) -> Option<TypeRef> {
        match item.as_str() {
            Some("*") => Some(TypeRef::Any),
            Some(name) if is_name(name) => Some(TypeRef::Named(name.to_owned())),
            _ => {
                self.problem(
                    ProblemWord::InvalidValue,
                    location,
                    format!(
                        "is {}, which is not a Record Type name or *",
                        describe(item)
                    ),
                );
                None
            }
        }
    }

    /// The checks that need the whole file: a Kind named like a type, undeclared types, a second
    /// prerequisite Kind and Parent Required without a `tree` pair.
    fn cross_check(&mut self, types: &[(String, Option<RecordTypeDef>)], kinds: &[ReadKind]) {
        let declared: BTreeSet<&str> = types.iter().map(|(name, _)| name.as_str()).collect();
        let mut prerequisite: Option<&str> = None;
        for kind in kinds {
            let at = format!("kinds.{}", kind.name);
            if declared.contains(kind.name.as_str()) {
                self.problem(
                    ProblemWord::NameClash,
                    &at,
                    "is also the name of a Record Type of this Scheme",
                );
            }
            if kind.behaviour == Some(Behaviour::Prerequisite) {
                match prerequisite {
                    Some(first) => self.problem(
                        ProblemWord::SecondPrerequisiteKind,
                        &format!("{at}.behaviour"),
                        format!("{first} is already this Scheme's prerequisite Kind"),
                    ),
                    None => prerequisite = Some(&kind.name),
                }
            }
            for (index, from, to) in &kind.pairs {
                for (side, end) in [("from", from), ("to", to)] {
                    if let TypeRef::Named(name) = end
                        && !declared.contains(name.as_str())
                    {
                        self.problem(
                            ProblemWord::UndeclaredType,
                            &format!("{at}.pairs[{index}].{side}"),
                            format!("\"{name}\" is not a Record Type of this Scheme"),
                        );
                    }
                }
            }
        }
        for (name, definition) in types {
            let child_somewhere = kinds
                .iter()
                .filter(|kind| kind.behaviour == Some(Behaviour::Tree))
                .flat_map(|kind| &kind.pairs)
                .any(|(_, from, _)| from.matches(name));
            if definition.as_ref().is_some_and(|d| d.parent_required) && !child_somewhere {
                self.problem(
                    ProblemWord::ParentRequiredWithoutTree,
                    &format!("types.{name}.parent-required"),
                    format!("{name} is the child in no tree pair, so it could never open"),
                );
            }
        }
    }
}

/// A pair as read, before it is sorted into its Behaviour's form.
struct ReadPair {
    from: TypeRef,
    to: TypeRef,
    relink: bool,
    scope: PairScope,
}

/// The canonical Kind: pairs sorted by (from, to).
fn definition(behaviour: Behaviour, pairs: impl Iterator<Item = ReadPair>) -> KindDef {
    match behaviour {
        Behaviour::Tree => {
            let mut pairs: Vec<_> = pairs
                .map(|p| TreePair {
                    from: p.from,
                    to: p.to,
                    relink: p.relink,
                })
                .collect();
            pairs.sort();
            KindDef::Tree { pairs }
        }
        Behaviour::Prerequisite => {
            let mut pairs: Vec<_> = pairs
                .map(|p| PrerequisitePair {
                    from: p.from,
                    to: p.to,
                    scope: p.scope,
                })
                .collect();
            pairs.sort();
            KindDef::Prerequisite { pairs }
        }
        Behaviour::Group | Behaviour::Origin => {
            let mut plain: Vec<_> = pairs
                .map(|p| Pair {
                    from: p.from,
                    to: p.to,
                })
                .collect();
            plain.sort();
            if behaviour == Behaviour::Group {
                KindDef::Group { pairs: plain }
            } else {
                KindDef::Origin { pairs: plain }
            }
        }
    }
}

/// Whether `name` is lowercase kebab-case: words of `a`–`z` and `0`–`9` joined by single
/// hyphens, starting with a letter.
pub(crate) fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A value as a message quotes it.
fn describe(item: &Item) -> String {
    match item {
        Item::Value(value) => describe_value(value),
        Item::Table(_) | Item::ArrayOfTables(_) => "a table".to_owned(),
        Item::None => "nothing".to_owned(),
    }
}

fn describe_value(value: &Value) -> String {
    match value {
        Value::String(text) => format!("\"{}\"", text.value()),
        Value::Integer(number) => number.value().to_string(),
        Value::Float(number) => number.value().to_string(),
        Value::Boolean(flag) => flag.value().to_string(),
        Value::Datetime(_) => "a date".to_owned(),
        Value::Array(_) => "a list".to_owned(),
        Value::InlineTable(_) => "a table".to_owned(),
    }
}
