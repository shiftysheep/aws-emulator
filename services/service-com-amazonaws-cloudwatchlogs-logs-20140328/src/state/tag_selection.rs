// SPDX-License-Identifier: CC0-1.0

//! Which log groups a selection BY TAG selects: the one reading of a tag filter this service
//! makes, wherever a caller writes one.
//!
//! A tag filter names a tag KEY and the values to match under it, and the member that carries
//! one documents the whole syntax (`TagFilter$values`): "Use `*` for wildcard matching. For
//! example, `prod*` matches values that start with `prod`. Use `!` as a prefix for negation. For
//! example, `!prod` matches values that are not `prod`. Exact matching and negation are
//! case-sensitive. Wildcard matching is case-insensitive." A filter naming NO value at all
//! selects on the key alone: "If you don't specify values, the response returns all log groups
//! that are tagged with that key, with any or no value", and a filter naming several selects a
//! group matching ANY of them ("If you specify a filter that contains more than one value for a
//! key, the response returns log groups that match any of the specified values for that key").
//!
//! Both surfaces that select log groups by tag read them HERE — the `logGroupTags` member of a
//! read and the tag filter a Logs Insights `SOURCE` command writes — so one filter cannot select
//! one set of log groups through a read and another through a query.

/// Whether one tag value satisfies one term of a filter's values.
///
/// The negation prefixes are stripped in a LOOP, never by recursing, so the cost of a
/// caller-supplied term is one iteration per character rather than one stack frame.
pub fn term_matches(value: &str, term: &str) -> bool {
    let mut term = term;
    let mut negated = false;
    while let Some(rest) = term.strip_prefix('!') {
        negated = !negated;
        term = rest;
    }
    let matches = if term.contains('*') {
        // "Wildcard matching is case-insensitive", so both sides are folded before the one
        // shared reading of the `*` wildcard answers the wildcard question.
        super::wildcard_matches(&value.to_lowercase(), &term.to_lowercase())
    } else {
        value == term
    };
    matches != negated
}

/// Whether one log group's `tags` satisfy a filter on `key` naming `terms`.
///
/// A group carrying no tag under that key satisfies no filter on it, whatever the terms say: the
/// filter selects the groups "tagged with that key", so there is nothing of the group for its
/// terms to be read against.
pub fn tags_match(
    tags: &::std::collections::BTreeMap<String, String>,
    key: &str,
    terms: &[String],
) -> bool {
    let Some(value) = tags.get(key) else {
        return false;
    };
    if terms.is_empty() {
        return true;
    }
    terms.iter().any(|term| term_matches(value, term))
}

#[cfg(test)]
mod tests {
    use super::{tags_match, term_matches};

    /// RULE: a term matches by exact text, by `*` wildcard (case-insensitively) and, with a `!`
    /// prefix, by not matching.
    #[test]
    fn a_tag_term_reads_its_wildcard_and_its_negation() {
        // (case, the tag's value, the term, whether the value satisfies the term)
        let cases: [(&str, &str, &str, bool); 10] = [
            ("the same text", "prod", "prod", true),
            ("other text", "dev", "prod", false),
            ("exact matching is case-sensitive", "PROD", "prod", false),
            ("a trailing wildcard", "production", "prod*", true),
            ("a trailing wildcard that does not match", "staging", "prod*", false),
            ("wildcard matching is case-insensitive", "PRODuction", "prod*", true),
            ("a leading wildcard", "eu-prod", "*prod", true),
            ("a negated term the value matches", "prod", "!prod", false),
            ("a negated term the value does not match", "dev", "!prod", true),
            ("a negated wildcard", "production", "!prod*", false),
        ];
        for (case, value, term, matches) in cases {
            assert_eq!(
                term_matches(value, term),
                matches,
                "case {case:?}: expected {value:?} against {term:?} to be {matches}"
            );
        }
    }

    /// RULE: a filter selects on the key it names, and on any of the terms it names under it.
    #[test]
    fn a_tag_filter_selects_on_its_key_and_any_of_its_terms() {
        let tags: ::std::collections::BTreeMap<String, String> =
            [("env".to_string(), "prod".to_string())].into_iter().collect();
        // (case, the key, the terms, whether the tags satisfy the filter)
        let cases: [(&str, &str, &[&str], bool); 5] = [
            ("the key alone", "env", &[], true),
            ("a key the group does not carry", "team", &[], false),
            ("one term that matches", "env", &["prod"], true),
            ("one term that does not", "env", &["dev"], false),
            ("several terms, one of which matches", "env", &["dev", "prod*"], true),
        ];
        for (case, key, terms, selected) in cases {
            let terms: Vec<String> = terms.iter().map(ToString::to_string).collect();
            assert_eq!(
                tags_match(&tags, key, &terms),
                selected,
                "case {case:?}: expected {key:?} over {terms:?} to select {selected}"
            );
        }
    }
}
