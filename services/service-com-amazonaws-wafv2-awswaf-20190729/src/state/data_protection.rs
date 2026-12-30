// SPDX-License-Identifier: CC0-1.0

//! The `DataProtectionConfig` a saved web ACL carries: which protections name a COMPONENT
//! WAF can actually protect.
//!
//! A `DataProtection` names the request component it protects with a `FieldToProtect`: its
//! `FieldType` is the component's kind, and its `FieldKeys` name the individual headers,
//! cookies or query arguments inside that component. Three of the field types address ONE
//! key of a component rather than the whole of it, and for those the keys are what says
//! which: "Required for `SINGLE_HEADER`, `SINGLE_COOKIE`, and `SINGLE_QUERY_ARGUMENT`:
//! provide a non-empty array naming the specific headers, cookies, or query arguments to
//! protect. There is no option to protect all keys of these field types, so enumerate each
//! key you intend to protect"
//! (`smithy_query(query="doc",shape="FieldToProtect",member="FieldKeys")`). A protection of
//! one of those types that names no key therefore protects nothing at all, and is refused
//! rather than stored ([`data_protection_refusal`]) — the member's `@length` floor is 0, so
//! the request boundary accepts the empty list and this cross-member rule is what judges it.

use super::*;
use crate::ops::types::DataProtectionConfig;

/// The `FieldToProtectType` values that address ONE key of a request component, for which
/// `FieldToProtect$FieldKeys` names which key
/// (`smithy_query(query="shape",shape="FieldToProtectType")` declares the five; the other
/// two — `QUERY_STRING` and `BODY` — are the whole component and take no keys).
pub const SINGLE_KEY_FIELD_TYPES: &[&str] =
    &["SINGLE_HEADER", "SINGLE_COOKIE", "SINGLE_QUERY_ARGUMENT"];

/// The `Parameter` WAF quotes a refused `FieldToProtect` as: the structure rendered with
/// its own member names and the values the request carried, `FieldToProtect(fieldType=…,
/// fieldKeys=[…])`, with the keys comma-joined inside the brackets — the empty list
/// rendering as `[]`.
fn rendered_field_to_protect(field_type: &str, field_keys: &[String]) -> String {
    format!(
        "FieldToProtect(fieldType={field_type}, fieldKeys=[{}])",
        field_keys.join(", ")
    )
}

