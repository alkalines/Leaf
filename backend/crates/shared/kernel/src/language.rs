//! Locale codes: the installation default and the core interface catalogs.

/// The installation default language when no setting overrides it.
pub const DEFAULT_LANGUAGE: &str = "en-US";

/// The locale codes that ship a core interface catalog.
pub const SUPPORTED_LANGUAGES: &[&str] = &["en-US", "pt-BR"];

/// Whether a language tag matches the allowed BCP 47 subset: a two- or
/// three-letter language, an optional Titlecase script, and an optional
/// uppercase region or three-digit area code.
#[must_use]
pub fn is_valid_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let Some(language) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&language.len()) || !language.bytes().all(|byte| byte.is_ascii_lowercase())
    {
        return false;
    }

    let mut script_seen = false;
    let mut region_seen = false;
    for part in parts {
        let bytes = part.as_bytes();
        let is_script = !script_seen
            && !region_seen
            && bytes.len() == 4
            && bytes[0].is_ascii_uppercase()
            && bytes[1..].iter().all(u8::is_ascii_lowercase);
        if is_script {
            script_seen = true;
            continue;
        }

        let is_region = !region_seen
            && ((bytes.len() == 2 && bytes.iter().all(u8::is_ascii_uppercase))
                || (bytes.len() == 3 && bytes.iter().all(u8::is_ascii_digit)));
        if is_region {
            region_seen = true;
            continue;
        }

        return false;
    }

    true
}

/// Whether a locale code has a core catalog.
#[must_use]
pub fn is_supported_language(tag: &str) -> bool {
    SUPPORTED_LANGUAGES.contains(&tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_languages_are_valid_tags_and_the_default_is_supported() {
        assert!(is_supported_language(DEFAULT_LANGUAGE));
        for tag in SUPPORTED_LANGUAGES {
            assert!(is_valid_language_tag(tag), "{tag}");
        }
    }

    #[test]
    fn malformed_tags_are_rejected() {
        for tag in ["portuguese", "pt_BR", "pt-br", "en-US-extra", "pt-BR-x"] {
            assert!(!is_valid_language_tag(tag), "{tag}");
        }
        assert!(is_valid_language_tag("es-419"));
        assert!(is_valid_language_tag("zh-Hant-TW"));
    }
}
