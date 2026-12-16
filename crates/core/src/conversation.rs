//! Compares copies of one conversation by the messages in them.
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Comparison {
    SameMessages,
    /// The first copy has every message of the second, and more.
    FirstIsComplete,
    SecondIsComplete,
    /// Also when the same message differs between them.
    EachHasItsOwn,
}

#[derive(PartialEq, Eq, Hash)]
enum Content {
    Message(Value),
    /// Kept whole, so a copy is never taken for complete when part of the other could not be understood.
    Damaged(Vec<u8>),
}

pub fn compare(first: &Path, second: &Path) -> Result<Comparison> {
    let (first, second) = (contents(first)?, contents(second)?);
    Ok(match (second.is_subset(&first), first.is_subset(&second)) {
        (true, true) => Comparison::SameMessages,
        (true, false) => Comparison::FirstIsComplete,
        (false, true) => Comparison::SecondIsComplete,
        (false, false) => Comparison::EachHasItsOwn,
    })
}

fn contents(path: &Path) -> Result<HashSet<Content>> {
    let reading = || format!("reading {}", path.display());
    let mut found = HashSet::new();
    for line in BufReader::new(File::open(path).with_context(reading)?).split(b'\n') {
        let line = line.with_context(reading)?;
        if line.trim_ascii().is_empty() {
            continue;
        }
        match serde_json::from_slice::<Value>(&line) {
            Ok(message) if message.get("uuid").is_some_and(|uuid| !uuid.is_null()) => found.insert(Content::Message(message)),
            Ok(_) => false,
            Err(_) => found.insert(Content::Damaged(line)),
        };
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use Comparison::*;

    fn comparing(first: &str, second: &str) -> Comparison {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("twiins-conversation-{}-{}", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&folder).unwrap();
        let (a, b) = (folder.join("a.jsonl"), folder.join("b.jsonl"));
        std::fs::write(&a, first).unwrap();
        std::fs::write(&b, second).unwrap();
        let outcome = compare(&a, &b).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        outcome
    }

    const ONE: &str = "{\"uuid\":\"1\",\"type\":\"user\"}\n";
    const TWO: &str = "{\"uuid\":\"2\",\"type\":\"assistant\"}\n";
    const THREE: &str = "{\"uuid\":\"3\",\"type\":\"user\"}\n";

    #[test]
    fn tells_a_continued_copy_from_one_left_behind() {
        assert_eq!(comparing(&[ONE, TWO].concat(), ONE), FirstIsComplete);
        assert_eq!(comparing(ONE, &[ONE, TWO].concat()), SecondIsComplete);
        assert_eq!(comparing("", ONE), SecondIsComplete);
    }

    #[test]
    fn copies_continued_apart_each_have_their_own_messages() {
        assert_eq!(comparing(&[ONE, TWO].concat(), &[ONE, THREE].concat()), EachHasItsOwn);
    }

    #[test]
    fn order_and_lines_that_are_not_messages_make_no_difference() {
        let summary = "{\"type\":\"summary\",\"summary\":\"Menu\"}\n";
        assert_eq!(comparing(&[ONE, TWO].concat(), &[summary, TWO, "\n", ONE].concat()), SameMessages);
    }

    #[test]
    fn the_same_message_with_other_content_belongs_to_each_copy() {
        let edited = "{\"uuid\":\"1\",\"type\":\"user\",\"message\":{\"content\":\"Menu\"}}\n";
        assert_eq!(comparing(ONE, edited), EachHasItsOwn);
        assert_eq!(comparing(&[ONE, TWO].concat(), edited), EachHasItsOwn);
    }

    #[test]
    fn key_order_and_spacing_do_not_change_a_message() {
        let first = r#"{"uuid":"1","message":{"role":"user","content":"Menu"}}"#;
        let second = r#"{ "message": {"content": "Menu", "role": "user"}, "uuid": "1" }"#;
        assert_eq!(comparing(first, second), SameMessages);
    }

    #[test]
    fn a_damaged_line_counts_as_something_only_that_copy_has() {
        let cut = &TWO[..12];
        assert_eq!(comparing(&[ONE, TWO].concat(), &[ONE, cut].concat()), EachHasItsOwn);
        assert_eq!(comparing(&[ONE, cut].concat(), ONE), FirstIsComplete);
    }

    #[test]
    fn a_missing_copy_is_an_error() {
        assert!(compare(Path::new("/nowhere/a.jsonl"), Path::new("/nowhere/b.jsonl")).is_err());
    }
}
