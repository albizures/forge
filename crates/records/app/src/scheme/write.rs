//! Writing the canonical Scheme file that `scheme show` prints.
use super::{Behaviour, SchemeDefinition, TypeRef};
use std::fmt::Write as _;

pub(super) fn toml(scheme: &SchemeDefinition) -> String {
    let mut text = String::new();
    // Writing to a String cannot fail.
    let _ = writeln!(text, "scheme = \"{}\"", scheme.scheme);
    for (name, definition) in &scheme.types {
        let capabilities: Vec<_> = definition
            .capabilities
            .iter()
            .map(|c| format!("\"{}\"", c.as_str()))
            .collect();
        let _ = write!(
            text,
            "\n[types.{name}]\ncapabilities = [{}]\nprojects = \"{}\"\nready = \"{}\"\n\
             draft = {}\nparent-required = {}\n",
            capabilities.join(", "),
            definition.projects.as_str(),
            definition.ready.as_str(),
            definition.draft,
            definition.parent_required,
        );
    }
    for (name, kind) in &scheme.kinds {
        let _ = write!(
            text,
            "\n[kinds.{name}]\nbehaviour = \"{}\"\npairs = [\n",
            kind.behaviour().as_str()
        );
        for pair in kind.pairs() {
            let ends = ends(pair.from, pair.to);
            let _ = match kind.behaviour() {
                Behaviour::Tree => writeln!(text, "  {{ {ends}, relink = {} }},", pair.relink),
                Behaviour::Prerequisite => {
                    writeln!(text, "  {{ {ends}, scope = \"{}\" }},", pair.scope.as_str())
                }
                Behaviour::Group | Behaviour::Origin => writeln!(text, "  {{ {ends} }},"),
            };
        }
        text.push_str("]\n");
    }
    text
}

fn ends(from: &TypeRef, to: &TypeRef) -> String {
    format!("from = \"{}\", to = \"{}\"", from.as_str(), to.as_str())
}
