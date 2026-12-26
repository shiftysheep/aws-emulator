// SPDX-License-Identifier: CC0-1.0

//! Which request components a web ACL's logging configuration may keep OUT of its logs.
//!
//! # The rule
//!
//! `RedactedFields` names "the parts of the request that you want to keep out of the
//! logs", and a logging configuration may name only some of them: "you can specify only
//! the following fields for redaction: `UriPath`, `QueryString`, `SingleHeader`, and
//! `Method`"
//! (`smithy_query(query="doc",shape="LoggingConfiguration",member="RedactedFields")`).
//! An entry naming any other component of a request is therefore a parameter value this
//! API does not take, and the put is refused rather than stored: WAF's own parameter
//! refusal, naming the settings the value was found in (`FIELD_TO_MATCH`), the component
//! the entry named and the reason that value is not one of them — the same refusal class
//! every other unsupported setting of a save draws.
//!
//! The component a record SHOWS redacted is decided from the same four
//! ([`crate::service::logs`]), so a configuration a put accepts is one the log writer can
//! honour entry for entry.

use super::*;

use crate::ops::types::FieldToMatch;

/// The `ParameterExceptionField` value naming the request component a redaction names
/// (`smithy_query(query="shape",shape="ParameterExceptionField")` lists
/// `FIELD_TO_MATCH`).
pub const FIELD_FIELD_TO_MATCH: &str = "FIELD_TO_MATCH";

/// The four request components a logging configuration MAY keep out of its logs: "you can
/// specify only the following fields for redaction: `UriPath`, `QueryString`,
/// `SingleHeader`, and `Method`"
/// (`smithy_query(query="doc",shape="LoggingConfiguration",member="RedactedFields")`), each
/// as the MODEL names that member.
const REDACTABLE_COMPONENTS: &[&str] = &["SingleHeader", "UriPath", "QueryString", "Method"];

/// The component one `RedactedFields` entry names that a logging configuration may NOT
/// keep out of its logs, as the API spells that member — `None` for an entry naming one of
/// the four it may.
///
/// The component itself is read by the ONE reading of a `FieldToMatch` this crate has
/// ([`field_to_match_component`], which destructures the shape, so a component the model
/// adds has to be named there before this crate compiles again); what is left here is the
/// list of the four this member admits.
fn component_outside_redaction(field: &FieldToMatch) -> Option<&'static str> {
    field_to_match_component(field).filter(|named| !REDACTABLE_COMPONENTS.contains(named))
}

/// The FIRST component `redacted` names that a logging configuration may not keep out of
/// its logs, in the order the list carries them — `None` for a list every entry of which
/// names one of the four it may.
///
/// The request is reported entry by entry, so the component named is the one a caller has
/// to correct first.
pub fn unredactable_component(redacted: &[FieldToMatch]) -> Option<&'static str> {
    redacted.iter().find_map(component_outside_redaction)
}

/// The refusal WAF answers a redaction naming a component it does not redact: `Field` the
/// settings the value was found in ([`FIELD_FIELD_TO_MATCH`]), `Parameter` the component
/// the entry named and `Reason` [`PARAMETER_VALUE_NOT_SUPPORTED_REASON`] — the sentence
/// every value outside the set a setting takes is refused with.
pub fn unredactable_component_exception(component: &str) -> WAFInvalidParameterException {
    invalid_parameter_exception(
        FIELD_FIELD_TO_MATCH,
        component,
        PARAMETER_VALUE_NOT_SUPPORTED_REASON,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every component of a request, classified: the four the member's own note names are
    /// redactable and every other one is refused, whichever position in the list carries
    /// it.
    #[test]
    fn only_the_four_published_components_may_be_redacted() {
        let redactable: &[(&str, FieldToMatch)] = &[
            (
                "the URI path",
                FieldToMatch {
                    uri_path: Some(crate::ops::types::UriPath {}),
                    ..FieldToMatch::default()
                },
            ),
            (
                "the query string",
                FieldToMatch {
                    query_string: Some(crate::ops::types::QueryString {}),
                    ..FieldToMatch::default()
                },
            ),
            (
                "the method",
                FieldToMatch {
                    method: Some(crate::ops::types::Method {}),
                    ..FieldToMatch::default()
                },
            ),
            (
                "one named header",
                FieldToMatch {
                    single_header: Some(crate::ops::types::SingleHeader {
                        name: "authorization".to_string(),
                    }),
                    ..FieldToMatch::default()
                },
            ),
        ];
        for (case, field) in redactable {
            let refused = unredactable_component(::std::slice::from_ref(field));
            assert_eq!(
                refused, None,
                "case {case:?}: expected the component to be redactable, got {refused:?}"
            );
        }

        let refused_components: &[(&str, FieldToMatch)] = &[
            (
                "JsonBody",
                FieldToMatch {
                    json_body: Some(crate::ops::types::JsonBody::default()),
                    ..FieldToMatch::default()
                },
            ),
            (
                "Headers",
                FieldToMatch {
                    headers: Some(crate::ops::types::Headers::default()),
                    ..FieldToMatch::default()
                },
            ),
            (
                "Cookies",
                FieldToMatch {
                    cookies: Some(crate::ops::types::Cookies::default()),
                    ..FieldToMatch::default()
                },
            ),
            (
                "Body",
                FieldToMatch {
                    body: Some(crate::ops::types::Body::default()),
                    ..FieldToMatch::default()
                },
            ),
            (
                "AllQueryArguments",
                FieldToMatch {
                    all_query_arguments: Some(crate::ops::types::AllQueryArguments {}),
                    ..FieldToMatch::default()
                },
            ),
            (
                "UriFragment",
                FieldToMatch {
                    uri_fragment: Some(crate::ops::types::UriFragment::default()),
                    ..FieldToMatch::default()
                },
            ),
        ];
        for (component, field) in refused_components {
            // On its own, and behind an entry that IS redactable: the list is reported
            // entry by entry, so the one at fault is named wherever it sits.
            for list in [
                vec![field.clone()],
                vec![redactable[0].1.clone(), field.clone()],
            ] {
                let refused = unredactable_component(&list);
                assert_eq!(
                    refused,
                    Some(*component),
                    "case {component:?} in a list of {}: expected {component:?}, got \
                     {refused:?}",
                    list.len()
                );
            }
            let stated = unredactable_component_exception(component);
            let expected = format!(
                "Error reason: {PARAMETER_VALUE_NOT_SUPPORTED_REASON}, field: \
                 {FIELD_FIELD_TO_MATCH}, parameter: {component}"
            );
            assert_eq!(
                stated.message.as_deref(),
                Some(expected.as_str()),
                "case {component:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }
}
