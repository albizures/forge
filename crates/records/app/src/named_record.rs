//! How an answer names a Record it refers to: by its type, its id and its title.
use crate::{Record, RecordType};

/// A Record as another Record's answer names it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedRecord {
    pub id: u64,
    pub record_type: RecordType,
    /// The first line of its Body that still has text without its heading marks, or `""` when no
    /// line has any. It is never cut. It is worked out when the Record is read, not stored.
    pub title: String,
}

impl NamedRecord {
    /// Names the Record `id` of `record_type` by the title of its `body`.
    #[must_use]
    pub fn new(id: u64, record_type: RecordType, body: &str) -> Self {
        Self {
            id,
            record_type,
            title: title(body).to_owned(),
        }
    }
}

impl From<&Record> for NamedRecord {
    fn from(record: &Record) -> Self {
        Self::new(record.id, record.record_type.clone(), &record.body)
    }
}

/// The [`NamedRecord::title`] of a Record with this `body`.
fn title(body: &str) -> &str {
    body.lines()
        .map(without_heading_marks)
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

/// A line without the `#`s that make it a Markdown heading, and without those that may close one.
/// `#`s that touch a word belong to the text, as in `#123` and `C#`.
fn without_heading_marks(line: &str) -> &str {
    let line = line.trim();
    let opened = line.trim_start_matches('#');
    if opened.len() == line.len() || !(opened.is_empty() || opened.starts_with(char::is_whitespace))
    {
        return line;
    }
    let text = opened.trim_start();
    let closed = text.trim_end_matches('#');
    if closed.is_empty() || closed.ends_with(char::is_whitespace) {
        closed.trim_end()
    } else {
        text
    }
}
