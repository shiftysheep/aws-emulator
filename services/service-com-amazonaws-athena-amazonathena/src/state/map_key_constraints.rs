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

/// The member of an engine configuration carrying the LIST of classifications, as a
/// violation's path spells a member: the lowerCamel of `Classifications`
/// (`aws_smithy_schema_server::constraints::path::member`).
pub const CLASSIFICATIONS_MEMBER: &str = "classifications";

/// The member one classification carries its MAP of properties under, spelled the same way;
/// see [`CLASSIFICATIONS_MEMBER`].
pub const PROPERTIES_MEMBER: &str = "properties";

/// The member path the engine configuration a WORKGROUP CREATE carries is stated under: the
/// configuration member of the create, then the engine configuration inside it.
pub const WORK_GROUP_CONFIGURATION_MEMBER: &str = "configuration.engineConfiguration";

/// The member path the engine configuration a WORKGROUP UPDATE carries is stated under.
pub const WORK_GROUP_CONFIGURATION_UPDATES_MEMBER: &str =
    "configurationUpdates.engineConfiguration";

/// The `@length` minimum of `ParametersMapValue`, the VALUE shape of every `ParametersMap` of
/// this model
/// (`smithy_query(query="shape",shape="ParametersMap",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")`
/// reports its value target and `@length 0..51200`).
pub const MIN_MAP_VALUE_LENGTH: i64 = 0;

/// The `@length` maximum of `ParametersMapValue`. See [`MIN_MAP_VALUE_LENGTH`].
pub const MAX_MAP_VALUE_LENGTH: i64 = 51_200;

/// What a VALUE of such a map has to satisfy, in the order a clause states the requirements:
/// the `@length` maximum, then its minimum — the order a clause about a map's KEYS states them
/// in as well (`service_common::validation_message::map_key_refusal`), each sentence the
/// framework's own.
#[must_use]
pub fn map_value_requirements() -> Vec<String> {
    use ::aws_smithy_schema_server::constraints::ViolationKind;
    use ::service_common::validation_message::requirement;

    vec![
        requirement(ViolationKind::MaxLength(MAX_MAP_VALUE_LENGTH)),
        requirement(ViolationKind::MinLength(MIN_MAP_VALUE_LENGTH)),
    ]
}

/// Every MAP member of this model, as a violation's path spells it — the lowerCamel of each
/// member name — in the order a path is read for them.
///
/// The `ParametersMap` members: the engine configuration's additional configs and its Spark
/// properties, the properties one classification carries, and the parameters both data-catalog
/// writes take. The one other map of this model, a monitoring configuration's log types, is
/// deliberately absent: its key and value shapes declare no constraint at all, so no clause is
/// ever stated at it.
pub const MAP_MEMBERS: &[&str] = &[
    "additionalConfigs",
    "sparkProperties",
    PROPERTIES_MEMBER,
    "parameters",
];

/// The MAP member the violation path `path` names an ENTRY of, and `None` for a path that
/// names no entry of a map of this model.
///
/// The member is found from the FRONT of the path, by the SHORTEST prefix whose last segment
/// names one of [`MAP_MEMBERS`] and which has at least one segment after it: a key is a value
/// the CALLER chose and may itself carry a dot (`spark.sql.shuffle.partitions`) or be spelled
/// exactly like a member of this model, so splitting a path at its last dot would read such a
/// key as the member.
#[must_use]
pub fn map_of_entry(path: &str) -> Option<&str> {
    let mut offset = 0_usize;
    for segment in path.split('.') {
        let after = offset.saturating_add(segment.len());
        if MAP_MEMBERS.contains(&segment) && after < path.len() {
            return Some(&path[..after]);
        }
        offset = after.saturating_add(1);
    }
    None
}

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
/// The clause names the map MEMBER, the whole requirement set a key has to satisfy, and the
/// MAP that member held — so two offending keys of one map, and two constraints one key broke,
/// are ONE validation error about one member: the clause reports the value at the member it
/// names, exactly as a clause about any other member does, and cannot be grown by adding
/// another offending key.
///
/// The map is rendered the one way this workspace renders a map-valued member
/// (`service_common::validation::rendered_map_in_key_order`): `{<key>=<value>, …}` in key
/// order, which is the order a map reaching a handler as the built input's own unordered map
/// can be stated in twice alike. A rendering past the largest value a clause quotes, and one
/// holding a character a message cannot carry, state no value at all
/// ([`quoted_map`]).
#[must_use]
pub fn map_key_refusal(member_path: &str, map: &HashMap<String, String>) -> Option<String> {
    if map.keys().all(|key| is_map_key(key)) {
        return None;
    }
    Some(
        ::service_common::validation_message::map_key_refusal_quoting(
            member_path,
            quoted_map(map).as_deref(),
            MIN_MAP_KEY_LENGTH,
            MAX_MAP_KEY_LENGTH,
            Some(&crate::service::input_validation::quoted_pattern(
                MAP_KEY_PATTERN,
            )),
        ),
    )
}

