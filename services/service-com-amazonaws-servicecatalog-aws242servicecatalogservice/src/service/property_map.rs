// SPDX-License-Identifier: CC0-1.0

//! The clause this service states for a `ProvisionedProductProperties` KEY the model does not
//! admit, and the check behind it.
//!
//! A map's KEY is the one constraint class no walk ahead of a handler reports: that walk treats
//! a key as a path SEGMENT rather than as a constrained leaf
//! (`vendor/smithy-schema-server/src/constraints.rs`), and codegen attaches a map member's
//! element constraints for its VALUES only — so a key outside the set its shape declares
//! reaches the handler and would be written to state. Every OTHER constraint of that map is
//! refused before any handler runs: its own `@length` through the collection pass of
//! [`super::submitted_collections`], and the `@length` its value shape declares through the
//! framework's own validating walk.
//!
//! The clause is stated at the MAP MEMBER, quoting the map the request carried and listing the
//! whole set a key of it has to satisfy, through the fleet's own statement of that clause
//! (`service_common::validation_message::map_key_requirements_refusal` over `…::requirement`):
//! nothing of the sentence is spelled here, so a clause about a key reads exactly like one
//! about a member the walk did report. What this module states is only which keys the model
//! admits, and in which order this service lists them.

/// The member path a clause about the properties map is stated at, as a violation spells one
/// (lowerCamel, `aws_smithy_schema_server::constraints::path`).
const PROPERTIES_MEMBER_PATH: &str = "provisionedProductProperties";

/// The order this service states `PropertyKey`'s value set in when it refuses a key outside
/// it: the order the MODEL declares that enum's members in
/// (`smithy_query query="shape" shape="PropertyKey"`: `OWNER` | `LAUNCH_ROLE`), which is not
/// the order the generated value list holds them in.
///
/// Fixed text per enum: no member of the request and nothing in the store varies it.
/// [`stated_property_keys_hold_every_modelled_value`] pins it against the generated list, so a
/// refusal can never advertise a value the enum does not admit, nor leave one out.
const STATED_PROPERTY_KEYS: &[&str] = &["OWNER", "LAUNCH_ROLE"];

/// `PropertyKey`'s declared `@length` bounds
/// (`smithy_query query="shape" shape="PropertyKey"`: `@length` 1..128), which a clause about a
/// key of this map lists beside that key shape's value set.
const MAX_PROPERTY_KEY: i64 = 128;
const MIN_PROPERTY_KEY: i64 = 1;

