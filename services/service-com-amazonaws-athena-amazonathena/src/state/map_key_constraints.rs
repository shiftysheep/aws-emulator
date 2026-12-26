// SPDX-License-Identifier: CC0-1.0

//! The constraints a MAP's KEY is held to, and how a key outside them is refused.
//!
//! # The rule
//!
//! A map member's KEY shape is constrained exactly as any other leaf of an input is, and a
//! key outside those constraints is a bad REQUEST: it is refused before any state this
//! account holds is looked at, in the framework's own validation envelope, at the MAP member
//! the key was sent under and carrying the key shape's WHOLE declared requirement set
//! (`service_common::validation_message::map_key_refusal`) rather than the one requirement
//! this key broke — the same shape of clause a constraint one ELEMENT of a list broke is
//! stated with ([`crate::service::input_validation`]).
//!
//! It is applied HERE, in the handlers that take a map, because a map's key is the one
//! constrained leaf no walk ahead of a handler reports: that walk reads a key as a PATH
//! SEGMENT rather than as a value of its own
//! (`aws_smithy_schema_server::constraints::path`), so neither the key shape's `@length` nor
//! its `@pattern` is measured there and a key AWS refuses would otherwise be stored.
//!
//! WHICH maps: every map this model declares a constrained key shape for, which is every
//! `ParametersMap` of it — the engine configuration's additional configs, its Spark
//! properties and the properties of each of its classifications, and the parameters both
//! data-catalog writes take. The one other map of this model, a monitoring configuration's
//! log types, has a key shape that declares no constraint at all
//! (`smithy_query(query="shape",shape="LogTypeKey",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")`),
//! so there is nothing to hold its keys to.

use std::collections::HashMap;

use crate::ops::types::EngineConfiguration;

/// The `@length` minimum of `KeyString`, the key shape of every `ParametersMap` of this model
/// (`smithy_query(query="shape",shape="KeyString",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")`
/// reports `@length 1..255` and the expression below).
pub const MIN_MAP_KEY_LENGTH: i64 = 1;

/// The `@length` maximum of `KeyString`. See [`MIN_MAP_KEY_LENGTH`].
pub const MAX_MAP_KEY_LENGTH: i64 = 255;

/// The modelled `@pattern` of `KeyString`, as the model wrote it. See [`MIN_MAP_KEY_LENGTH`].
///
/// It states the same character class as the expression every `CatalogNameString` member
/// carries ([`super::CATALOG_NAME_PATTERN`]), which is why the one reading of that class
/// ([`super::printable_text_character`]) answers for a key as well.
pub const MAP_KEY_PATTERN: &str = r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$";

/// The member path a clause about the engine configuration's own maps is stated at, as a
/// violation's path spells a nested member: the lowerCamel of each member joined by a dot
/// (`aws_smithy_schema_server::constraints::path`).
pub const ENGINE_CONFIGURATION_MEMBER: &str = "engineConfiguration";

/// The member path the engine configuration a WORKGROUP CREATE carries is stated under: the
/// configuration member of the create, then the engine configuration inside it.
pub const WORK_GROUP_CONFIGURATION_MEMBER: &str = "configuration.engineConfiguration";

/// The member path the engine configuration a WORKGROUP UPDATE carries is stated under.
pub const WORK_GROUP_CONFIGURATION_UPDATES_MEMBER: &str =
    "configurationUpdates.engineConfiguration";

/// Whether `key` is a `KeyString`: inside the shape's `@length` bounds and admitted by the
/// character class [`MAP_KEY_PATTERN`] writes.
///
/// The length is counted in CHARACTERS, as a `@length` on a string shape is.
#[must_use]
pub fn is_map_key(key: &str) -> bool {
    let length = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
    (MIN_MAP_KEY_LENGTH..=MAX_MAP_KEY_LENGTH).contains(&length)
        && key.chars().all(super::printable_text_character)
}

/// The sentence a map at `member_path` holding a key outside its key shape's constraints is
/// refused with, and `None` when every key of it is a [`is_map_key`].
///
/// The clause names the map MEMBER and the whole requirement set a key has to satisfy, and
/// quotes neither the offending key nor the map it sat in — so two offending keys of one map,
/// and two constraints one key broke, are ONE validation error about one member, and the
/// sentence cannot be grown by the request.
#[must_use]
pub fn map_key_refusal(member_path: &str, map: &HashMap<String, String>) -> Option<String> {
    if map.keys().all(|key| is_map_key(key)) {
        return None;
    }
    Some(::service_common::validation_message::map_key_refusal(
        member_path,
        MIN_MAP_KEY_LENGTH,
        MAX_MAP_KEY_LENGTH,
        &crate::service::input_validation::quoted_pattern(MAP_KEY_PATTERN),
    ))
}

/// The same refusal for a map a request may have left out, and `None` for an absent one:
/// there are no keys to hold to anything.
#[must_use]
pub fn optional_map_key_refusal(
    member_path: &str,
    map: Option<&HashMap<String, String>>,
) -> Option<String> {
    map_key_refusal(member_path, map?)
}