/// The map as a clause quotes it, and `None` where the clause states no value at all: a
/// rendering past the largest value a clause of this service carries, and one holding a
/// character a response document cannot carry.
///
/// What a document cannot carry is the pair of rules the wire already states: the C0 controls
/// other than the tab, the newline and the carriage return, which have no written form at all
/// and which this service leaves out of every clause
/// ([`crate::service::input_validation::statable_in_a_message`]), and the two NON-CHARACTERS at
/// the end of the basic plane, which are permanently unassigned and not for interchange — the
/// same pair the key shape's own character class stops short of ([`MAP_KEY_PATTERN`] admits up
/// to `U+FFFD`). Recorded behaviour on both sides of it: a clause about a map whose key carries
/// a NEWLINE quotes the map, and one about a map whose key carries a control character or one
/// of those non-characters quotes nothing.
///
/// It is a fact of the rendering, so it holds for every map of every operation.
fn quoted_map(map: &HashMap<String, String>) -> Option<String> {
    let entries: Vec<(&str, String)> = map
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    let rendered = ::service_common::validation::rendered_map_in_key_order(&entries)?;
    carried_in_a_document(&rendered).then_some(rendered)
}

/// Whether `rendered` is text a response document can carry; see [`quoted_map`].
fn carried_in_a_document(rendered: &str) -> bool {
    crate::service::input_validation::statable_in_a_message(rendered)
        && !rendered
            .chars()
            .any(|character| matches!(character, '\u{FFFE}' | '\u{FFFF}'))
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
    // element sat at, as a violation's path spells a step into a collection's element: the
    // element's 1-based index AND the collection step after it, before the member inside the
    // element. Spelled by the shared path builder
    // (`service_common::validation::element_member_path`), which is the one place that
    // grammar is written, so a clause this service words and a clause the framework's own
    // walk words name one position the same way.
    configuration
        .classifications
        .iter()
        .flatten()
        .enumerate()
        .find_map(|(index, classification)| {
            optional_map_key_refusal(
                &::service_common::validation::element_member_path(
                    &format!("{prefix}.{CLASSIFICATIONS_MEMBER}"),
                    index,
                    PROPERTIES_MEMBER,
                ),
                classification.properties.as_ref(),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::Classification;

    /// The requirement set a clause about a map's keys states, as this service renders it,
    /// quoting `quoted` of the map — written out here rather than read off the implementation,
    /// so a clause that lost a requirement, dropped the value half or renamed the member fails
    /// the row.
    fn expected_quoting(member_path: &str, quoted: Option<&str>) -> String {
        let value = match quoted {
            Some(map) => format!("Value '{map}' at"),
            None => "Value at".to_string(),
        };
        format!(
            "1 validation error detected: {value} '{member_path}' failed to satisfy \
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

    /// What a clause quotes of that map: its rendering, and nothing where a response document
    /// cannot carry it.
    fn quoted_of(key: &str) -> Option<String> {
        let rendered = format!("{{{key}=a value}}");
        carried_in_a_document(&rendered).then_some(rendered)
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
                (!admitted)
                    .then(|| expected_quoting("parameters", quoted_of(key).as_deref()))
                    .as_deref(),
                "case {case:?}: expected {admitted} to decide the refusal, got {stated:?}"
            );
        }
    }

    /// RULE: a clause about a map's keys quotes the MAP that member held, and states no value
    /// where that rendering is one a response document cannot carry.
    ///
    /// The rows span a map of one entry, a map of several (quoted in key order, whatever order
    /// they were written in), a value carrying the whitespace a document does carry, a key and
    /// a value carrying a control character it does not, a key carrying each non-character at
    /// the end of the basic plane, and a map whose rendering is past the largest value a clause
    /// carries.
    #[test]
    fn a_clause_quotes_the_map_the_member_held() {
        // (case, the map, what a clause quotes of it)
        let rows: Vec<(&str, HashMap<String, String>, Option<String>)> = vec![
            (
                "a map of one entry, whose rendering a document does carry",
                map_of("k\n"),
                Some("{k\n=a value}".to_string()),
            ),
            (
                "a map of several entries, quoted in key order",
                HashMap::from([
                    ("zeta\n".to_string(), "last".to_string()),
                    ("alpha".to_string(), "middle".to_string()),
                ]),
                Some("{alpha=middle, zeta\n=last}".to_string()),
            ),
            (
                "a value carrying a newline, which a document does carry",
                HashMap::from([("k\n".to_string(), "a\nvalue".to_string())]),
                Some("{k\n=a\nvalue}".to_string()),
            ),
            (
                "a key carrying a control character",
                map_of("k\u{1f}"),
                None,
            ),
            (
                "a value carrying one",
                HashMap::from([("k\n".to_string(), "a\u{1f}value".to_string())]),
                None,
            ),
            (
                "a key carrying the non-character U+FFFE",
                map_of("k\u{fffe}"),
                None,
            ),
            (
                "a key carrying the non-character U+FFFF",
                map_of("k\u{ffff}"),
                None,
            ),
            (
                "a map whose rendering is past the largest value a clause carries",
                HashMap::from([("k\n".to_string(), "v".repeat(64 * 1024))]),
                None,
            ),
        ];
        for (case, map, quoted) in &rows {
            let stated = map_key_refusal("parameters", map);
            assert_eq!(
                stated.as_deref(),
                Some(expected_quoting("parameters", quoted.as_deref())).as_deref(),
                "case {case:?}: expected the clause to quote {quoted:?}, got {stated:?}"
            );
        }
    }

    /// RULE: every map an engine configuration carries is judged, and the clause names the
    /// path that map really sat at under the member the configuration itself was sent as,
    /// quoting the map that member held.
    #[test]
    fn every_map_of_an_engine_configuration_is_judged_at_its_own_path() {
        let outside = "k".repeat(256);
        let quoted = quoted_of(&outside);
        // (case, the configuration, the path a clause is stated at, what it quotes)
        let rows: Vec<(&str, EngineConfiguration, Option<String>, Option<String>)> = vec![
            (
                "a configuration whose maps are all admitted",
                EngineConfiguration {
                    additional_configs: Some(map_of("NotebookId")),
                    ..EngineConfiguration::default()
                },
                None,
                None,
            ),
            (
                "an over-long additional-config key",
                EngineConfiguration {
                    additional_configs: Some(map_of(&outside)),
                    ..EngineConfiguration::default()
                },
                Some("engineConfiguration.additionalConfigs".to_string()),
                quoted.clone(),
            ),
            (
                "an over-long Spark-property key",
                EngineConfiguration {
                    spark_properties: Some(map_of(&outside)),
                    ..EngineConfiguration::default()
                },
                Some("engineConfiguration.sparkProperties".to_string()),
                quoted.clone(),
            ),
            (
                "an over-long key in the first classification's properties",
                EngineConfiguration {
                    classifications: Some(vec![Classification {
                        name: Some("athena-query-engine-properties".to_string()),
                        properties: Some(map_of(&outside)),
                    }]),
                    ..EngineConfiguration::default()
                },
                Some("engineConfiguration.classifications.1.member.properties".to_string()),
                quoted.clone(),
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
                Some("engineConfiguration.classifications.2.member.properties".to_string()),
                quoted.clone(),
            ),
        ];
        for (case, configuration, path, quoted) in &rows {
            let stated =
                engine_configuration_map_key_refusal(ENGINE_CONFIGURATION_MEMBER, configuration);
            assert_eq!(
                stated.as_deref(),
                path.as_deref()
                    .map(|path| expected_quoting(path, quoted.as_deref()))
                    .as_deref(),
                "case {case:?}: expected a clause at {path:?}, got {stated:?}"
            );
        }

        // The same grammar under the member a WORKGROUP WRITE carries the configuration as:
        // the path a clause names is the one the request really spelled, the collection step
        // included.
        let nested = EngineConfiguration {
            classifications: Some(vec![Classification {
                name: Some("athena-query-engine-properties".to_string()),
                properties: Some(map_of(&outside)),
            }]),
            ..EngineConfiguration::default()
        };
        for (case, prefix, path) in [
            (
                "a workgroup create",
                WORK_GROUP_CONFIGURATION_MEMBER,
                "configuration.engineConfiguration.classifications.1.member.properties",
            ),
            (
                "a workgroup update",
                WORK_GROUP_CONFIGURATION_UPDATES_MEMBER,
                "configurationUpdates.engineConfiguration.classifications.1.member.properties",
            ),
        ] {
            let stated = engine_configuration_map_key_refusal(prefix, &nested);
            assert_eq!(
                stated.as_deref(),
                Some(expected_quoting(path, quoted.as_deref())).as_deref(),
                "case {case:?}: expected a clause at {path:?}, got {stated:?}"
            );
        }
    }
}
