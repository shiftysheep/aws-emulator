// SPDX-License-Identifier: CC0-1.0

//! What an attribute a send supplies with NO TYPE AT ALL is read as.
//!
//! # The rule this module implements
//!
//! An attribute's `DataType` names what the attribute's value is, and "name, type, value and
//! the message body must not be empty or null" (`MessageAttributeValue`): a request that
//! leaves the member out says exactly what one that supplies it empty says — nothing — so
//! Amazon SQS reads both as the same attribute and refuses the SEND for the attribute whose
//! type is empty, naming the attribute at fault. A `SendMessageBatch` entry carrying such an
//! attribute fails ALONE, in that entry's own result, while its well-formed siblings are
//! enqueued, which is the per-entry contract the batch API exists for.
//!
//! The framework's codec reads it the other way: `DataType` is `@required`, so a request that
//! leaves it out cannot be DESERIALIZED at all (`vendor/smithy-macros`' derive reports the
//! absent member and the read stops), and the whole request — every entry of a batch with it
//! — is refused for an absent request parameter before any handler sees an attribute. There
//! is then no attribute to name, and no entry to fail on its own.
//!
//! [`with_the_absent_attribute_type_supplied`] closes that gap by SUPPLYING the empty type:
//! the request is rebuilt with `DataType` stated as the empty string wherever an attribute
//! states none, and the service reads that request. Nothing here decides whether the
//! attribute is acceptable or how its refusal is worded — the rebuilt request goes through
//! the same deserializer, the same constraint walk and the same handler as any other, where
//! the attribute rules judge the empty type exactly as they judge one a request stated empty
//! (`crate::state::message_attributes`).
//!
//! # Where an attribute's type is stated, in both request forms
//!
//! This endpoint serves the same API over two request forms, and an attribute is carried in
//! both, so the empty type is supplied in both:
//!
//! * the `awsJson1_0` body states an attribute map as a JSON object whose entries are the
//!   attribute values, under the member the model names it by — at the top of a `SendMessage`
//!   body and inside each entry of a `SendMessageBatch` one. The walk follows the DOCUMENT,
//!   so it reaches an attribute map wherever a body carries one. Such a body is READ as a
//!   document and written back as one, so the rebuilt body is the document the request stated
//!   rather than its bytes: a number is written in the form the parser read it in, a member
//!   stated twice is read as the one value the codec would have taken for it, and which order
//!   a rebuilt object's members are written in is the serializer's;
//! * the AWS Query form states the same map as dotted keys, each attribute's value under the
//!   map value's own segment (`MessageAttribute.1.Value.StringValue`). A key naming one of
//!   the attribute value's members says an attribute value sits at that prefix, so a prefix
//!   with no `DataType` key of its own has the pair appended to the parameter list. Only pairs
//!   are ADDED: nothing the request wrote is re-encoded, so no value can be changed by being
//!   read here. The list goes back where the request stated it — the posted body, or the query
//!   STRING for a request that carries no body at all — which is where the codec reads it from.
//!   An attribute this form states with a NAME and nothing beneath its value prefix at all
//!   states no attribute value for this walk to complete, and is left to the framework's own
//!   refusal; the JSON form has no such case, because there the attribute value is the object
//!   itself.
//!
//! A request that states every attribute's type, one carrying no attribute at all, and one
//! whose body cannot be read as its form are all handed on unchanged, so this module can only
//! ever add a type no attribute stated.
//!
//! The REBUILD this performs is the technique `::service_common::stated_nulls` applies at the
//! same seam for the opposite rule (a member stated with null states none, so it is removed).
//! The two share the seam and not the rule, and the walk here is this service's: should a
//! second service need the same leniency for a `@required` member, the walk belongs in
//! `services/common` beside that module rather than copied again.

use std::collections::BTreeSet;

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_types::body::SdkBody;
use serde_json::{Map, Value};

/// The members of this service's shapes that carry an attribute map: `MessageAttributes` and
/// `MessageSystemAttributes`, declared on `SendMessageRequest` and on
/// `SendMessageBatchRequestEntry` alike, and the only members of this model whose values are
/// attribute values (`smithy_query(query="shape", shape="MessageBodyAttributeMap")` and its
/// system sibling).
const ATTRIBUTE_MAP_MEMBERS: [&str; 2] = ["MessageAttributes", "MessageSystemAttributes"];

