// SPDX-License-Identifier: CC0-1.0

//! The device filter language: which filters the service can apply, and which devices one
//! selects.
//!
//! A `DeviceFilter` names an attribute of a device, an operator, and one or more values to
//! compare that attribute against. Two rules govern it, both the model's own
//! (`smithy_query(query="doc",shape="DeviceFilter",member="attribute")` and `member="values"`):
//!
//! * every attribute supports only SOME operators — "The supported operators for each
//!   attribute are provided in the following list" — so a filter pairing an attribute with
//!   an operator that list does not give it is a bad argument rather than a selection that
//!   matches nothing;
//! * "The IN and NOT_IN operators can take a values array that has more than one element.
//!   The other operators require an array with a single element."
//!
//! What an operator MEANS follows the attribute it is applied to: `CONTAINS` is a substring
//! of a text attribute and membership of a multi-valued one, and the ordering operators are
//! available only to `OS_VERSION`, whose values are version numbers and are therefore ordered
//! by their numbering rather than as text (`9` precedes `10`).
//!
//! The judgement lives here, beside the fleet it selects over, because the operations that
//! take device filters all apply the same one.

use std::cmp::Ordering;

use ::version_compare::Cmp;

use super::device_fleet::{FleetDevice, FLEET_TYPE_PUBLIC};
use crate::ops::types::DeviceFilter;

/// The `RuleOperator` values, as `smithy_query(query="shape",shape="RuleOperator")` names
/// them.
const EQUALS: &str = "EQUALS";
const LESS_THAN: &str = "LESS_THAN";
const LESS_THAN_OR_EQUALS: &str = "LESS_THAN_OR_EQUALS";
const GREATER_THAN: &str = "GREATER_THAN";
const GREATER_THAN_OR_EQUALS: &str = "GREATER_THAN_OR_EQUALS";
const IN: &str = "IN";
const NOT_IN: &str = "NOT_IN";
const CONTAINS: &str = "CONTAINS";

/// Every attribute `DeviceFilterAttribute` names, with the operators that attribute
/// supports.
///
/// Both columns are the model's own: the attributes are the enum's values
/// (`smithy_query(query="shape",shape="DeviceFilterAttribute")`) and each row's operators are
/// the "Supported operators" its `DeviceFilter$attribute` documentation states, in the order
/// that documentation lists them.
const SUPPORTED_OPERATORS: [(&str, &[&str]); 13] = [
    ("ARN", &[EQUALS, IN, NOT_IN]),
    ("PLATFORM", &[EQUALS]),
    (
        "OS_VERSION",
        &[
            EQUALS,
            GREATER_THAN,
            GREATER_THAN_OR_EQUALS,
            IN,
            LESS_THAN,
            LESS_THAN_OR_EQUALS,
            NOT_IN,
        ],
    ),
    ("MODEL", &[CONTAINS, EQUALS, IN, NOT_IN]),
    ("AVAILABILITY", &[EQUALS]),
    ("FORM_FACTOR", &[EQUALS]),
    ("DEVICE_TYPE", &[EQUALS]),
    ("MANUFACTURER", &[EQUALS, IN, NOT_IN]),
    ("REMOTE_ACCESS_ENABLED", &[EQUALS]),
    ("REMOTE_DEBUG_ENABLED", &[EQUALS]),
    ("INSTANCE_ARN", &[EQUALS, IN, NOT_IN]),
    ("INSTANCE_LABELS", &[CONTAINS]),
    ("FLEET_TYPE", &[EQUALS]),
];

/// The operators `attribute` supports, or `None` when the model names no such attribute.
pub fn supported_operators(attribute: &str) -> Option<&'static [&'static str]> {
    SUPPORTED_OPERATORS
        .iter()
        .find(|(name, _)| *name == attribute)
        .map(|(_, operators)| *operators)
}

/// Why `filter` is not a filter the service can apply, or `None` when it is one.
///
/// The returned sentence is the whole `ArgumentException` message. Device Farm words a
/// member it cannot accept `Invalid <member> <value>` (see
/// [`super::invalid_arn_message`]), and the model states per attribute which operators it
/// supports ("Supported operators: …") and what value count each operator takes ("The other
/// operators require an array with a single element") — so the refusal names the pair it
/// judged and then that documented clause. Every variable part is read off the request's own
/// filter.
pub fn filter_refusal(filter: &DeviceFilter) -> Option<String> {
    let Some(operators) = supported_operators(&filter.attribute) else {
        // Unreachable from the wire: `DeviceFilter$attribute` is a modelled enum, so a value
        // the model does not name is refused before any handler runs.
        return Some(format!(
            "Invalid device filter attribute {}",
            filter.attribute
        ));
    };
    if !operators.contains(&filter.operator.as_str()) {
        return Some(format!(
            "Invalid operator {} for attribute {}. Supported operators: {}",
            filter.operator,
            filter.attribute,
            operators.join(", ")
        ));
    }
    if takes_many_values(&filter.operator) {
        if filter.values.is_empty() {
            return Some(format!(
                "The {} operator requires an array with at least one element",
                filter.operator
            ));
        }
    } else if filter.values.len() != 1 {
        return Some(format!(
            "The {} operator requires an array with a single element",
            filter.operator
        ));
    }
    None
}

