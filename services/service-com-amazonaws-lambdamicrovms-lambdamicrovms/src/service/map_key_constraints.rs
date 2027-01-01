// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints a MAP member's KEY shape declares — the one constraint class no
//! walk ahead of a handler reports.
//!
//! The framework's validating walk treats a map KEY as a path SEGMENT rather than as a
//! constrained leaf: it captures the key as the segment the entry's value is reported under
//! and returns before any check runs
//! (`vendor/smithy-schema-server/src/constraints.rs`, `write_leaf`). So every `@length` bound
//! and `@pattern` a key shape declares would reach a handler unenforced, and a key the model
//! does not admit would be stored on a resource the service would never have accepted.
//!
//! Each operation whose input declares one of these maps therefore applies the model's own key
//! constraints through this module, and applies them BEFORE it resolves anything the request
//! names and before anything is persisted: a request that is itself invalid can never succeed,
//! whatever this account already holds, so answering such a caller "that resource is not
//! there" would send it recreating a resource instead of fixing its own map.
//!
//! The WORDS are not this module's. A refusal it finds is the framework's own counted
//! envelope over the shared map-key clause
//! ([`::service_common::validation_message::map_key_refusal_quoting`], the tree's one home for
//! both), which states the MAP member, quotes the map the request carried — rendered as a map
//! renders, in key order ([`::service_common::validation::rendered_map_in_key_order`]) — and
//! lists EVERY requirement the key shape declares, in the order a clause states them. So a
//! constraint enforced here is worded exactly as the same constraint reported one level up and
//! the two cannot drift.
//!
//! A `@pattern` is listed in the form this service PUBLISHES it in — the model's expression
//! without the whole-value pair the model wraps it in
//! ([`::service_common::validation::unanchored`], the same rendering
//! [`super::stated_refusals`] states). The CHECK always runs the model's expression as
//! WRITTEN; only the rendering drops the pair.

use ::std::collections::HashMap;
use ::std::sync::LazyLock;

use ::regex::Regex;
use ::service_common::validation::{rendered_map_in_key_order, unanchored};
use ::service_common::validation_message::map_key_refusal_quoting;

/// `TagKey`'s declared `@pattern`, as the model writes it (`smithy_query(query="shape",
/// shape="Tags,TagKey")`).
const TAG_KEY_PATTERN: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$";

/// [`TAG_KEY_PATTERN`] compiled once for the process: a model's expression is a fixed string,
/// so nothing a request carries can make the compile fail.
static TAG_KEY_EXPRESSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(TAG_KEY_PATTERN).expect("the model's expression compiles"));

/// `EnvironmentVariableKey`'s declared `@pattern` (`smithy_query(query="shape",
/// shape="EnvironmentVariableMap")`): a name carrying no whitespace.
const ENVIRONMENT_VARIABLE_KEY_PATTERN: &str = r"^[^\s]+$";

/// [`ENVIRONMENT_VARIABLE_KEY_PATTERN`] compiled once, for the same reason.
static ENVIRONMENT_VARIABLE_KEY_EXPRESSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(ENVIRONMENT_VARIABLE_KEY_PATTERN).expect("the model's expression compiles")
});

/// One MAP member of this service's operation inputs: the member a clause about its keys is
/// stated at, the constraints its KEY shape declares, and whether such a clause may quote the
/// map the request carried.
#[derive(Debug)]
pub struct ConstrainedMapKeys {
    /// The member path a clause is stated at, as a violation path spells one (lowerCamel,
    /// `aws_smithy_schema_server::constraints::path`).
    member: &'static str,
    /// The key shape's `@length` minimum, in characters.
    min_length: i64,
    /// The key shape's `@length` maximum, in characters.
    max_length: i64,
    /// The key shape's `@pattern` as the MODEL writes it, anchors included.
    pattern: &'static str,
    /// That same expression, compiled once.
    expression: &'static LazyLock<Regex>,
    /// Whether a clause about these keys states NO value: the map's VALUE shape is
    /// `@sensitive`, so its contents are the half every refusal of this emulator withholds
    /// (the framework's own walk withholds it too), and the clause then takes the valueless
    /// form the shared builder renders for it.
    withholds_the_map: bool,
}

