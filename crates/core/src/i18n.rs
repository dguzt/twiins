use include_dir::{include_dir, Dir};
use std::collections::BTreeMap;

static LOCALES: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../locales");

pub const LANGUAGES: [&str; 3] = ["en", "es", "pt"];
const FALLBACK: &str = "en";

pub type Texts = BTreeMap<String, String>;

/// The language to show: the user's choice if it is one we ship, else the system's, else English.
pub fn resolve(chosen: Option<&str>, system_language: &str) -> &'static str {
    let supported = |code: &str| LANGUAGES.iter().copied().find(|language| code.to_lowercase().starts_with(language));
    chosen.and_then(supported).or_else(|| supported(system_language)).unwrap_or(FALLBACK)
}

pub fn texts(language: &str) -> Texts {
    let read = |code: &str| -> Texts {
        LOCALES
            .get_file(format!("{code}.json"))
            .and_then(|file| file.contents_utf8())
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or_default()
    };
    let mut texts = read(FALLBACK);
    texts.extend(read(language));
    texts
}

pub fn fill(template: &str, name: &str, value: &str) -> String {
    template.replace(&format!("{{{name}}}"), value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_every_phrase() {
        let english: Vec<_> = texts("en").into_keys().collect();
        assert!(!english.is_empty());
        for language in LANGUAGES {
            let file = LOCALES.get_file(format!("{language}.json")).unwrap().contents_utf8().unwrap();
            let own: Texts = serde_json::from_str(file).unwrap();
            assert_eq!(own.into_keys().collect::<Vec<_>>(), english, "{language} is missing or adding phrases");
        }
    }

    #[test]
    fn placeholders_match_across_languages() {
        let placeholders = |text: &str| {
            let mut found: Vec<String> = text.split('{').skip(1).filter_map(|part| part.split('}').next()).map(str::to_string).collect();
            found.sort();
            found
        };
        let english = texts("en");
        for language in ["es", "pt"] {
            for (key, text) in texts(language) {
                assert_eq!(placeholders(&text), placeholders(&english[&key]), "{language}.{key}");
            }
        }
    }

    #[test]
    fn language_falls_back_from_choice_to_system_to_english() {
        assert_eq!(resolve(Some("pt"), "en-US"), "pt");
        assert_eq!(resolve(None, "es-419"), "es");
        assert_eq!(resolve(Some("fr"), "pt-BR"), "pt");
        assert_eq!(resolve(None, "de-DE"), "en");
    }
}
