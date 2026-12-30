// SPDX-License-Identifier: CC0-1.0

//! The content type a TOPIC's delivery policy may ask its HTTP/S deliveries to be POSTed
//! under.
//!
//! A delivery policy is schema-validated when it is WRITTEN, so a request policy the
//! service would never deliver under is refused rather than stored — the same stage the
//! document's retry members ([`super::retry_policy_bounds`]) and its throttle rate
//! ([`super::throttle_policy_bounds`]) are held to their published bounds at.
//!
//! The request policy states one member, the `Content-Type` header SNS POSTs the
//! notification with, and at the TOPIC level that header is a closed pair of media types:
//! a topic's policy states the default for every HTTP/S subscription of the topic, and the
//! service names the two types it will send a notification as there. A subscription's own
//! `requestPolicy` is not held to this pair — the sentence the service states names the
//! Topic delivery policy level — so only the topic's document is judged here.

use super::{AttributeMember, ConfiguredDeliveryPolicy, DELIVERY_POLICY_ATTRIBUTE};

/// The member a delivery policy carries its request policy under, inside the protocol
/// group a TOPIC's document states its defaults in.
const TOPIC_REQUEST_POLICY_PATH: &str = "http.defaultRequestPolicy";

/// The media types a topic's delivery policy may ask its notifications to be POSTed as.
///
/// The pair the service names in its own refusal of any other value: a notification leaves
/// SNS either as the service's JSON envelope or as text, so a topic-level policy asking for
/// another type asks for a delivery SNS does not make.
const TOPIC_CONTENT_TYPES: &[&str] = &["application/json", "text/plain"];

/// Whether `value` names one of [`TOPIC_CONTENT_TYPES`].
///
/// A `Content-Type` is a media type with optional parameters (`text/plain; charset=UTF-8`
/// is the one the service's own default request policy states), and a media type compares
/// without regard to case, so the pair is matched on the type alone with its parameters cut
/// off and its case ignored.
fn is_a_topic_content_type(value: &str) -> bool {
    let media_type = value.split(';').next().unwrap_or_default().trim();
    TOPIC_CONTENT_TYPES
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(media_type))
}

/// The reason clause a topic's request policy naming another media type is refused for: the
/// member by the path the document writes it at, the level the pair is fixed at, and the
/// two types it holds — the whole sentence being the service's own, with nothing of the
/// request in it.
fn content_type_reason() -> String {
    format!(
        "{TOPIC_REQUEST_POLICY_PATH}: Content-Type set at the Topic DeliveryPolicy level \
         can only be {} or {}.",
        TOPIC_CONTENT_TYPES[0], TOPIC_CONTENT_TYPES[1]
    )
}

/// The WHOLE message a write of a TOPIC's `DeliveryPolicy` is refused with when the request
/// policy its HTTP/S deliveries default to names a content type outside the pair the service
/// fixes at that level, or `None` when it names one of them (and for a document that states
/// no request policy, or no content type in it, which keeps the service's own default).
///
/// Reported under the member the write arrived in ([`AttributeMember::refusal`]) like every
/// other refusal of an attribute's value: a document carried in the `Attributes` MAP of a
/// create is told which member of the request holds the value at fault, while one given the
/// attribute BY NAME needs no such frame.
pub fn topic_request_policy_refusal(value: &str, member: AttributeMember) -> Option<String> {
    let configured = serde_json::from_str::<ConfiguredDeliveryPolicy>(value).ok()?;
    let content_type = configured
        .http?
        .default_request_policy?
        .header_content_type?;
    (!is_a_topic_content_type(&content_type))
        .then(|| member.refusal(DELIVERY_POLICY_ATTRIBUTE, &content_type_reason()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a topic's delivery policy may ask its HTTP/S notifications to be POSTed as one
    /// of the two media types the service fixes at the topic level and no other, and the
    /// refusal names that member by the path the document writes it at.
    ///
    /// The rows differ along what the rule generalises over: which media type the document
    /// names (each of the pair, each with parameters and in another case, and types outside
    /// the pair), and whether the document states a request policy or a content type at all.
    #[test]
    fn a_topic_content_type_outside_the_published_pair_is_refused() {
        // (case, the content type the document names, whether the topic takes it)
        let types: &[(&str, &str, bool)] = &[
            ("the JSON type of the pair", "application/json", true),
            ("the text type of the pair", "text/plain", true),
            (
                "the text type with the charset the service's own default states",
                "text/plain; charset=UTF-8",
                true,
            ),
            ("the JSON type in another case", "Application/JSON", true),
            ("a markup type outside the pair", "text/html", false),
            ("a binary type outside the pair", "application/octet-stream", false),
            ("a form type outside the pair", "application/x-www-form-urlencoded", false),
            ("a value that is no media type at all", "json", false),
            ("an empty content type", "", false),
        ];
        for (case, content_type, accepted) in types {
            let document = format!(
                r#"{{"http":{{"defaultRequestPolicy":{{"headerContentType":"{content_type}"}}}}}}"#
            );
            let expected = (!accepted).then(|| {
                "Invalid parameter: DeliveryPolicy: http.defaultRequestPolicy: \
                 Content-Type set at the Topic DeliveryPolicy level can only be \
                 application/json or text/plain."
                    .to_string()
            });
            let refusal = topic_request_policy_refusal(&document, AttributeMember::Named);
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
            // The same fault carried in an `Attributes` map names that member as well.
            let framed = expected.map(|sentence| {
                sentence.replace("Invalid parameter: ", "Invalid parameter: Attributes Reason: ")
            });
            let refusal = topic_request_policy_refusal(&document, AttributeMember::Map);
            assert_eq!(
                refusal, framed,
                "case {case:?} through the map: expected {framed:?}, got {refusal:?}"
            );
        }

        // Documents that carry no content type at all keep the service's own default.
        let silent: &[(&str, &str)] = &[
            ("a request policy stating no content type", r#"{"http":{"defaultRequestPolicy":{}}}"#),
            (
                "no request policy at all",
                r#"{"http":{"defaultHealthyRetryPolicy":{"numRetries":3}}}"#,
            ),
            ("no protocol group at all", "{}"),
            ("a value that is no document at all", "not-a-document"),
        ];
        for (case, document) in silent {
            let refusal = topic_request_policy_refusal(document, AttributeMember::Named);
            assert_eq!(
                refusal, None,
                "case {case:?}: expected no refusal, got {refusal:?}"
            );
        }
    }
}