/// The member an attribute value states its type in
/// (`MessageAttributeValue$DataType`, and the same member on `MessageSystemAttributeValue`).
const DATA_TYPE_MEMBER: &str = "DataType";

/// The members an attribute value carries its VALUE in, as the AWS Query form names them —
/// the member's `@xmlName` where the model binds one, which it does for the two list members
/// (`StringListValue`, `BinaryListValue`) and not for the two scalar ones. A key naming one of
/// these beneath the map value's segment is what says an attribute value sits there.
const VALUE_SEGMENTS: [&str; 5] = [
    DATA_TYPE_MEMBER,
    "StringValue",
    "BinaryValue",
    "StringListValue",
    "BinaryListValue",
];

/// The segment the query form carries a map's VALUE under: the `@xmlName` the model binds to
/// the value member of both attribute maps (`MessageBodyAttributeMap`, whose key member is
/// named `Name` and whose value member is named `Value`).
const MAP_VALUE_SEGMENT: &str = "Value";

/// The type an attribute that states none is read as: none at all is the empty one, which is
/// what the attribute rules then refuse the send for.
const NO_TYPE: &str = "";

/// `req` with the empty type supplied for every attribute whose type it states nowhere, or
/// `None` when every attribute states one — in which case the request is read exactly as it
/// arrived.
///
/// Where the rebuilt parameters GO is where the request stated them: a query-form request
/// states its parameter list in the form-encoded body it posts, or in its query STRING for a
/// request that carries no body at all (`::service_common::query_wire_form::parameter_list`,
/// the one reader of that choice), and the codec reads them from the same place.
#[must_use]
pub(super) fn with_the_absent_attribute_type_supplied(req: &RtRequest) -> Option<RtRequest> {
    if super::query_protocol::addresses_the_query_api(req) {
        let stated = ::service_common::query_wire_form::parameter_list(req)?;
        let supplied = form_with_the_type_supplied(stated)?;
        let in_the_body = req.body().bytes().is_some_and(|bytes| !bytes.is_empty());
        return if in_the_body {
            with_the_body(req, supplied)
        } else {
            with_the_query_string(req, &supplied)
        };
    }
    with_the_body(req, document_with_the_type_supplied(req.body().bytes()?)?)
}

/// `req` carrying `body` instead of the body it arrived with.
fn with_the_body(req: &RtRequest, body: String) -> Option<RtRequest> {
    let mut rebuilt = req.try_clone()?;
    // The declared length belongs to the body it declares, so a request carrying one carries
    // the rebuilt body's length.
    if rebuilt.headers().get("content-length").is_some() {
        rebuilt
            .headers_mut()
            .insert("content-length", body.len().to_string());
    }
    *rebuilt.body_mut() = SdkBody::from(body);
    Some(rebuilt)
}

/// `req` stating `query` as its query string instead of the one it arrived with, for the
/// query-form request that carries its parameter list there.
fn with_the_query_string(req: &RtRequest, query: &str) -> Option<RtRequest> {
    let path = req.uri().split_once('?').map_or(req.uri(), |(path, _)| path);
    let addressed = format!("{path}?{query}");
    let mut rebuilt = req.try_clone()?;
    rebuilt.set_uri(addressed).ok()?;
    Some(rebuilt)
}

/// The `awsJson1_0` body `stated` with the empty type supplied for every attribute stating
/// none, or `None` when there is nothing to supply.
fn document_with_the_type_supplied(stated: &[u8]) -> Option<String> {
    // A body naming no attribute map carries no attribute, so it is handed on without being
    // read as a document at all — the ordinary request, which every send pays for.
    if !ATTRIBUTE_MAP_MEMBERS
        .iter()
        .any(|member| carries(stated, member.as_bytes()))
    {
        return None;
    }
    let mut members: Map<String, Value> = serde_json::from_slice(stated).ok()?;
    supplied_in_members(&mut members).then(|| Value::Object(members).to_string())
}

/// Whether `body` carries `token` anywhere in its bytes.
fn carries(body: &[u8], token: &[u8]) -> bool {
    body.windows(token.len()).any(|at| at == token)
}

/// Supply the empty type in every attribute map `members` carries, and in every record nested
/// under them; `true` when any attribute was given one.
fn supplied_in_members(members: &mut Map<String, Value>) -> bool {
    let mut supplied = false;
    for (name, value) in members.iter_mut() {
        if ATTRIBUTE_MAP_MEMBERS.contains(&name.as_str()) {
            if let Value::Object(attributes) = value {
                for attribute in attributes.values_mut() {
                    supplied |= supplied_for_attribute(attribute);
                }
                continue;
            }
        }
        supplied |= supplied_in(value);
    }
    supplied
}

