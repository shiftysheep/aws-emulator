// SPDX-License-Identifier: CC0-1.0

//! The value an `attribute` property definition DECLARES: whether the declared
//! text is a value of the property's own `PropertyDataType`, and the sample a
//! property materialised from such a definition starts its series with.
//!
//! # The rule
//!
//! An attribute's `defaultValue` is carried as text, and the property's
//! `dataType` says which kind of value that text states — so the declared text
//! has to READ as a value of that type: an `INTEGER` property defaulted to text
//! that is no whole number states no value of the type it declares. A definition
//! that breaks that is refused where it arrives ([`check_attribute_default`]),
//! so no stored property contradicts its own declared type, and every default
//! that IS accepted materialises as the sample of that type
//! ([`initial_property_sample`]) — one reading of the text
//! ([`typed_variant`]) behind both, so what the write accepts and what the read
//! reports cannot disagree.

use super::*;

/// The message a declared default that is no value of the property's declared
/// data type is refused with: the offending property, named as the request names
/// it.
pub fn attribute_default_type_message(name: &str) -> String {
    format!("Property {name} Attribute default value is not the expected type.")
}

/// Hold an arriving property definition to the rule above: an `attribute`
/// definition's `defaultValue` must read as a value of the property's own
/// `dataType`.
///
/// `Ok(())` for every definition that declares no default at all — a
/// measurement, transform or metric has no such member, and an attribute may
/// leave it unset. The `Err` carries the refusal message, which the calling
/// operation lifts into its own modelled `InvalidRequestException`.
pub fn check_attribute_default(
    name: &str,
    data_type: &str,
    property_type: &PropertyType,
) -> Result<(), String> {
    let Some(default) = property_type
        .attribute
        .as_ref()
        .and_then(|attribute| attribute.default_value.as_deref())
    else {
        return Ok(());
    };
    match typed_variant(data_type, default) {
        Some(_) => Ok(()),
        None => Err(attribute_default_type_message(name)),
    }
}

/// The initial sample an asset property materialised from `definition` carries,
/// or `None` when the definition declares none.
///
/// An `attribute` definition's `defaultValue` IS that property's value on every
/// asset made from the model — "All assets that you create from the asset model
/// contain this attribute value. You can update an attribute's value after you
/// create an asset" (`smithy_query(query="doc", shape="Attribute",
/// member="defaultValue")`) — so the property's series starts with that value at
/// the instant the property was materialised, with the quality an ordinary
/// reading carries ([`DEFAULT_QUALITY`]). A later write at a newer timestamp
/// takes over as the property's current value, which is what "you can update an
/// attribute's value" means.
///
/// `None` for every other property type (a measurement, transform or metric
/// declares no default) and for an attribute that declares no `defaultValue`. A
/// default that does not read as the property's `PropertyDataType` never reaches
/// a stored definition at all ([`check_attribute_default`]), so nothing is
/// invented for one here either.
pub fn initial_property_sample(
    definition: &AssetModelProperty,
    at: SystemTime,
) -> Option<AssetPropertyValue> {
    let default = definition.r#type.attribute.as_ref()?.default_value.as_ref()?;
    Some(AssetPropertyValue {
        value: typed_variant(&definition.data_type, default)?,
        timestamp: time_in_nanos(at),
        quality: Some(DEFAULT_QUALITY.to_string()),
    })
}

/// `text` read as the one `Variant` member the `PropertyDataType` `data_type`
/// names, or `None` when it is no value of that type.
///
/// The pairing of data type to `Variant` member is the model's: the
/// `PropertyDataType` values are STRING | INTEGER | DOUBLE | BOOLEAN | STRUCT |
/// VIDEO | ANNOTATION | JSON (`smithy_query(query="shape",
/// shape="PropertyDataType,Variant")`), of which only the first four have a
/// `Variant` member to carry a scalar reading, so a default declared on any
/// other type reads as no value at all.
pub(super) fn typed_variant(data_type: &str, text: &str) -> Option<Variant> {
    let variant = match data_type {
        "STRING" => Variant {
            string_value: Some(text.to_string()),
            ..Variant::default()
        },
        "INTEGER" => Variant {
            integer_value: Some(text.parse().ok()?),
            ..Variant::default()
        },
        // A non-finite reading (`inf`, `NaN`) parses as an `f64` but is no number
        // the JSON wire can carry, so it is no value of this type either.
        "DOUBLE" => Variant {
            double_value: Some(text.parse().ok().filter(|value: &f64| value.is_finite())?),
            ..Variant::default()
        },
        "BOOLEAN" => Variant {
            boolean_value: Some(text.parse().ok()?),
            ..Variant::default()
        },
        _ => return None,
    };
    Some(variant)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{Attribute, Measurement};

    /// One `PropertyType` carrying an `attribute` with `default`, or with no
    /// default at all when it is `None`.
    fn attribute(default: Option<&str>) -> PropertyType {
        PropertyType {
            attribute: Some(Attribute {
                default_value: default.map(ToString::to_string),
            }),
            ..PropertyType::default()
        }
    }

    #[test]
    fn a_default_is_held_to_the_declared_data_type() {
        // The rows differ along the data type, the form of the declared text and
        // whether a default is declared at all. The data types are the model's
        // own `PropertyDataType` values (`smithy_query(query="shape",
        // shape="PropertyDataType")`): STRING | INTEGER | DOUBLE | BOOLEAN |
        // STRUCT | VIDEO | ANNOTATION | JSON.
        let rows: &[(&str, &str, PropertyType, bool)] = &[
            ("STRING takes any text", "STRING", attribute(Some("not-a-number")), true),
            ("INTEGER takes a whole number", "INTEGER", attribute(Some("12")), true),
            ("INTEGER takes a negative whole number", "INTEGER", attribute(Some("-7")), true),
            ("INTEGER refuses text", "INTEGER", attribute(Some("not-a-number")), false),
            ("INTEGER refuses a fraction", "INTEGER", attribute(Some("1.5")), false),
            ("DOUBLE takes a fraction", "DOUBLE", attribute(Some("3.25")), true),
            ("DOUBLE refuses text", "DOUBLE", attribute(Some("warm")), false),
            ("BOOLEAN takes false", "BOOLEAN", attribute(Some("false")), true),
            ("BOOLEAN refuses a number", "BOOLEAN", attribute(Some("1")), false),
            ("STRUCT has no scalar value", "STRUCT", attribute(Some("{}")), false),
            ("an attribute may declare none", "INTEGER", attribute(None), true),
            (
                "a measurement declares none",
                "INTEGER",
                PropertyType {
                    measurement: Some(Measurement::default()),
                    ..PropertyType::default()
                },
                true,
            ),
        ];
        for (case, data_type, property_type, accepted) in rows {
            let verdict = check_attribute_default("Operator", data_type, property_type);
            assert_eq!(
                verdict.is_ok(),
                *accepted,
                "case {case:?}: expected accepted={accepted}, got {verdict:?}"
            );
            if !accepted {
                assert_eq!(
                    verdict.unwrap_err(),
                    "Property Operator Attribute default value is not the expected type.",
                    "case {case:?}: the refusal names the offending property"
                );
            }
        }
    }
}