/// The refusal the data protections of a save earn, or `None` when every one of them names
/// a component WAF can protect.
///
/// One judgement for every operation that SAVES a `DataProtectionConfig` — the create and
/// the update of a web ACL — made before anything is written, so a refused save stores
/// nothing and rotates no lock token: a protection whose `FieldType` addresses a single key
/// ([`SINGLE_KEY_FIELD_TYPES`]) while its `FieldKeys` name none protects nothing, which is
/// the bad parameter `WAFInvalidParameterException` reports, with the whole
/// `FieldToProtect` as the `Parameter` and no `Field` — `ParameterExceptionField` declares
/// no value naming a field to protect
/// (`smithy_query(query="shape",shape="ParameterExceptionField")`), so the member is left
/// out and the message renders it as `field: null`
/// ([`invalid_parameter_exception_without_field`]).
pub fn data_protection_refusal(
    config: Option<&DataProtectionConfig>,
) -> Option<WAFInvalidParameterException> {
    let protections = config.map(|config| config.data_protections.as_slice())?;
    protections.iter().find_map(|protection| {
        let field_type = protection.field.field_type.as_str();
        let field_keys = protection.field.field_keys.clone().unwrap_or_default();
        (SINGLE_KEY_FIELD_TYPES.contains(&field_type) && field_keys.is_empty()).then(|| {
            invalid_parameter_exception_without_field(
                &rendered_field_to_protect(field_type, &field_keys),
                PARAMETER_NOT_VALID_REASON,
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{DataProtection, FieldToProtect};

    /// One `DataProtectionConfig` holding one protection over `field_type` and `field_keys`.
    fn config(field_type: &str, field_keys: Option<Vec<String>>) -> DataProtectionConfig {
        DataProtectionConfig {
            data_protections: vec![DataProtection {
                field: FieldToProtect {
                    field_type: field_type.to_string(),
                    field_keys,
                },
                action: "SUBSTITUTION".to_string(),
                exclude_rule_match_details: false,
                exclude_rate_based_details: false,
            }],
        }
    }

    /// One row of the table below: a field type, the keys as the request carried them, and
    /// the `Parameter` a refused row must quote.
    struct Row {
        case: &'static str,
        field_type: &'static str,
        field_keys: Option<Vec<String>>,
        refused_as: Option<&'static str>,
    }

    /// RULE: a protection of a field type that addresses one key is refused when it names
    /// no key, and accepted when it names any; a field type that protects the whole
    /// component is accepted either way.
    ///
    /// The rows differ along what the rule generalises over: which of the three single-key
    /// field types is named, whether the keys are absent, empty or present, how many keys
    /// are named, and the two whole-component field types the rule does not reach.
    #[test]
    fn a_single_key_protection_naming_no_key_is_refused() {
        let rows: Vec<Row> = vec![
            Row {
                case: "a header protection naming no keys at all",
                field_type: "SINGLE_HEADER",
                field_keys: None,
                refused_as: Some("FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])"),
            },
            Row {
                case: "a header protection with an empty key list",
                field_type: "SINGLE_HEADER",
                field_keys: Some(vec![]),
                refused_as: Some("FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])"),
            },
            Row {
                case: "a cookie protection with an empty key list",
                field_type: "SINGLE_COOKIE",
                field_keys: Some(vec![]),
                refused_as: Some("FieldToProtect(fieldType=SINGLE_COOKIE, fieldKeys=[])"),
            },
            Row {
                case: "a query-argument protection with an empty key list",
                field_type: "SINGLE_QUERY_ARGUMENT",
                field_keys: Some(vec![]),
                refused_as: Some(
                    "FieldToProtect(fieldType=SINGLE_QUERY_ARGUMENT, fieldKeys=[])",
                ),
            },
            Row {
                case: "a header protection naming one key",
                field_type: "SINGLE_HEADER",
                field_keys: Some(vec!["authorization".to_string()]),
                refused_as: None,
            },
            Row {
                case: "a cookie protection naming two keys",
                field_type: "SINGLE_COOKIE",
                field_keys: Some(vec!["session".to_string(), "tracker".to_string()]),
                refused_as: None,
            },
            Row {
                case: "the whole query string",
                field_type: "QUERY_STRING",
                field_keys: None,
                refused_as: None,
            },
            Row {
                case: "the whole body",
                field_type: "BODY",
                field_keys: Some(vec![]),
                refused_as: None,
            },
        ];

        for row in rows {
            let case = row.case;
            let refusal = data_protection_refusal(Some(&config(row.field_type, row.field_keys)));
            match row.refused_as {
                None => assert!(
                    refusal.is_none(),
                    "case {case:?}: expected the save to be accepted, got {refusal:?}"
                ),
                Some(parameter) => {
                    let refusal = refusal
                        .unwrap_or_else(|| panic!("case {case:?}: expected a refusal"));
                    assert_eq!(
                        (
                            refusal.parameter.as_deref(),
                            refusal.field.as_deref(),
                            refusal.reason.as_deref()
                        ),
                        (Some(parameter), None, Some(PARAMETER_NOT_VALID_REASON)),
                        "case {case:?}: expected the whole FieldToProtect as the parameter \
                         and no field, got {refusal:?}"
                    );
                    assert_eq!(
                        refusal.message.as_deref(),
                        Some(
                            format!(
                                "Error reason: {PARAMETER_NOT_VALID_REASON}, field: null, \
                                 parameter: {parameter}"
                            )
                            .as_str()
                        ),
                        "case {case:?}: expected WAF's own sentence, got {refusal:?}"
                    );
                }
            }
        }
        assert!(
            data_protection_refusal(None).is_none(),
            "a save carrying no data protection configuration is accepted"
        );
    }
}