/// Whether `operator` compares against a SET of values rather than one.
fn takes_many_values(operator: &str) -> bool {
    matches!(operator, IN | NOT_IN)
}

/// Whether the device published at `arn` satisfies every filter of `filters`.
///
/// Filters narrow: a device is selected only when each one of them selects it.
pub fn selects(device: &FleetDevice, arn: &str, filters: &[DeviceFilter]) -> bool {
    filters
        .iter()
        .all(|filter| selects_one(device, arn, filter))
}

/// Whether one filter selects the device published at `arn`.
fn selects_one(device: &FleetDevice, arn: &str, filter: &DeviceFilter) -> bool {
    let values = filter.values.as_slice();
    match attribute_of(device, arn, &filter.attribute) {
        // An attribute the service does not select on narrows nothing.
        Some(Attribute::Ignored) => true,
        Some(Attribute::Text(text)) => match filter.operator.as_str() {
            // The arity rule leaves EQUALS exactly one value, so "any value equals" IS
            // equality for it, and set membership for IN.
            EQUALS | IN => values.iter().any(|value| value == text),
            NOT_IN => !values.iter().any(|value| value == text),
            CONTAINS => values.iter().any(|value| text.contains(value.as_str())),
            _ => false,
        },
        Some(Attribute::Version(version)) => match filter.operator.as_str() {
            EQUALS | IN => values
                .iter()
                .any(|value| version_ordering(version, value) == Some(Ordering::Equal)),
            NOT_IN => !values
                .iter()
                .any(|value| version_ordering(version, value) == Some(Ordering::Equal)),
            LESS_THAN => ordered(version, values, &[Ordering::Less]),
            LESS_THAN_OR_EQUALS => ordered(version, values, &[Ordering::Less, Ordering::Equal]),
            GREATER_THAN => ordered(version, values, &[Ordering::Greater]),
            GREATER_THAN_OR_EQUALS => {
                ordered(version, values, &[Ordering::Greater, Ordering::Equal])
            }
            _ => false,
        },
        Some(Attribute::Flag(flag)) => match filter.operator.as_str() {
            EQUALS => values
                .iter()
                .any(|value| parse_flag(value) == Some(flag)),
            _ => false,
        },
        Some(Attribute::Members(members)) => match filter.operator.as_str() {
            EQUALS | IN => members
                .iter()
                .any(|member| values.iter().any(|value| value == member)),
            // A device none of whose members is in the set is not in it — a device with no
            // members at all included.
            NOT_IN => !members
                .iter()
                .any(|member| values.iter().any(|value| value == member)),
            // A multi-valued attribute CONTAINS the value when one of its members IS that
            // value: the label of a device instance is matched whole, not as a substring.
            CONTAINS => members
                .iter()
                .any(|member| values.iter().any(|value| value == member)),
            _ => false,
        },
        None => false,
    }
}

/// Whether the device's `version` orders against one of `values` in one of `wanted` ways.
fn ordered(version: &str, values: &[String], wanted: &[Ordering]) -> bool {
    values.iter().any(|value| {
        version_ordering(version, value).is_some_and(|ordering| wanted.contains(&ordering))
    })
}