/// The whole refusal a `ProvisionedProductProperties` map carrying a key the model's
/// `PropertyKey` does not admit earns, or `None` for a map every key of which it does.
#[must_use]
pub(crate) fn property_key_refusal(
    properties: &::std::collections::HashMap<String, String>,
) -> Option<String> {
    if properties
        .keys()
        .all(|key| STATED_PROPERTY_KEYS.contains(&key.as_str()))
    {
        return None;
    }
    // The clause quotes the map in KEY order, which is the one order the built input has.
    let mut entries: Vec<(&str, String)> = properties
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
    let quoted = ::service_common::validation::rendered_map_in_key_order(&entries);
    Some(
        ::service_common::validation_message::map_key_requirements_refusal(
            PROPERTIES_MEMBER_PATH,
            quoted.as_deref(),
            // What a key has to satisfy is the WHOLE set `PropertyKey` declares — its `@length`
            // bounds and its value set, in the order a clause lists a key's requirements —
            // each sentence the framework's own, and the value set in the order this service
            // lists it ([`STATED_PROPERTY_KEYS`]).
            &[
                ::service_common::validation_message::requirement(
                    ::aws_smithy_schema_server::constraints::ViolationKind::MaxLength(
                        MAX_PROPERTY_KEY,
                    ),
                ),
                ::service_common::validation_message::requirement(
                    ::aws_smithy_schema_server::constraints::ViolationKind::MinLength(
                        MIN_PROPERTY_KEY,
                    ),
                ),
                ::service_common::validation_message::requirement(
                    ::aws_smithy_schema_server::constraints::ViolationKind::EnumValue(
                        STATED_PROPERTY_KEYS
                            .iter()
                            .map(|value| (*value).to_string())
                            .collect(),
                    ),
                ),
            ],
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::PROPERTY_KEY_VALUES;

    /// The value set this service STATES holds exactly the values the model declares for
    /// `PropertyKey`, reordered and nothing else: a refusal may not advertise a value the enum
    /// does not admit, nor leave one of its values out.
    #[test]
    fn stated_property_keys_hold_every_modelled_value() {
        let mut stated: Vec<&str> = STATED_PROPERTY_KEYS.to_vec();
        let mut modelled: Vec<&str> = PROPERTY_KEY_VALUES.to_vec();
        stated.sort_unstable();
        modelled.sort_unstable();
        assert_eq!(
            stated, modelled,
            "expected the stated set to hold every modelled PropertyKey, got \
             {STATED_PROPERTY_KEYS:?} against {PROPERTY_KEY_VALUES:?}"
        );
    }

    /// One row of the properties-map table: the entries the request carried, and the
    /// requirement the clause refusing it must state (`None` for a map every key of which the
    /// model admits).
    struct PropertyMapRow<'row> {
        case: &'row str,
        entries: Vec<(&'row str, &'row str)>,
        requirement: Option<&'row str>,
    }

    /// The set a clause states for a key outside `PropertyKey`: the whole set that key shape
    /// declares, in the order a clause lists a key's requirements.
    const KEY_SET: &str =
        "Map keys must satisfy constraint: [Member must have length less than or equal to 128, \
         Member must have length greater than or equal to 1, Member must satisfy enum value \
         set: [OWNER, LAUNCH_ROLE]]";

    /// A map every key of which the model admits earns no refusal; one carrying any other key
    /// earns a clause stating the map and the whole set a key of it has to satisfy.
    ///
    /// The rows differ along how many entries the map holds, which of them the model admits,
    /// where the offending key sits and how long the values are.
    #[test]
    fn a_key_outside_the_modelled_set_is_refused_about_the_map() {
        let map = |entries: &[(&str, &str)]| {
            entries
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect::<::std::collections::HashMap<String, String>>()
        };
        // `PropertyValue` admits up to 1024 characters: a value of that length is no key's
        // business, so a map carrying one and nothing else earns no clause here.
        let longest = "v".repeat(1024);
        let cases = vec![
            PropertyMapRow {
                case: "one admitted key",
                entries: vec![("OWNER", "arn")],
                requirement: None,
            },
            PropertyMapRow {
                case: "every admitted key",
                entries: vec![("OWNER", "arn"), ("LAUNCH_ROLE", "role")],
                requirement: None,
            },
            PropertyMapRow {
                case: "no entry at all",
                entries: vec![],
                requirement: None,
            },
            PropertyMapRow {
                case: "an empty value, the shortest admitted",
                entries: vec![("OWNER", "")],
                requirement: None,
            },
            PropertyMapRow {
                case: "a value of exactly the declared length",
                entries: vec![("OWNER", longest.as_str())],
                requirement: None,
            },
            PropertyMapRow {
                case: "one key the model does not admit",
                entries: vec![("P001", "v")],
                requirement: Some(KEY_SET),
            },
            PropertyMapRow {
                case: "an admitted key beside one the model does not admit",
                entries: vec![("OWNER", "arn"), ("P001", "v")],
                requirement: Some(KEY_SET),
            },
        ];
        for row in &cases {
            let case = row.case;
            let answered = property_key_refusal(&map(&row.entries));
            assert_eq!(
                answered.is_some(),
                row.requirement.is_some(),
                "case {case:?}: expected the map to {} refused, got {answered:?}",
                if row.requirement.is_some() {
                    "be"
                } else {
                    "not be"
                }
            );
            if let (Some(stated), Some(requirement)) = (answered, row.requirement) {
                assert!(
                    stated.starts_with("1 validation error detected: Value '{")
                        && stated.contains(&format!("' at '{PROPERTIES_MEMBER_PATH}' failed to "))
                        && stated.ends_with(requirement),
                    "case {case:?}: expected a clause stating {requirement:?}, got {stated:?}"
                );
            }
        }
    }
}
