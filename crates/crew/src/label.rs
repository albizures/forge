//! Labels: the names Callers give Agents. A Label is short enough for a herdr tab, and never reads
//! as a Start id, since a selector tries a Start id first.
use crate::{
    failure::{Failure, Word},
    ids::StartId,
    paths::printable,
};

/// The longest a Label may be, in characters.
const LONGEST: usize = 32;

/// Refuses text that is no Label.
pub(crate) fn check(label: &str) -> Result<(), Failure> {
    let fits = (1..=LONGEST).contains(&label.len())
        && label.starts_with(|first: char| first.is_ascii_lowercase())
        && label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && label.parse::<StartId>().is_err();
    if fits {
        return Ok(());
    }
    Err(Failure::new(
        Word::LabelInvalid,
        format!(
            "{} is no Label: it is 1 to {LONGEST} lowercase letters, digits and dashes, starting \
             with a letter, and no Start id such as s12.",
            shown(label)
        ),
    ))
}

fn shown(label: &str) -> String {
    if label.is_empty() {
        "an empty Label".to_owned()
    } else {
        format!("the Label {}", printable(label))
    }
}

#[cfg(test)]
mod tests {
    use super::check;

    #[test]
    fn a_label_is_short_lowercase_and_no_start_id() {
        for label in ["a", "reviewer", "lint-2", "s1a", "x-", &"a".repeat(32)] {
            assert!(check(label).is_ok(), "{label}");
        }
        for label in [
            "",
            "A",
            "1st",
            "-a",
            "s1",
            "a b",
            "a_b",
            "ä",
            &"a".repeat(33),
        ] {
            assert!(check(label).is_err(), "{label}");
        }
    }
}