/// Supply the empty type for ONE attribute value, when it states none; `true` when it did
/// not.
///
/// A type stated as JSON `null` states no type either — a null carries no value for the member
/// it is written against — so it is read as the attribute stating none.
fn supplied_for_attribute(value: &mut Value) -> bool {
    let Value::Object(members) = value else {
        return false;
    };
    if members
        .get(DATA_TYPE_MEMBER)
        .is_some_and(|stated| !stated.is_null())
    {
        return false;
    }
    members.insert(DATA_TYPE_MEMBER.to_string(), Value::from(NO_TYPE));
    true
}

/// Supply the empty type in every attribute map the records `value` holds carry — itself, if
/// it is one, and the elements or entries of a collection of them; `true` when any attribute
/// was given one.
///
/// The recursion follows the DOCUMENT the caller sent, so its depth is the body's own, which
/// the parser that read the body already bounded.
fn supplied_in(value: &mut Value) -> bool {
    match value {
        Value::Object(members) => supplied_in_members(members),
        Value::Array(elements) => elements
            .iter_mut()
            .fold(false, |supplied, element| supplied | supplied_in(element)),
        _ => false,
    }
}

/// The AWS Query form `stated` with a `DataType` pair appended for every attribute value
/// whose prefix carries none, or `None` when there is nothing to append.
fn form_with_the_type_supplied(stated: &[u8]) -> Option<String> {
    let stated = std::str::from_utf8(stated).ok()?;
    let mut typeless: BTreeSet<String> = BTreeSet::new();
    let mut typed: BTreeSet<String> = BTreeSet::new();
    for pair in stated.split('&') {
        let name = pair.split_once('=').map_or(pair, |(name, _)| name);
        let Some((prefix, member)) = attribute_value_prefix(name) else {
            continue;
        };
        if member == DATA_TYPE_MEMBER {
            typed.insert(prefix);
        } else {
            typeless.insert(prefix);
        }
    }
    let appended: Vec<String> = typeless
        .difference(&typed)
        .map(|prefix| format!("{prefix}.{DATA_TYPE_MEMBER}="))
        .collect();
    if appended.is_empty() {
        return None;
    }
    Some(format!("{stated}&{}", appended.join("&")))
}

