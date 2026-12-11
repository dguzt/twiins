//! Problems worth explaining to the person using Twiins. Each has a code that maps to a phrase in every language.
use crate::i18n::{self, Texts};
use std::fmt;

pub const UNEXPECTED: &str = "error_unexpected";

#[derive(Debug, Clone, PartialEq)]
pub struct UserError {
    pub code: &'static str,
    values: Vec<(&'static str, String)>,
}

impl UserError {
    pub fn new(code: &'static str) -> Self {
        UserError { code, values: Vec::new() }
    }

    pub fn with(mut self, name: &'static str, value: impl ToString) -> Self {
        self.values.push((name, value.to_string()));
        self
    }

    pub fn message(&self, texts: &Texts) -> String {
        let template = texts.get(self.code).or_else(|| texts.get(UNEXPECTED)).cloned().unwrap_or_default();
        self.values.iter().fold(template, |text, (name, value)| i18n::fill(&text, name, value))
    }
}

impl fmt::Display for UserError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message(&i18n::texts("en")))
    }
}

impl std::error::Error for UserError {}

/// The code and the message to show for any failure, in the given language.
pub fn explain(error: &anyhow::Error, texts: &Texts) -> (&'static str, String) {
    match error.downcast_ref::<UserError>() {
        Some(known) => (known.code, known.message(texts)),
        None => (UNEXPECTED, UserError::new(UNEXPECTED).message(texts)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_problems_are_explained_in_the_users_language() {
        let failure: anyhow::Error = UserError::new("error_app_missing").with("app", "Claude").into();
        let (code, message) = explain(&failure, &i18n::texts("es"));
        assert_eq!(code, "error_app_missing");
        assert!(message.contains("Claude") && message.contains("instalado"), "{message}");
    }

    #[test]
    fn unknown_problems_get_the_general_message_not_technical_text() {
        let failure = anyhow::anyhow!("ENOENT: os error 2");
        let (code, message) = explain(&failure, &i18n::texts("en"));
        assert_eq!(code, UNEXPECTED);
        assert!(!message.contains("ENOENT"));
    }
}