/// `Tags`, the map the tagging operations and `CreateMicrovmImage` carry: keys of
/// `TagKey` — `@length` 1..128 and [`TAG_KEY_PATTERN`] — over values that are not
/// `@sensitive`, so a clause about its keys quotes the map
/// (`smithy_query(query="shape", shape="Tags,TagKey,TagValue")`).
pub static TAGS: ConstrainedMapKeys = ConstrainedMapKeys {
    member: "tags",
    min_length: 1,
    max_length: 128,
    pattern: TAG_KEY_PATTERN,
    expression: &TAG_KEY_EXPRESSION,
    withholds_the_map: false,
};

/// `EnvironmentVariableMap`, the map the image-building operations carry: keys of
/// `EnvironmentVariableKey` — `@length` 1..256 and [`ENVIRONMENT_VARIABLE_KEY_PATTERN`] — over
/// `EnvironmentVariableValue`, which the model marks `@sensitive`, so a clause about its keys
/// states no value (`smithy_query(query="shape", shape="EnvironmentVariableMap")`).
pub static ENVIRONMENT_VARIABLES: ConstrainedMapKeys = ConstrainedMapKeys {
    member: "environmentVariables",
    min_length: 1,
    max_length: 256,
    pattern: ENVIRONMENT_VARIABLE_KEY_PATTERN,
    expression: &ENVIRONMENT_VARIABLE_KEY_EXPRESSION,
    withholds_the_map: true,
};

impl ConstrainedMapKeys {
    /// Whether `key` satisfies everything this map's KEY shape declares.
    ///
    /// `@length` on a string counts CHARACTERS, not bytes, which is the count the framework's
    /// own leaf check makes; the `@pattern` is the model's expression as written, matched the
    /// way Smithy means it.
    #[must_use]
    pub fn admits(&self, key: &str) -> bool {
        let length = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
        length >= self.min_length && length <= self.max_length && self.expression.is_match(key)
    }

