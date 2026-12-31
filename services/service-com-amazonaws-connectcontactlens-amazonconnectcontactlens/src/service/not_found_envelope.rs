// SPDX-License-Identifier: CC0-1.0

//! What this service's `ResourceNotFoundException` carries BESIDE the sentence.
//!
//! # The rule
//!
//! A Contact Lens not-found answer is a FOUR-member JSON document, not the one the error
//! shape declares: the sentence, the numeric HTTP status the answer is carried on, the error
//! shape's own name, and the resource the request addressed — `Message`, `statusCode`, `type`
//! and `resourceId`. The last three belong to the error ENVELOPE rather than to the shape:
//! `com.amazonaws.connectcontactlens#ResourceNotFoundException` declares `Message` alone
//! (`smithy_query(query="shape",shape="ResourceNotFoundException")`), so no handler of this
//! crate can set them and the layer that serialized the shape had no channel for them. They
//! are written here, over the rendered answer, for every not-found answer this service gives:
//!
//! * `statusCode` is the status the answer itself carries, as a NUMBER — a client that
//!   branches on it reads the same status the transport does, so it is read off the response
//!   rather than written as a literal;
//! * `type` is the error shape's own name, which is also the code the `x-amzn-errortype`
//!   header names, so a client classifying the failure from the envelope reaches the same
//!   class as one reading the header;
//! * `resourceId` names the resource the REQUEST addressed — the instance and the contact,
//!   in the fixed text `InstanceId: <InstanceId> and ContactId: <ContactId>` — taken from the
//!   members the request carried and from nothing stored, because a contact with no analysis
//!   session has nothing stored to read.
//!
//! Only the not-found answer carries them: every other failure of this service keeps the body
//! its renderer wrote, which for a refusal taken ahead of the handler is the sentence alone.
//!
//! # Where it is applied
//!
//! At [`super::front_door`], the layer every request of this service passes, and over
//! whatever that layer answered — the handler's own modelled failure, served either through
//! the framework's sequence or past its constraint walk. The request is still in hand there,
//! which is what lets `resourceId` name what the caller addressed; and the write is owned by
//! the shared writer of a member only the service knows
//! ([`::service_common::error_detail_member`]), so this states WHICH members this service's
//! envelope carries and nothing about how a body is rewritten.
//!
//! The write is non-destructive per member and keyed to the body's own shape discriminator,
//! so a success, a failure of another class and a body that already states one of these
//! members are all left exactly as they were.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::serde_json::{Map, Value};

/// The wire error code of `com.amazonaws.connectcontactlens#ResourceNotFoundException` — the
/// shape name, which is what an SDK matches a restJson1 error on and what the body's own
/// discriminator carries.
pub(super) const RESOURCE_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The envelope member carrying the answer's own HTTP status.
const STATUS_CODE_MEMBER: &str = "statusCode";

/// The envelope member carrying the error shape's name.
const TYPE_MEMBER: &str = "type";

/// The envelope member naming the resource the request addressed.
const RESOURCE_ID_MEMBER: &str = "resourceId";

/// The member of this operation's input that names the contact
/// (`smithy_query(query="operation", operation="ListRealtimeContactAnalysisSegments")`:
/// `ContactId`, `@required`), spelled as the restJson1 body carries it.
const CONTACT_ID_MEMBER: &str = "ContactId";

/// `resp` as this service answers a not-found: whatever its renderer wrote, with the three
/// envelope members above written beside the sentence.
///
/// `members` is what the request's body carried ([`super::front_door::body_members`]), which
/// is where `resourceId` reads the addressed resource from; a request whose body named
/// neither identifier carries no `resourceId`, since there is nothing to name it by.
#[must_use]
pub(super) fn with_not_found_envelope(
    resp: RtResponse,
    members: Option<&Map<String, Value>>,
) -> RtResponse {
    let status = resp.status().as_u16();
    let mut envelope: Vec<(&str, Value)> = vec![
        (STATUS_CODE_MEMBER, Value::from(status)),
        (TYPE_MEMBER, Value::from(RESOURCE_NOT_FOUND_CODE)),
    ];
    if let Some(addressed) = addressed_resource(members) {
        envelope.push((RESOURCE_ID_MEMBER, Value::from(addressed)));
    }
    ::service_common::error_detail_member::with_error_body_json_members(
        resp,
        &[RESOURCE_NOT_FOUND_CODE],
        &envelope,
    )
}

/// The resource the request addressed, as `resourceId` states it: the instance and the
/// contact the body named, in that order, inside the fixed text around them.
///
/// `None` when the body named neither — the identifiers are read from the request as it
/// arrived, so a body that is not a JSON object, or one carrying no string under either
/// member, leaves the member out rather than naming a resource the caller did not address.
fn addressed_resource(members: Option<&Map<String, Value>>) -> Option<String> {
    let instance = super::instance_id::named_instance(members)?;
    let contact = super::front_door::named(members, CONTACT_ID_MEMBER)?;
    Some(format!(
        "InstanceId: {instance} and ContactId: {contact}"
    ))
}

#[cfg(test)]
mod tests {
    //! The envelope over a rendered answer. WHICH requests reach the wire with it is pinned
    //! over the router in `tests/all/refusal_stages.rs`.

    use super::*;
    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;

    /// The sentence a not-found answer of this service carries, as its handler states it.
    const NOT_FOUND_MESSAGE: &str = "Real-time contact analysis not found.";