/// The sentence an engine configuration carrying a key outside the key shape's constraints in
/// ANY of its maps is refused with, and `None` when every key of every one of them is a
/// [`is_map_key`].
///
/// `prefix` is the member path the engine configuration itself sits at, because the same
/// shape is carried by a session start, a query submission and both workgroup writes, each
/// under a member of its own — so a clause names the path the request really spelled.
///
/// The maps are judged in the order the model declares them, and the FIRST one holding a key
/// outside the constraints is the one the clause is stated at: a refusal reports one
/// validation error about one member, and a caller repairing the keys of that map reaches the
/// next one.
#[must_use]
pub fn engine_configuration_map_key_refusal(
    prefix: &str,
    configuration: &EngineConfiguration,
) -> Option<String> {
    if let Some(stated) = optional_map_key_refusal(
        &format!("{prefix}.additionalConfigs"),
        configuration.additional_configs.as_ref(),
    ) {
        return Some(stated);
    }
    if let Some(stated) = optional_map_key_refusal(
        &format!("{prefix}.sparkProperties"),
        configuration.spark_properties.as_ref(),
    ) {
        return Some(stated);
    }
    // A classification's properties are a map of the same shape, reached through the LIST the
    // configuration holds its classifications in — so the clause names the position that
    // element sat at, as a violation's path spells a collection's element: the 1-based index
    // between the collection member and the member inside it.
    configuration
        .classifications
        .iter()
        .flatten()
        .enumerate()
        .find_map(|(index, classification)| {
            optional_map_key_refusal(
                &format!("{prefix}.classifications.{}.properties", index + 1),
                classification.properties.as_ref(),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::Classification;

    /// The requirement set a clause about a map's keys states, as this service renders it —
    /// written out here rather than read off the implementation, so a clause that lost a
    /// requirement or renamed the member fails the row.
    fn expected(member_path: &str) -> String {
        format!(
            "1 validation error detected: Value at '{member_path}' failed to satisfy \
             constraint: Map keys must satisfy constraint: [Member must have length less than \
             or equal to 255, Member must have length greater than or equal to 1, Member must \
             satisfy regular expression pattern: \
             [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*]"
        )
    }

    /// One map holding `key`.
    fn map_of(key: &str) -> HashMap<String, String> {
        HashMap::from([(key.to_string(), "a value".to_string())])
    }

    /// RULE: a key outside the key shape's `@length` or its character class is refused at the
    /// map member with the shape's whole requirement set; every key the shape admits is
    /// accepted.
    ///
    /// The rows span both length bounds and one step past each, a key outside the character
    /// class, and keys of the forms the class admits.
    #[test]
    fn a_key_outside_its_shapes_constraints_is_refused_at_the_map_member() {
        // (case, the key, whether the shape admits it)
        let rows: &[(&str, String, bool)] = &[
            ("the shortest key the shape admits", "k".to_string(), true),
            (
                "the longest key the shape admits",
                "k".repeat(255),
                true,
            ),
            ("one character past the maximum", "k".repeat(256), false),
            ("far past the maximum", "k".repeat(4_096), false),
            ("a key of no characters at all", String::new(), false),
            (
                "a key holding a control character the class excludes",
                "note\u{1}key".to_string(),
                false,
            ),
            (
                "a key of the characters the class names outside ASCII",
                "clé\u{10000}".to_string(),
                true,
            ),
            ("a key holding the tab the class names", "a\tb".to_string(), true),
        ];
        for (case, key, admitted) in rows {
            let stated = map_key_refusal("parameters", &map_of(key));
            assert_eq!(
                stated.as_deref(),
                (!admitted).then(|| expected("parameters")).as_deref(),
                "case {case:?}: expected {admitted} to decide the refusal, got {stated:?}"
            );
        }
    }

    /// RULE: every map an engine configuration carries is judged, and the clause names the
    /// path that map really sat at under the member the configuration itself was sent as.
    #[test]
    fn every_map_of_an_engine_configuration_is_judged_at_its_own_path() {
        let outside = "k".repeat(256);
        // (case, the configuration, the path a clause is stated at)
        let rows: Vec<(&str, EngineConfiguration, Option<String>)> = vec![
            (
                "a configuration whose maps are all admitted",
                EngineConfiguration {
                    additional_configs: Some(map_of("NotebookId")),
                    ..EngineConfiguration::default()
                },
                None,
            ),
            (
                "an over-long additional-config key",
                EngineConfiguration {
                    additional_configs: Some(map_of(&outside)),
                    ..EngineConfiguration::default()
                },
                Some("engineConfiguration.additionalConfigs".to_string()),
            ),
            (
                "an over-long Spark-property key",
                EngineConfiguration {
                    spark_properties: Some(map_of(&outside)),
                    ..EngineConfiguration::default()
                },
                Some("engineConfiguration.sparkProperties".to_string()),
            ),
            (
                "an over-long key in the second classification's properties",
                EngineConfiguration {
                    classifications: Some(vec![
                        Classification {
                            name: Some("athena-query-engine-properties".to_string()),
                            properties: Some(map_of("max-dpu-count")),
                        },
                        Classification {
                            name: Some("athena-query-engine-properties".to_string()),
                            properties: Some(map_of(&outside)),
                        },
                    ]),
                    ..EngineConfiguration::default()
                },
                Some("engineConfiguration.classifications.2.properties".to_string()),
            ),
        ];
        for (case, configuration, path) in &rows {
            let stated =
                engine_configuration_map_key_refusal(ENGINE_CONFIGURATION_MEMBER, configuration);
            assert_eq!(
                stated.as_deref(),
                path.as_deref().map(expected).as_deref(),
                "case {case:?}: expected a clause at {path:?}, got {stated:?}"
            );
        }
    }
}