    /// The whole message `entries` is refused with when any KEY of it is outside what this
    /// map's key shape declares, or `None` when every key is admitted.
    ///
    /// ONE message however many keys offend, and whichever of them did: the clause is about
    /// the MAP member, whose value is the one map, so a request has one answer however that
    /// map was built.
    #[must_use]
    pub fn refusal(&self, entries: &HashMap<String, String>) -> Option<String> {
        if entries.keys().all(|key| self.admits(key)) {
            return None;
        }
        let quoted = match self.withholds_the_map {
            true => None,
            false => {
                let rendered: Vec<(&str, String)> = entries
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.clone()))
                    .collect();
                rendered_map_in_key_order(&rendered)
            }
        };
        Some(map_key_refusal_quoting(
            self.member,
            quoted.as_deref(),
            self.min_length,
            self.max_length,
            Some(&unanchored(self.pattern)),
        ))
    }

    /// [`Self::refusal`] for a member the request may OMIT: a map no request carried holds no
    /// key to refuse.
    #[must_use]
    pub fn refusal_of(&self, entries: Option<&HashMap<String, String>>) -> Option<String> {
        self.refusal(entries?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One map of the entries given.
    fn map(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: a key is admitted exactly when it satisfies every constraint its map's KEY shape
    /// declares — both `@length` bounds, counted in characters, and the `@pattern` as the
    /// model writes it.
    ///
    /// The rows differ along what the rule generalises over: which map's key shape it is, each
    /// published bound and one past it, and the character classes either expression decides
    /// on.
    #[test]
    fn a_key_is_admitted_exactly_where_the_model_admits_it() {
        // (case, the map, the key, whether the shape admits it)
        let rows: Vec<(&str, &ConstrainedMapKeys, String, bool)> = vec![
            ("a plain tag key", &TAGS, "team".to_string(), true),
            (
                "a tag key of every character the class lists",
                &TAGS,
                "a_b.c:d/e=f+g-h@i j".to_string(),
                true,
            ),
            (
                "a tag key outside the character class",
                &TAGS,
                "team#core".to_string(),
                false,
            ),
            (
                "a non-ascii tag key, which the letter category admits",
                &TAGS,
                "trag\u{f6}die".to_string(),
                true,
            ),
            ("a tag key at the minimum", &TAGS, "k".to_string(), true),
            (
                "a tag key under the minimum",
                &TAGS,
                String::new(),
                false,
            ),
            ("a tag key at the maximum", &TAGS, "k".repeat(128), true),
            (
                "a tag key one past the maximum",
                &TAGS,
                "k".repeat(129),
                false,
            ),
            (
                "a tag key of 128 non-ascii characters, counted as characters",
                &TAGS,
                "\u{e9}".repeat(128),
                true,
            ),
            (
                "an environment variable name",
                &ENVIRONMENT_VARIABLES,
                "PATH".to_string(),
                true,
            ),
            (
                "an environment variable name carrying whitespace",
                &ENVIRONMENT_VARIABLES,
                "TWO WORDS".to_string(),
                false,
            ),
            (
                "an environment variable name at its own maximum",
                &ENVIRONMENT_VARIABLES,
                "E".repeat(256),
                true,
            ),
            (
                "an environment variable name one past it",
                &ENVIRONMENT_VARIABLES,
                "E".repeat(257),
                false,
            ),
        ];

        for (case, keys, key, admitted) in rows {
            assert_eq!(
                keys.admits(&key),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {:?}",
                keys.admits(&key)
            );
        }
    }

    /// RULE: a map holding an inadmissible key is refused with ONE counted clause at the MAP
    /// member, nesting every requirement the key shape declares — quoting the map the request
    /// carried, except where that map's values are `@sensitive`, when the clause states no
    /// value at all.
    #[test]
    fn an_inadmissible_key_is_stated_once_at_the_map_member() {
        let keys = "Map keys must satisfy constraint: [Member must have length less than or \
                    equal to 128, Member must have length greater than or equal to 1, Member \
                    must satisfy regular expression pattern: \
                    ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)]";
        let refused = TAGS
            .refusal(&map(&[("team#core", "v1")]))
            .expect("a key outside the character class is refused");
        let expected =
            format!("1 validation error detected: Value '{{team#core=v1}}' at 'tags' failed to satisfy constraint: {keys}");
        assert_eq!(
            refused, expected,
            "expected {expected:?}, got {refused:?}"
        );

        // Two offending keys of one map are still ONE clause about that one member, and the
        // map is quoted in key order however it was built.
        let refused = TAGS
            .refusal(&map(&[("z#", "2"), ("a#", "1"), ("ok", "3")]))
            .expect("the map is refused");
        assert!(
            refused.starts_with("1 validation error detected: Value '{a#=1, ok=3, z#=2}' at 'tags'"),
            "expected one clause quoting the map in key order, got {refused:?}"
        );

        // A map whose values are `@sensitive` states the same requirements and no value.
        let refused = ENVIRONMENT_VARIABLES
            .refusal(&map(&[("TWO WORDS", "a secret")]))
            .expect("a name carrying whitespace is refused");
        assert_eq!(
            refused,
            "1 validation error detected: Value at 'environmentVariables' failed to satisfy \
             constraint: Map keys must satisfy constraint: [Member must have length less than \
             or equal to 256, Member must have length greater than or equal to 1, Member must \
             satisfy regular expression pattern: [^\\s]+]",
            "expected the valueless clause, got {refused:?}"
        );
        assert!(
            !refused.contains("a secret"),
            "a sensitive value is never echoed, got {refused:?}"
        );

        // The other end of the rule: a map every key of which the shape admits is refused
        // nothing, and neither is a member the request omitted.
        assert_eq!(
            TAGS.refusal(&map(&[("team", "core"), ("env", "prod")])),
            None,
            "a map inside its key constraints is not refused"
        );
        assert_eq!(
            TAGS.refusal_of(None),
            None,
            "a member the request omitted carries no key to refuse"
        );
    }
}
