// SPDX-License-Identifier: CC0-1.0

//! THE REQUEST ID AN EVENT-TOPIC ANSWER STATES IN ITS OWN BODY.
//!
//! Directory Service answers its three event-topic operations — `RegisterEventTopic`,
//! `DeregisterEventTopic` and `DescribeEventTopics` — with a top-level `RequestId` member
//! beside whatever else the answer carries, which is the handle a client correlates that
//! call with (the same id the refusal path of this service already states, see
//! `crate::state::refusal`). The model declares no such member on those outputs — two of
//! them model an EMPTY output and the third only `EventTopics`
//! (`smithy_query(query="operation",operation="RegisterEventTopic,DeregisterEventTopic,DescribeEventTopics")`)
//! — so the framework's renderer, which writes exactly the modelled members, cannot write
//! it and the member is added to the answered document here.
//!
//! WHY only these three: the member is on the wire for the event-topic family and not for
//! this service's other reads, whose bodies carry their modelled members alone. The
//! operations are named, so no other answer of this service grows a member its own wire
//! form does not have.
//!
//! The document is read and rewritten with the codec that WROTE it — this service's model
//! declares `awsJson1_1` and `rpcv2Cbor` side by side and a call is answered in the one it
//! arrived in — so a client of either protocol reads the member the same way. Nothing else
//! about the answer changes: the status, the headers and every member the renderer wrote
//! are left exactly as they were, and a document that already states the member is returned
//! untouched. The id is then reported in the response header too, because
//! [`super::request_id_header::with_request_id_header`] reads it back out of this same
//! document — so the body and the header of one answer state ONE value.

use aws_smithy_runtime_api::http::Response as RtResponse;
use aws_smithy_types::body::SdkBody;

use super::request_id_header::{answered_in_cbor, REQUEST_ID_MEMBER};

/// The operations whose answered body states the call's own request id, by the model's own
/// operation name — which is the routing key the protocol resolves for a request.
const OPERATIONS_STATING_THEIR_REQUEST_ID: [&str; 3] = [
    "DeregisterEventTopic",
    "DescribeEventTopics",
    "RegisterEventTopic",
];

/// Whether `operation` answers with its request id in the body; see the module docs.
#[must_use]
pub fn states_its_request_id(operation: &str) -> bool {
    OPERATIONS_STATING_THEIR_REQUEST_ID.contains(&operation)
}

/// `resp` with the call's request id stated in its document, for an operation that states
/// one and an answer that succeeded.
///
/// A refusal is left alone: it already states the id of the call it answers, in the
/// modelled `RequestId` member its error shape declares. An answer whose body cannot be
/// read as a document of its own codec — a streamed body, or one no codec of this service
/// wrote — is left exactly as it is rather than replaced by a document built here.
#[must_use]
pub fn with_stated_request_id(operation: &str, mut resp: RtResponse) -> RtResponse {
    if !states_its_request_id(operation) || !resp.status().is_success() {
        return resp;
    }
    let Some(bytes) = resp.body().bytes().map(<[u8]>::to_vec) else {
        return resp;
    };
    let request_id = crate::state::next_request_id();
    let restated = if answered_in_cbor(&resp) {
        cbor_stating_request_id(&bytes, &request_id)
    } else {
        json_stating_request_id(&bytes, &request_id)
    };
    if let Some(document) = restated {
        *resp.body_mut() = SdkBody::from(document);
    }
    resp
}

/// The `awsJson1_1` document `bytes` with `request_id` stated at its top level, or `None`
/// when the member is already there and when the bytes are no JSON object at all.
///
/// An answer with no body at all is the renderer's rendering of an output the model
/// declares no member for, which is a document with no members: the member is stated in one
/// of its own rather than nothing being answered.
fn json_stating_request_id(bytes: &[u8], request_id: &str) -> Option<Vec<u8>> {
    let mut document: serde_json::Value = if bytes.is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_slice(bytes).ok()?
    };
    let members = document.as_object_mut()?;
    if members.contains_key(REQUEST_ID_MEMBER) {
        return None;
    }
    members.insert(
        REQUEST_ID_MEMBER.to_string(),
        serde_json::Value::String(request_id.to_string()),
    );
    serde_json::to_vec(&document).ok()
}

/// The `rpcv2Cbor` document `bytes` with `request_id` stated at its top level, on the same
/// terms as [`json_stating_request_id`]: a CBOR map gains the member, and anything else is
/// left to the caller to leave alone.
fn cbor_stating_request_id(bytes: &[u8], request_id: &str) -> Option<Vec<u8>> {
    let mut document: ciborium::value::Value = if bytes.is_empty() {
        ciborium::value::Value::Map(Vec::new())
    } else {
        ciborium::de::from_reader(bytes).ok()?
    };
    let members = document.as_map_mut()?;
    if members
        .iter()
        .any(|(member, _)| member.as_text() == Some(REQUEST_ID_MEMBER))
    {
        return None;
    }
    members.push((
        ciborium::value::Value::Text(REQUEST_ID_MEMBER.to_string()),
        ciborium::value::Value::Text(request_id.to_string()),
    ));
    let mut written: Vec<u8> = Vec::new();
    ciborium::ser::into_writer(&document, &mut written).ok()?;
    Some(written)
}