/// What a device answers for one filter attribute, and how that answer is compared.
enum Attribute<'a> {
    /// One text value: compared whole for equality and membership, and as a substring for
    /// CONTAINS.
    Text(&'a str),
    /// One version number: ordered by its numbering rather than as text.
    Version(&'a str),
    /// A flag the filter states as TRUE or FALSE.
    Flag(bool),
    /// The values the device's instances carry for the attribute, of which there may be none.
    Members(Vec<String>),
    /// An attribute the service does not select on at all.
    Ignored,
}

/// What the device published at `arn` answers for `attribute`, or `None` when the model
/// names no such attribute.
fn attribute_of<'a>(
    device: &'a FleetDevice,
    arn: &'a str,
    attribute: &str,
) -> Option<Attribute<'a>> {
    match attribute {
        "ARN" => Some(Attribute::Text(arn)),
        "PLATFORM" => Some(Attribute::Text(device.platform)),
        "OS_VERSION" => Some(Attribute::Version(device.os)),
        "MODEL" => Some(Attribute::Text(device.model)),
        "AVAILABILITY" => Some(Attribute::Text(device.availability)),
        "FORM_FACTOR" => Some(Attribute::Text(device.form_factor)),
        "DEVICE_TYPE" => Some(Attribute::Text(device.device_type)),
        "MANUFACTURER" => Some(Attribute::Text(device.manufacturer)),
        "REMOTE_ACCESS_ENABLED" => Some(Attribute::Flag(device.remote_access_enabled)),
        // "Because remote debugging is no longer supported, this filter is ignored."
        "REMOTE_DEBUG_ENABLED" => Some(Attribute::Ignored),
        // Both instance attributes are read off the device's instances, and a device the
        // service publishes to every account has none: an account's own device instances are
        // what carries an instance ARN and its labels.
        "INSTANCE_ARN" | "INSTANCE_LABELS" => Some(Attribute::Members(Vec::new())),
        "FLEET_TYPE" => Some(Attribute::Text(FLEET_TYPE_PUBLIC)),
        _ => None,
    }
}

/// How the version `left` orders against the version `right`, or `None` when either is not a
/// version number at all.
///
/// A version is ordered by its numbering — component by component, numerically — which is
/// what makes `9` precede `10` where text ordering puts it after. The comparison itself comes
/// from the maintained `version-compare` crate rather than from a parser written here.
fn version_ordering(left: &str, right: &str) -> Option<Ordering> {
    match ::version_compare::compare(left, right) {
        Ok(Cmp::Lt) => Some(Ordering::Less),
        Ok(Cmp::Eq) => Some(Ordering::Equal),
        Ok(Cmp::Gt) => Some(Ordering::Greater),
        // `compare` answers only those three; anything else is a value it could not read as
        // a version, which no ordering selects.
        Ok(_) | Err(()) => None,
    }
}

