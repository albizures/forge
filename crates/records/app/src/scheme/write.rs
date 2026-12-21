//! Writing the canonical Scheme file that `scheme show` prints.
use super::{KindDef, SchemeDefinition, TypeRef};
use std::fmt::Write as _;

pub(super) fn toml(scheme: &SchemeDefinition, header: &str) -> String {
    let mut text = String::new();
    for line in header.lines() {
        text.push_str(format!("# {line}").trim_end());
        text.push('\n');
    }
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
        let pairs: Vec<String> = match kind {
            KindDef::Tree { pairs } => pairs
                .iter()
                .map(|p| format!("{}, relink = {}", ends(&p.from, &p.to), p.relink))
                .collect(),
            KindDef::Prerequisite { pairs } => pairs
                .iter()
                .map(|p| format!("{}, scope = \"{}\"", ends(&p.from, &p.to), p.scope.as_str()))
                .collect(),
            KindDef::Group { pairs } | KindDef::Origin { pairs } => {
                pairs.iter().map(|p| ends(&p.from, &p.to)).collect()
            }
        };
        for pair in pairs {
            let _ = writeln!(text, "  {{ {pair} }},");
        }
        text.push_str("]\n");
    }
    text
}

fn ends(from: &TypeRef, to: &TypeRef) -> String {
    format!("from = \"{}\", to = \"{}\"", from.as_str(), to.as_str())
}
