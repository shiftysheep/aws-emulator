// SPDX-License-Identifier: CC0-1.0

//! Which LOCALE a summary may be asked for, and how a locale IAM does not serve is refused.
//!
//! `GetHumanReadableSummary$Locale` is "a string representing the locale to use for the
//! summary generation", and "the supported locale strings are based on the Supported
//! languages of the Amazon Web Services Management Console" — so the member admits a language
//! that console publishes, in the tag form a locale is written in, and nothing else.
//! `localeType` bounds only the LENGTH of the value (2..12), so which tags those are is the
//! service's own reading, stated here once: an argument the service does not serve is refused
//! before anything the request names is resolved, since the locale is a property of the
//! request rather than of the entity it addresses.

#[allow(unused_imports)]
use super::*;

/// The primary language subtags the Amazon Web Services Management Console publishes a
/// language for, in the order a tag is written: the languages its "Change the language of the
/// console" page lists (German, English, Spanish, French, Indonesian, Italian, Japanese,
/// Korean, Portuguese, Turkish and Chinese), which is the list
/// `GetHumanReadableSummaryRequest$Locale` names as the source of the strings it admits.
///
/// Kept as the LANGUAGE subtag rather than as whole tags because a locale names a language
/// and, optionally, the region it is written for — `pt-BR` and `zh-CN` are the Portuguese and
/// Chinese the console publishes — so one entry answers for every regional spelling of that
/// language rather than inviting a list of pairs nobody published.
const CONSOLE_LANGUAGES: &[&str] = &[
    "de", "en", "es", "fr", "id", "it", "ja", "ko", "pt", "tr", "zh",
];

/// The fixed sentence IAM refuses a `Locale` it does not serve with: the whole message is
/// fixed text, naming neither the value nor the member.
pub const LOCALE_NOT_SUPPORTED: &str = "Locale is not supported";

/// The subtag separators a locale may be written with: the hyphen BCP 47 defines and the
/// underscore the same tag is commonly spelled with.
const SUBTAG_SEPARATORS: [char; 2] = ['-', '_'];

/// Whether `locale` names a language the console publishes ([`CONSOLE_LANGUAGES`]): the
/// language subtag alone, or that subtag with the region it is written for.
///
/// Subtags are compared without regard to case, as a language tag is matched everywhere
/// ("language tags are to be treated as case insensitive", BCP 47), and the region is the two
/// letters a country is named by. A value carrying anything else — a further subtag, a region
/// of another shape, or a language the console publishes nothing for — names no locale a
/// summary can be generated in: what the console publishes is a language and the regional
/// spellings it publishes of it, not every tag that could refine one.
pub fn console_locale_supported(locale: &str) -> bool {
    let mut subtags = locale.split(SUBTAG_SEPARATORS);
    let Some(language) = subtags.next() else {
        return false;
    };
    let published = CONSOLE_LANGUAGES
        .iter()
        .any(|language_subtag| language_subtag.eq_ignore_ascii_case(language));
    if !published {
        return false;
    }
    match subtags.next() {
        // The language alone, which is how the console names a language it publishes one
        // spelling of.
        None => true,
        Some(region) => {
            region.len() == 2
                && region.chars().all(|letter| letter.is_ascii_alphabetic())
                && subtags.next().is_none()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a locale names a language the console publishes, on its own or with the region
    /// it is written for; every other value — a further subtag included — is one no summary
    /// is generated in.
    #[test]
    fn a_locale_names_a_published_language_and_at_most_a_region() {
        // Rows: the value and whether it names a locale the service serves — every published
        // language, regional spellings, both separators, the casing a tag may be written in,
        // and the ways a value misses the form (an unpublished language, a region of another
        // shape, a script or private-use subtag beyond the region, an empty value, and the
        // longest value `localeType` admits).
        let mut rows: Vec<(String, bool)> = CONSOLE_LANGUAGES
            .iter()
            .map(|language| ((*language).to_string(), true))
            .collect();
        rows.extend([
            ("pt-BR".to_string(), true),
            ("zh-CN".to_string(), true),
            ("zh-TW".to_string(), true),
            ("en_US".to_string(), true),
            ("EN".to_string(), true),
            ("fr-ca".to_string(), true),
            ("zh-Hant-TW".to_string(), false),
            ("pt-BR-x-test".to_string(), false),
            ("en-USA".to_string(), false),
            ("xx".to_string(), false),
            ("zz-ZZ".to_string(), false),
            ("english".to_string(), false),
            ("en-".to_string(), false),
            (String::new(), false),
            ("a".repeat(12), false),
        ]);
        for (locale, supported) in rows {
            assert_eq!(
                console_locale_supported(&locale),
                supported,
                "case {locale:?}: expected supported: {supported}, got the opposite"
            );
        }
    }
}