    /// One rendered answer: the body this service's protocol wrote for `shape`, on `status`.
    fn rendered(status: u16, shape: &str) -> RtResponse {
        let body = ::serde_json::json!({ "__type": shape, "Message": NOT_FOUND_MESSAGE });
        RtResponse::new(
            StatusCode::try_from(status).expect("a status of this test"),
            SdkBody::from(body.to_string()),
        )
    }

    /// The request body naming `instance` and `contact`, as the front door read it.
    fn carried(instance: Option<&str>, contact: Option<&str>) -> Map<String, Value> {
        let mut members = Map::new();
        if let Some(instance) = instance {
            members.insert("InstanceId".to_string(), Value::from(instance));
        }
        if let Some(contact) = contact {
            members.insert(CONTACT_ID_MEMBER.to_string(), Value::from(contact));
        }
        members
    }

    /// The parsed body of `resp`.
    fn body_of(resp: &RtResponse) -> Value {
        ::serde_json::from_slice(resp.body().bytes().unwrap_or_default())
            .expect("the answer's body is JSON")
    }

    /// RULE: a not-found answer states the status as a NUMBER, the shape's own name, and the
    /// instance and contact the request addressed — whatever those identifiers are.
    ///
    /// The rows span what the rule generalises over: the FORM and length of each identifier,
    /// which is all `resourceId` interpolates.
    #[test]
    fn the_envelope_names_the_addressed_instance_and_contact() {
        // (case, InstanceId, ContactId)
        let rows: [(&str, &str, &str); 4] = [
            (
                "two guids",
                "4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4",
                "b5f87632-2a3b-4c5d-9e8f-0a1b2c3d4e5f",
            ),
            (
                "the instance's arn and a guid contact",
                "arn:aws:connect:us-east-1:000000000000:instance/\
                 4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4",
                "0d1b2c3d-4e5f-4a6b-8c7d-8e9f0a1b2c3d",
            ),
            ("short identifiers", "i", "c"),
            (
                "a contact id at the modelled maximum length",
                "4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4",
                // `ContactId` is `@length(min: 1, max: 256)`.
                &"c".repeat(256),
            ),
        ];

        for (case, instance, contact) in rows {
            let answered = with_not_found_envelope(
                rendered(404, RESOURCE_NOT_FOUND_CODE),
                Some(&carried(Some(instance), Some(contact))),
            );
            let body = body_of(&answered);
            assert_eq!(
                body.get(STATUS_CODE_MEMBER),
                Some(&Value::from(404u16)),
                "case {case:?}: expected the numeric status, got {body:?}"
            );
            assert_eq!(
                body.get(TYPE_MEMBER).and_then(Value::as_str),
                Some(RESOURCE_NOT_FOUND_CODE),
                "case {case:?}: expected the shape's own name, got {body:?}"
            );
            assert_eq!(
                body.get(RESOURCE_ID_MEMBER).and_then(Value::as_str),
                Some(format!("InstanceId: {instance} and ContactId: {contact}").as_str()),
                "case {case:?}: expected the addressed resource, got {body:?}"
            );
            assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(NOT_FOUND_MESSAGE),
                "case {case:?}: the sentence must be kept, got {body:?}"
            );
        }
    }

    /// RULE: the envelope belongs to the not-found class alone — every other answer keeps the
    /// body its renderer wrote, and a member the renderer already stated is never overwritten.
    #[test]
    fn only_a_not_found_answer_carries_the_envelope() {
        let addressed = carried(Some("4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4"), Some("c-1"));
        // (case, the rendered answer, whether the envelope is written)
        let rows: [(&str, RtResponse, bool); 5] = [
            ("the not-found refusal", rendered(404, RESOURCE_NOT_FOUND_CODE), true),
            ("a body-constraint refusal", rendered(400, "InvalidRequestException"), false),
            ("an authorization refusal", rendered(403, "AccessDeniedException"), false),
            ("a throttling refusal", rendered(429, "ThrottlingException"), false),
            // A success is not an error body whatever it carries.
            ("a served page", rendered(200, RESOURCE_NOT_FOUND_CODE), false),
        ];

        for (case, resp, expected) in rows {
            let answered = with_not_found_envelope(resp, Some(&addressed));
            let body = body_of(&answered);
            let written = body.get(TYPE_MEMBER).is_some();
            assert_eq!(
                written, expected,
                "case {case:?}: expected the envelope written == {expected}, got {body:?}"
            );
        }
    }

    /// RULE: `resourceId` names what the REQUEST addressed, so a body that named neither
    /// identifier leaves the member out while the other two are still stated.
    #[test]
    fn a_request_naming_no_resource_states_no_resource_id() {
        // (case, the InstanceId the body carried, the ContactId it carried)
        let rows: [(&str, Option<&str>, Option<&str>); 3] = [
            ("neither identifier", None, None),
            ("the instance alone", Some("4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4"), None),
            ("the contact alone", None, Some("c-1")),
        ];

        for (case, instance, contact) in rows {
            let answered = with_not_found_envelope(
                rendered(404, RESOURCE_NOT_FOUND_CODE),
                Some(&carried(instance, contact)),
            );
            let body = body_of(&answered);
            assert!(
                body.get(RESOURCE_ID_MEMBER).is_none(),
                "case {case:?}: expected no resourceId, got {body:?}"
            );
            assert_eq!(
                body.get(STATUS_CODE_MEMBER),
                Some(&Value::from(404u16)),
                "case {case:?}: expected the numeric status beside it, got {body:?}"
            );
        }
    }
}