/// The flag `value` states, per the model's "Valid values are TRUE or FALSE", or `None` when
/// it states neither.
fn parse_flag(value: &str) -> Option<bool> {
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::device_fleet::FLEET;
    use super::*;

    /// A filter of the three members, for a table row.
    fn filter(attribute: &str, operator: &str, values: &[&str]) -> DeviceFilter {
        DeviceFilter {
            attribute: attribute.to_string(),
            operator: operator.to_string(),
            values: values.iter().map(|value| (*value).to_string()).collect(),
        }
    }

    /// RULE: an attribute supports only the operators the model lists for it, so every other
    /// operator is refused — and each one it does list is accepted.
    #[test]
    fn an_operator_an_attribute_does_not_support_is_refused() {
        let every_operator = [
            EQUALS,
            LESS_THAN,
            LESS_THAN_OR_EQUALS,
            GREATER_THAN,
            GREATER_THAN_OR_EQUALS,
            IN,
            NOT_IN,
            CONTAINS,
        ];
        for (attribute, supported) in SUPPORTED_OPERATORS {
            for operator in every_operator {
                // A value list of the arity this operator wants, so the only judgement under
                // test is the attribute/operator pair.
                let values: &[&str] = if takes_many_values(operator) {
                    &["a", "b"]
                } else {
                    &["a"]
                };
                let refusal = filter_refusal(&filter(attribute, operator, values));
                if supported.contains(&operator) {
                    assert!(
                        refusal.is_none(),
                        "case {attribute} {operator}: expected the documented pair to be \
                         accepted, got {refusal:?}"
                    );
                } else {
                    let message = refusal.unwrap_or_default();
                    assert!(
                        message.contains(attribute) && message.contains(operator),
                        "case {attribute} {operator}: expected a refusal naming both, got \
                         {message:?}"
                    );
                }
            }
        }
    }

    /// RULE: IN and NOT_IN take a set of values; every other operator takes exactly one.
    #[test]
    fn the_value_count_an_operator_takes_is_enforced() {
        // (case, filter, refused)
        let cases: Vec<(&str, DeviceFilter, bool)> = vec![
            ("EQUALS with one value", filter("PLATFORM", EQUALS, &["ANDROID"]), false),
            (
                "EQUALS with two values",
                filter("PLATFORM", EQUALS, &["ANDROID", "IOS"]),
                true,
            ),
            ("EQUALS with no value", filter("PLATFORM", EQUALS, &[]), true),
            (
                "CONTAINS with two values",
                filter("MODEL", CONTAINS, &["Pixel", "Galaxy"]),
                true,
            ),
            (
                "GREATER_THAN with two values",
                filter("OS_VERSION", GREATER_THAN, &["10", "11"]),
                true,
            ),
            ("IN with one value", filter("MANUFACTURER", IN, &["Apple"]), false),
            (
                "IN with several values",
                filter("MANUFACTURER", IN, &["Apple", "Google", "Samsung"]),
                false,
            ),
            ("IN with no value", filter("MANUFACTURER", IN, &[]), true),
            (
                "NOT_IN with several values",
                filter("MODEL", NOT_IN, &["Pixel 4", "Moto G7"]),
                false,
            ),
            ("NOT_IN with no value", filter("MODEL", NOT_IN, &[]), true),
        ];
        for (case, filter, refused) in &cases {
            let refusal = filter_refusal(filter);
            assert_eq!(
                refusal.is_some(),
                *refused,
                "case {case:?}: expected refused={refused}, got {refusal:?}"
            );
        }
    }

    /// RULE: OS_VERSION values are version numbers, so they are ordered by their numbering
    /// and not as text — `9` is below `10`, and `15.4.1` is above `15.4`.
    #[test]
    fn os_versions_are_ordered_by_their_numbering() {
        // (left, right, expected ordering)
        let cases: Vec<(&str, &str, Option<Ordering>)> = vec![
            ("9", "10", Some(Ordering::Less)),
            ("10", "9", Some(Ordering::Greater)),
            ("10", "10", Some(Ordering::Equal)),
            ("8.1.0", "9", Some(Ordering::Less)),
            ("15.4.1", "15.4", Some(Ordering::Greater)),
            ("15.4", "15.4.1", Some(Ordering::Less)),
            ("17.0.3", "9", Some(Ordering::Greater)),
            ("11", "11.0", Some(Ordering::Equal)),
            // A version with no parts at all orders below every version that has one.
            ("", "10", Some(Ordering::Less)),
        ];
        for (left, right, expected) in &cases {
            let ordering = version_ordering(left, right);
            assert_eq!(
                ordering, *expected,
                "case {left:?} against {right:?}: expected {expected:?}, got {ordering:?}"
            );
        }
    }

    /// RULE: each operator selects over the attribute it is applied to — equality and set
    /// membership on a text attribute, a SUBSTRING for CONTAINS, the version ordering for
    /// OS_VERSION, TRUE/FALSE for a flag — so the devices a filter selects are exactly those
    /// whose attribute relates to its values that way.
    #[test]
    fn a_filter_selects_the_devices_whose_attribute_relates_to_its_values() {
        // (case, filter, the ids it selects)
        let cases: Vec<(&str, DeviceFilter, Vec<&str>)> = vec![
            (
                "PLATFORM EQUALS selects one platform",
                filter("PLATFORM", EQUALS, &["IOS"]),
                FLEET
                    .iter()
                    .filter(|device| device.platform == "IOS")
                    .map(|device| device.id)
                    .collect(),
            ),
            (
                "MODEL CONTAINS matches a substring of the model",
                filter("MODEL", CONTAINS, &["Pixel"]),
                FLEET
                    .iter()
                    .filter(|device| device.model.contains("Pixel"))
                    .map(|device| device.id)
                    .collect(),
            ),
            (
                "MODEL CONTAINS matching nothing selects nothing",
                filter("MODEL", CONTAINS, &["Nokia"]),
                Vec::new(),
            ),
            (
                "MODEL EQUALS is the whole model, not a substring of it",
                filter("MODEL", EQUALS, &["Pixel"]),
                Vec::new(),
            ),
            (
                "OS_VERSION GREATER_THAN orders numerically",
                filter("OS_VERSION", GREATER_THAN, &["9"]),
                FLEET
                    .iter()
                    .filter(|device| {
                        version_ordering(device.os, "9") == Some(Ordering::Greater)
                    })
                    .map(|device| device.id)
                    .collect(),
            ),
            (
                "OS_VERSION LESS_THAN_OR_EQUALS orders numerically",
                filter("OS_VERSION", LESS_THAN_OR_EQUALS, &["10"]),
                FLEET
                    .iter()
                    .filter(|device| {
                        matches!(
                            version_ordering(device.os, "10"),
                            Some(Ordering::Less | Ordering::Equal)
                        )
                    })
                    .map(|device| device.id)
                    .collect(),
            ),
            (
                "MANUFACTURER IN selects the set",
                filter("MANUFACTURER", IN, &["Apple", "OnePlus"]),
                FLEET
                    .iter()
                    .filter(|device| matches!(device.manufacturer, "Apple" | "OnePlus"))
                    .map(|device| device.id)
                    .collect(),
            ),
            (
                "MANUFACTURER NOT_IN selects everything outside the set",
                filter("MANUFACTURER", NOT_IN, &["Apple", "OnePlus"]),
                FLEET
                    .iter()
                    .filter(|device| !matches!(device.manufacturer, "Apple" | "OnePlus"))
                    .map(|device| device.id)
                    .collect(),
            ),
            (
                "REMOTE_ACCESS_ENABLED EQUALS reads the flag, however it is spelled",
                filter("REMOTE_ACCESS_ENABLED", EQUALS, &["TRUE"]),
                FLEET
                    .iter()
                    .filter(|device| device.remote_access_enabled)
                    .map(|device| device.id)
                    .collect(),
            ),
            (
                "FLEET_TYPE EQUALS PUBLIC selects the published fleet",
                filter("FLEET_TYPE", EQUALS, &[FLEET_TYPE_PUBLIC]),
                FLEET.iter().map(|device| device.id).collect(),
            ),
            (
                "FLEET_TYPE EQUALS PRIVATE selects none of it",
                filter("FLEET_TYPE", EQUALS, &["PRIVATE"]),
                Vec::new(),
            ),
            (
                "REMOTE_DEBUG_ENABLED is ignored, so it narrows nothing",
                filter("REMOTE_DEBUG_ENABLED", EQUALS, &["TRUE"]),
                FLEET.iter().map(|device| device.id).collect(),
            ),
            (
                "INSTANCE_LABELS CONTAINS selects no published device",
                filter("INSTANCE_LABELS", CONTAINS, &["golden"]),
                Vec::new(),
            ),
        ];

        for (case, filter, expected) in &cases {
            let selected: Vec<&str> = FLEET
                .iter()
                .filter(|device| {
                    super::selects(device, &device.arn("us-west-2"), ::std::slice::from_ref(filter))
                })
                .map(|device| device.id)
                .collect();
            assert_eq!(
                &selected, expected,
                "case {case:?}: expected devices {expected:?}, got {selected:?}"
            );
            assert!(
                filter_refusal(filter).is_none(),
                "case {case:?}: expected the filter to be one the service applies, got {:?}",
                filter_refusal(filter)
            );
        }
    }

    /// RULE: filters NARROW — a device is selected only when every filter selects it — and an
    /// ARN filter selects the one device it names.
    #[test]
    fn several_filters_narrow_the_selection() {
        let region = "eu-west-1";
        let android_phones: Vec<&str> = FLEET
            .iter()
            .filter(|device| device.platform == "ANDROID" && device.form_factor == "PHONE")
            .map(|device| device.id)
            .collect();
        let filters = vec![
            filter("PLATFORM", EQUALS, &["ANDROID"]),
            filter("FORM_FACTOR", EQUALS, &["PHONE"]),
        ];
        let selected: Vec<&str> = FLEET
            .iter()
            .filter(|device| selects(device, &device.arn(region), &filters))
            .map(|device| device.id)
            .collect();
        assert_eq!(
            selected, android_phones,
            "case two filters: expected {android_phones:?}, got {selected:?}"
        );

        // Contradictory filters select nothing at all.
        let contradiction = vec![
            filter("PLATFORM", EQUALS, &["ANDROID"]),
            filter("MANUFACTURER", EQUALS, &["Apple"]),
        ];
        let selected: Vec<&str> = FLEET
            .iter()
            .filter(|device| selects(device, &device.arn(region), &contradiction))
            .map(|device| device.id)
            .collect();
        assert!(
            selected.is_empty(),
            "case contradictory filters: expected no device, got {selected:?}"
        );

        // An ARN filter names exactly one device, and the ARN of another region names none.
        let wanted = FLEET[3];
        let by_arn = vec![filter("ARN", EQUALS, &[&wanted.arn(region)])];
        let selected: Vec<&str> = FLEET
            .iter()
            .filter(|device| selects(device, &device.arn(region), &by_arn))
            .map(|device| device.id)
            .collect();
        assert_eq!(
            selected,
            vec![wanted.id],
            "case an ARN filter: expected only {:?}, got {selected:?}",
            wanted.id
        );
        let selected: Vec<&str> = FLEET
            .iter()
            .filter(|device| selects(device, &device.arn("us-west-2"), &by_arn))
            .map(|device| device.id)
            .collect();
        assert!(
            selected.is_empty(),
            "case an ARN filter from another region: expected no device, got {selected:?}"
        );
    }
}
