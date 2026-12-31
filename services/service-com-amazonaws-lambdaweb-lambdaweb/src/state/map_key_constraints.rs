// SPDX-License-Identifier: CC0-1.0

//! The constraints a MAP's KEY shape declares, applied by the handlers because no walk
//! ahead of them reports one.
//!
//! RULE: a map member's KEY is a constrained leaf like any other — `Tags`'s key is
//! `@length(1..128)` with `@pattern("^[a-zA-Z0-9 _\\.:/=+\\-@]+$")` and
//! `EnvironmentVariables`'s is `@length(min: 1)` with `@pattern("^[a-zA-Z]([a-zA-Z0-9_])*$")`
//! (source: `smithy_query(query="shape", shape="Tags,EnvironmentVariables")`) — so a request
//! carrying a key outside that shape is refused with `ValidationException` and stores
//! nothing. The validating walk treats a map's key as a PATH SEGMENT rather than as a leaf,
//! so it reports nothing about one and the handler applies the key shape itself.
//!
//! What the refusal SAYS is the framework's own envelope and clause over the MAP MEMBER,
//! listing the key shape's whole declared set as what a key has to satisfy
//! (`::service_common::validation_message::map_key_refusal_quoting`, the tree's one home for
//! that sentence) — so a request refused for its key reads like one refused for its value,
//! and nothing of this service's own vocabulary is invented for it.
//!
//! The two maps differ in ONE half of the clause, and the model says which: `Tags` is an
//! ordinary map, so the clause QUOTES the map the request carried, while
//! `EnvironmentVariables` is `@sensitive` ("Environment variable values are sensitive",
//! `ServiceConfig$environmentVariables`), so its clause names the member and the requirement
//! and states NO value at all — neither the offending name nor the value beside it.
//!
//! The member PATH is the caller's: the same map arrives at `tags` on one operation and at
//! `revisionConfig.serviceConfig.environmentVariables` on another, so every entry point takes
//! the path the request spells and the clause names the member a caller has to fix.

use std::collections::HashMap;

use ::service_common::validation_message::{
    map_key_refusal_quoting, map_key_requirements_refusal, requirement,
};
use ::smithy_server_runtime::ViolationKind;

/// The shortest a `TagKey` may be: `@length(min: 1)` (source:
/// `smithy_query(query="shape", shape="Tags")`, its `key` member).
const TAG_KEY_MIN_LENGTH: i64 = 1;

/// The longest a `TagKey` may be: `@length(max: 128)` (same source).
const TAG_KEY_MAX_LENGTH: i64 = 128;

/// The expression a `TagKey` has to match, as the MODEL writes it (same source). The clause
/// renders it the way this service renders every `@pattern` (`crate::service`), and the CHECK
/// below applies this alphabet.
const TAG_KEY_PATTERN: &str = r"^[a-zA-Z0-9 _\.:/=+\-@]+$";

/// The characters a `TagKey` admits beside the letters and digits, read off
/// [`TAG_KEY_PATTERN`].
const TAG_KEY_PUNCTUATION: [char; 9] = [' ', '_', '.', ':', '/', '=', '+', '-', '@'];

/// The shortest an `EnvironmentVariables` key may be: `@length(min: 1)` (source:
/// `smithy_query(query="shape", shape="EnvironmentVariables")`, its `key` member). The shape
/// declares no maximum, so the clause states none.
const ENVIRONMENT_VARIABLE_NAME_MIN_LENGTH: i64 = 1;

/// The expression an `EnvironmentVariables` key has to match, as the MODEL writes it (same
/// source).
const ENVIRONMENT_VARIABLE_NAME_PATTERN: &str = r"^[a-zA-Z]([a-zA-Z0-9_])*$";

/// Whether `key` is a value of the modelled `TagKey`: 1 to 128 characters of letters, digits
/// and the punctuation [`TAG_KEY_PATTERN`] admits.
#[must_use]
pub fn is_a_tag_key(key: &str) -> bool {
    let length = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
    (TAG_KEY_MIN_LENGTH..=TAG_KEY_MAX_LENGTH).contains(&length)
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || TAG_KEY_PUNCTUATION.contains(&c))
}