/// The prefix an attribute value sits at in the query form's dotted keys, and which of its
/// members `name` names — or `None` when `name` names no attribute value's member.
///
/// A key names one when the map value's own segment is followed by a member of the attribute
/// value shape ([`VALUE_SEGMENTS`]), which no other member of this model's shapes spells: a
/// queue attribute's or a tag's value is a single value and carries no member beneath it.
///
/// The prefix is handed back as the request SPELLED it, and only when every segment of it is
/// spelled with the characters a dotted key is written with — so the pair this adds carries
/// the key the request's own pairs carry, and a name written with anything that would have to
/// be escaped is left alone rather than re-encoded here.
fn attribute_value_prefix(name: &str) -> Option<(String, &str)> {
    let segments: Vec<&str> = name.split('.').collect();
    let at = segments
        .iter()
        .position(|segment| *segment == MAP_VALUE_SEGMENT)?;
    let member = *segments.get(at + 1)?;
    if !VALUE_SEGMENTS.contains(&member) {
        return None;
    }
    let prefix = &segments[..=at];
    let written = |segment: &&str| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    };
    prefix.iter().all(written).then(|| (prefix.join("."), member))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One request carrying `body`, in the form `content_type` names.
    fn request(content_type: &str, body: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_string()));
        req.headers_mut()
            .insert("content-type", content_type.to_string());
        req.headers_mut()
            .insert("content-length", body.len().to_string());
        req
    }

    /// The body of `req` as text.
    fn body_of(req: &RtRequest) -> String {
        String::from_utf8(req.body().bytes().expect("a replayable body").to_vec())
            .expect("a UTF-8 body")
    }

    /// The same rule where a query-form request states its parameter list in the URI instead
    /// of in a body, which is the form a call carrying no body at all takes: the pair is
    /// appended to the QUERY STRING, where that request's codec reads it from, and the body
    /// stays empty.
    #[test]
    fn a_query_string_attribute_stating_no_type_has_the_pair_appended_there() {
        let stated = "Action=SendMessage&MessageAttribute.1.Value.StringValue=red";
        let mut req = RtRequest::new(SdkBody::empty());
        req.headers_mut().insert(
            "content-type",
            ::service_common::query_wire_form::QUERY_CONTENT_TYPE.to_string(),
        );
        req.set_uri(format!("/?{stated}")).expect("a well-formed uri");

        let rebuilt = with_the_absent_attribute_type_supplied(&req)
            .expect("the request states an attribute with no type");
        let expected = format!("/?{stated}&MessageAttribute.1.Value.DataType=");
        assert_eq!(
            rebuilt.uri(),
            expected,
            "case a list stated in the uri: expected {expected}, got {}",
            rebuilt.uri()
        );
        assert_eq!(
            body_of(&rebuilt),
            "",
            "case a list stated in the uri: the body it arrived with must stay empty, got {}",
            body_of(&rebuilt)
        );
    }

    /// RULE: an attribute that states no type is read as one stating the empty type, in every
    /// attribute map a body carries and at every depth, and everything else the request
    /// states is handed on untouched.
    ///
    /// The rows differ along what the rule generalises over: which of the two maps carries
    /// the attribute, how deep it sits (a send's own map, a batch entry's), how many
    /// attributes state no type, what the attribute does carry instead, and the forms that
    /// state a type for every attribute.
    #[test]
    fn an_attribute_stating_no_type_is_read_as_one_stating_the_empty_type() {
        // (case, the body as sent, the body the request is read as)
        let rows: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "a sender's attribute with a value and no type",
                r#"{"MessageAttributes":{"colour":{"StringValue":"red"}}}"#,
                Some(r#"{"MessageAttributes":{"colour":{"StringValue":"red","DataType":""}}}"#),
            ),
            (
                "a system attribute with a value and no type",
                r#"{"MessageSystemAttributes":{"AWSTraceHeader":{"StringValue":"Root=1"}}}"#,
                Some(
                    r#"{"MessageSystemAttributes":{"AWSTraceHeader":{"StringValue":"Root=1","DataType":""}}}"#,
                ),
            ),
            (
                "an attribute carrying nothing at all",
                r#"{"MessageAttributes":{"colour":{}}}"#,
                Some(r#"{"MessageAttributes":{"colour":{"DataType":""}}}"#),
            ),
            (
                "a type stated as null",
                r#"{"MessageAttributes":{"colour":{"DataType":null,"StringValue":"red"}}}"#,
                Some(r#"{"MessageAttributes":{"colour":{"DataType":"","StringValue":"red"}}}"#),
            ),
            (
                "one of a batch entry's attributes",
                r#"{"Entries":[{"Id":"a","MessageAttributes":{"colour":{"StringValue":"red"}}}]}"#,
                Some(
                    r#"{"Entries":[{"Id":"a","MessageAttributes":{"colour":{"StringValue":"red","DataType":""}}}]}"#,
                ),
            ),
            (
                "two attributes of one map, one of them typed",
                r#"{"MessageAttributes":{"a":{"DataType":"String","StringValue":"x"},"b":{"StringValue":"y"}}}"#,
                Some(
                    r#"{"MessageAttributes":{"a":{"DataType":"String","StringValue":"x"},"b":{"StringValue":"y","DataType":""}}}"#,
                ),
            ),
            (
                "every attribute states its type",
                r#"{"MessageAttributes":{"colour":{"DataType":"String","StringValue":"red"}}}"#,
                None,
            ),
            (
                "a type stated empty already",
                r#"{"MessageAttributes":{"colour":{"DataType":"","StringValue":"red"}}}"#,
                None,
            ),
            ("no attribute map at all", r#"{"MessageBody":"b"}"#, None),
            (
                "an attribute map that is not an object",
                r#"{"MessageAttributes":[]}"#,
                None,
            ),
            ("a body that is not JSON at all", "not-json", None),
        ];

        for (case, sent, expected) in rows {
            let rebuilt =
                with_the_absent_attribute_type_supplied(&request("application/x-amz-json-1.0", sent));
            match expected {
                None => assert!(
                    rebuilt.is_none(),
                    "case {case:?}: expected the request to be read as it arrived, got {:?}",
                    rebuilt.as_ref().map(body_of)
                ),
                Some(expected) => {
                    let rebuilt = rebuilt.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the request to be rebuilt")
                    });
                    let body = body_of(&rebuilt);
                    // The DOCUMENT the request is read as, not the bytes it is written in:
                    // which order a rebuilt object's members are written in is the serializer's
                    // and no part of what the request states.
                    let (read, want): (Value, Value) = (
                        serde_json::from_str(&body).expect("the rebuilt body is a document"),
                        serde_json::from_str(expected).expect("the expected body is a document"),
                    );
                    assert_eq!(
                        read, want,
                        "case {case:?}: expected {expected}, got {body}"
                    );
                    assert_eq!(
                        rebuilt.headers().get("content-length"),
                        Some(body.len().to_string().as_str()),
                        "case {case:?}: expected the rebuilt body's own length, got {body}"
                    );
                }
            }
        }
    }

    /// The same rule over the AWS Query form: the pair is APPENDED for every attribute value
    /// prefix that carries no type, and no pair the request wrote is touched.
    ///
    /// The rows differ along the member the attribute carries its value in, how deep the
    /// prefix sits, how many prefixes lack a type, and the keys that name no attribute value
    /// at all.
    #[test]
    fn a_query_form_attribute_stating_no_type_has_the_pair_appended() {
        // (case, the form as sent, the form the request is read as)
        let rows: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "a sender's attribute with a string value",
                "Action=SendMessage&MessageAttribute.1.Name=colour\
                 &MessageAttribute.1.Value.StringValue=red",
                Some(
                    "Action=SendMessage&MessageAttribute.1.Name=colour\
                     &MessageAttribute.1.Value.StringValue=red\
                     &MessageAttribute.1.Value.DataType=",
                ),
            ),
            (
                "an attribute with a binary value",
                "Action=SendMessage&MessageAttribute.1.Value.BinaryValue=3q2%2B7w%3D%3D",
                Some(
                    "Action=SendMessage&MessageAttribute.1.Value.BinaryValue=3q2%2B7w%3D%3D\
                     &MessageAttribute.1.Value.DataType=",
                ),
            ),
            (
                "a system attribute",
                "Action=SendMessage&MessageSystemAttribute.1.Value.StringValue=Root%3D1",
                Some(
                    "Action=SendMessage&MessageSystemAttribute.1.Value.StringValue=Root%3D1\
                     &MessageSystemAttribute.1.Value.DataType=",
                ),
            ),
            (
                "an attribute of a batch entry",
                "Action=SendMessageBatch\
                 &SendMessageBatchRequestEntry.2.MessageAttribute.1.Value.StringValue=red",
                Some(
                    "Action=SendMessageBatch\
                     &SendMessageBatchRequestEntry.2.MessageAttribute.1.Value.StringValue=red\
                     &SendMessageBatchRequestEntry.2.MessageAttribute.1.Value.DataType=",
                ),
            ),
            (
                "two attributes, one of them typed",
                "MessageAttribute.1.Value.StringValue=a&MessageAttribute.1.Value.DataType=String\
                 &MessageAttribute.2.Value.StringValue=b",
                Some(
                    "MessageAttribute.1.Value.StringValue=a&MessageAttribute.1.Value.DataType=String\
                     &MessageAttribute.2.Value.StringValue=b\
                     &MessageAttribute.2.Value.DataType=",
                ),
            ),
            (
                "every attribute states its type",
                "MessageAttribute.1.Value.StringValue=a&MessageAttribute.1.Value.DataType=String",
                None,
            ),
            (
                "a queue attribute, whose value carries no member",
                "Action=SetQueueAttributes&Attribute.1.Name=DelaySeconds&Attribute.1.Value=5",
                None,
            ),
            (
                "a tag, whose value carries no member",
                "Action=TagQueue&Tag.1.Key=team&Tag.1.Value=core",
                None,
            ),
            ("no attribute at all", "Action=ReceiveMessage", None),
        ];

        for (case, sent, expected) in rows {
            let rebuilt = with_the_absent_attribute_type_supplied(&request(
                ::service_common::query_wire_form::QUERY_CONTENT_TYPE,
                sent,
            ));
            match expected {
                None => assert!(
                    rebuilt.is_none(),
                    "case {case:?}: expected the request to be read as it arrived, got {:?}",
                    rebuilt.as_ref().map(body_of)
                ),
                Some(expected) => {
                    let rebuilt = rebuilt.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the request to be rebuilt")
                    });
                    let body = body_of(&rebuilt);
                    assert_eq!(
                        body, expected,
                        "case {case:?}: expected {expected}, got {body}"
                    );
                }
            }
        }
    }
}