/// Whether `name` is a value of the modelled `EnvironmentVariables` key: at least one
/// character, a letter first and letters, digits or underscores after it
/// ([`ENVIRONMENT_VARIABLE_NAME_PATTERN`]).
#[must_use]
pub fn is_an_environment_variable_name(name: &str) -> bool {
    let mut characters = name.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && characters.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Why the tag map a request carries at `member_path` may not be applied for one of its
/// KEYS, or `None` when every key of it is a value of the modelled `TagKey` — an empty map
/// included.
///
/// ONE clause for the map member whatever key got it wrong and however many did, quoting the
/// map in KEY order: the built input's map carries no order of its own, so key order is the
/// only order a handler can state.
#[must_use]
pub fn tag_key_constraint_refusal(
    member_path: &str,
    tags: &HashMap<String, String>,
) -> Option<String> {
    if tags.keys().all(|key| is_a_tag_key(key)) {
        return None;
    }
    let entries: Vec<(&str, String)> = tags
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    let quoted = ::service_common::validation::rendered_map_in_key_order(&entries);
    Some(map_key_refusal_quoting(
        member_path,
        quoted.as_deref(),
        TAG_KEY_MIN_LENGTH,
        TAG_KEY_MAX_LENGTH,
        Some(&stated_pattern(TAG_KEY_PATTERN)),
    ))
}

/// Why the environment-variable map a request carries at `member_path` may not be applied for
/// one of its NAMES, or `None` when every name of it is a value of the modelled key shape — an
/// empty map included.
///
/// The clause states NO value: the map is `@sensitive`, so neither the offending name nor the
/// value beside it is disclosed, and the requirements are the key shape's own — a length
/// FLOOR and the expression, with no ceiling, because the shape declares none.
#[must_use]
pub fn environment_variable_name_refusal(
    member_path: &str,
    variables: &HashMap<String, String>,
) -> Option<String> {
    if variables
        .keys()
        .all(|name| is_an_environment_variable_name(name))
    {
        return None;
    }
    let requirements = [
        requirement(ViolationKind::MinLength(
            ENVIRONMENT_VARIABLE_NAME_MIN_LENGTH,
        )),
        requirement(ViolationKind::Pattern(stated_pattern(
            ENVIRONMENT_VARIABLE_NAME_PATTERN,
        ))),
    ];
    Some(map_key_requirements_refusal(member_path, None, &requirements))
}

/// The expression a clause of this service states for the model's `declared` one: the
/// rendering every `@pattern` of this service is quoted in
/// (`crate::service::stated_refusals::stated_expression`), so a key's requirement and a
/// value's cannot be written two ways.
fn stated_pattern(declared: &str) -> String {
    crate::service::stated_refusals::stated_expression(declared)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The map a row's entries make.
    fn map(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// One row of the refused table: what it exercises, the member path the map arrived at,
    /// its entries, and the map as the clause quotes it.
    type Row<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>, Option<String>);

    /// One row of the withheld table: what it exercises, the member path and the entries.
    type WithheldRow<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>);

    /// RULE: a tag key outside the modelled `TagKey` refuses the write, with the clause
    /// naming the map member, quoting the submitted map and listing the key shape's whole
    /// declared set.
    ///
    /// The rows span what the key shape generalises over: which part of it the key breaks
    /// (the alphabet, in ASCII and beyond it; the length floor; the length ceiling, at the
    /// bound and one past it), how many entries the map holds, and which member path carried
    /// it.
    #[test]
    fn a_tag_key_outside_the_key_shape_states_the_map_key_clause() {
        let at_the_ceiling = "k".repeat(128);
        let past_the_ceiling = "k".repeat(129);
        // (case, the member path, the entries, the map as the clause quotes it)
        let rows: Vec<Row<'_>> = vec![
            (
                "a key carrying a character outside the set",
                "tags",
                vec![("cost#centre", "outside the set")],
                Some("{cost#centre=outside the set}".to_string()),
            ),
            (
                "a key carrying a non-ASCII letter",
                "tags",
                vec![("coût", "accented")],
                Some("{coût=accented}".to_string()),
            ),
            (
                "an empty key, under the length floor",
                "tags",
                vec![("", "nameless")],
                Some("{=nameless}".to_string()),
            ),
            (
                "a key one character past the length ceiling",
                "tags",
                vec![(past_the_ceiling.as_str(), "v")],
                Some(format!("{{{past_the_ceiling}=v}}")),
            ),
            (
                "an offending key beside well-formed ones, quoted in key order",
                "tags",
                vec![("team", "web"), ("cost!centre", "no"), ("env", "test")],
                Some("{cost!centre=no, env=test, team=web}".to_string()),
            ),
        ];
        for (case, member_path, entries, quoted) in rows {
            let refusal = tag_key_constraint_refusal(member_path, &map(&entries));
            let expected = format!(
                "1 validation error detected: Value '{}' at '{member_path}' failed to satisfy \
                 constraint: Map keys must satisfy constraint: [Member must have length less \
                 than or equal to 128, Member must have length greater than or equal to 1, \
                 Member must satisfy regular expression pattern: \
                 [a-zA-Z0-9 _\\.:/=+\\-@]+]",
                quoted.clone().unwrap_or_default()
            );
            assert_eq!(
                refusal.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the map-key clause, got {refusal:?}"
            );
        }
        // The ceiling itself is accepted, which is what makes the row above a bound.
        for (case, entries) in [
            ("no entries at all", Vec::new()),
            ("a key at the length ceiling", vec![(at_the_ceiling.as_str(), "v")]),
            ("a one-character key, at the floor", vec![("k", "v")]),
            (
                "keys carrying every admitted punctuation mark",
                vec![("a b_c.d:e/f=g+h-i@j", "v")],
            ),
        ] {
            let refusal = tag_key_constraint_refusal("tags", &map(&entries));
            assert_eq!(
                refusal, None,
                "case {case:?}: expected the map to be accepted, got {refusal:?}"
            );
        }
    }

    /// RULE: an environment-variable name outside the modelled key shape refuses the write,
    /// with a clause that names the member and the requirements and states NO value, because
    /// the map is `@sensitive`.
    ///
    /// The rows span what the key shape generalises over: which part of it the name breaks
    /// (the length floor, the leading-letter rule, the alphabet after the first character),
    /// how many entries the map holds, and which member path carried it.
    #[test]
    fn an_environment_variable_name_outside_the_key_shape_withholds_every_value() {
        // (case, the member path, the entries)
        let rows: Vec<WithheldRow<'_>> = vec![
            (
                "an empty name, under the length floor",
                "revisionConfig.serviceConfig.environmentVariables",
                vec![("", "nameless")],
            ),
            (
                "a name beginning with a digit",
                "serviceConfig.environmentVariables",
                vec![("9LIVES", "nine")],
            ),
            (
                "a name carrying a hyphen",
                "revisionConfig.serviceConfig.environmentVariables",
                vec![("STAGE-LABEL", "beta")],
            ),
            (
                "an offending name beside well-formed ones",
                "revisionConfig.serviceConfig.environmentVariables",
                vec![("GREETING", "hello"), ("_LEADING", "underscore")],
            ),
        ];
        for (case, member_path, entries) in rows {
            let refusal = environment_variable_name_refusal(member_path, &map(&entries));
            let expected = format!(
                "1 validation error detected: Value at '{member_path}' failed to satisfy \
                 constraint: Map keys must satisfy constraint: [Member must have length \
                 greater than or equal to 1, Member must satisfy regular expression pattern: \
                 [a-zA-Z]([a-zA-Z0-9_])*]"
            );
            assert_eq!(
                refusal.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the value-free map-key clause, got {refusal:?}"
            );
            for (_, value) in &entries {
                assert!(
                    !refusal.as_deref().unwrap_or_default().contains(value),
                    "case {case:?}: a sensitive map's clause discloses no value, got {refusal:?}"
                );
            }
        }
        for (case, entries) in [
            ("no entries at all", Vec::new()),
            ("a one-letter name, at the floor", vec![("A", "v")]),
            (
                "names carrying digits and underscores after the first letter",
                vec![("A_1", "x"), ("zZ9_", "y")],
            ),
        ] {
            let refusal = environment_variable_name_refusal(
                "revisionConfig.serviceConfig.environmentVariables",
                &map(&entries),
            );
            assert_eq!(
                refusal, None,
                "case {case:?}: expected the map to be accepted, got {refusal:?}"
            );
        }
    }
}
