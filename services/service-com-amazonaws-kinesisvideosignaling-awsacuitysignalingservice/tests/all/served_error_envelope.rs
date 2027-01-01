// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ENVELOPE every failure of this signaling endpoint is
//! answered in — where it names its error shape, and what its body carries.
//!
//! The rule these pin, over a TABLE of failures rather than one recorded request:
//!
//! > This endpoint speaks `restJson1`, so a failure names its ERROR in the
//! > `x-amzn-errortype` response header — the header a client of that protocol resolves the
//! > error from, so the name there is always a shape THIS MODEL declares, whichever layer of
//! > the endpoint raised the failure — and its
//! > BODY
//! > carries that error's own
//! > modelled members and nothing else: no `__type` discriminator beside them, which belongs
//! > to the AWS JSON protocol family and which no client generated from this model can read.
//! > A refusal the shared validator AHEAD of the service states for a body it would not accept
//! > is therefore the one fixed sentence under `message` and nothing else, announced under the
//! > shape this model declares for an invalid input value, and a refusal this
//! > service's own code states is that modelled shape's `Message` and nothing else, announced
//! > under that shape's name. A success
//! > names no error at all and keeps every member it serves.
//!
//! The rows differ along what the rule generalises over: the error CLASS (a body the layer
//! ahead of the service refuses, an ARN the service cannot parse, a channel nobody created, a
//! member the request omits), the LAYER that renders it (the shared validator ahead of the
//! operations, the framework's constraint walk worded by this service, a handler's own
//! modelled error), the ROUTE answering it, and the member that broke its requirement —
//! each member carrying a modelled `@length` bound, at its bound and one past it, and the one
//! enumerated member outside its value set.
//!
//! Requests go through the same `MultiServiceRouter` `core/router` builds, so routing, the
//! validator ahead of the service, `restJson1` (de)serialization, the handler and
//! serialization all run as they do in production.
//!
//! WHICH error each layer names is this suite's; the FORM the header writes that name in —
//! bare for an operation's own modelled error, qualified with the endpoint's API namespace for
//! a body the validator ahead of them refused — is `error_type_header_form`'s, so a row here
//! asserts the shape a client RESOLVES from the header and the two suites do not pin one fact
//! twice.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use engine::InMemoryEngine;
use serde_json::Value;
use service_com_amazonaws_kinesisvideosignaling_awsacuitysignalingservice as signaling;
use signaling::state::{
    ComAmazonawsKinesisvideosignalingAwsacuitysignalingserviceState as SignalingState,
    SignalingChannel,
};
use smithy_server_runtime::MultiServiceRouter;

const GET_ICE_SERVER_CONFIG: &str = "/v1/get-ice-server-config";
const SEND_ALEXA_OFFER_TO_MASTER: &str = "/v1/send-alexa-offer-to-master";

/// The channel the rows address, registered the way the Kinesis Video control plane's
/// `CreateSignalingChannel` registers one.
const ARN: &str = "arn:aws:kinesisvideo:us-east-1:123456789012:channel/enveloped/1700000000";

/// A well-formed channel ARN this registry holds nothing under.
const ABSENT_ARN: &str = "arn:aws:kinesisvideo:us-east-1:123456789012:channel/absent/1700000001";

/// The member the error shapes of this MODEL declare their sentence under
/// (`smithy_query(query="shape", shape="InvalidArgumentException,ResourceNotFoundException")`:
/// each declares the single member `Message`).
const MODELLED_MESSAGE_MEMBER: &str = "Message";

/// The member the layer AHEAD of the service states its one sentence under: lowercase — the
/// casing every AWS JSON error deserializer reads a sentence from, whichever casing the shape
/// declares.
const FRONT_DOOR_MESSAGE_MEMBER: &str = "message";

/// The error this endpoint names for a body it would not accept, and the whole sentence the
/// layer ahead of the service states for it. Spelled out here rather than read off the
/// implementation, so this suite pins the wire identity itself: the shape this MODEL declares
/// for an invalid input value, which is the only kind of name a `restJson1` client generated
/// from this model can resolve, qualified with the API namespace this endpoint's wire names a
/// door-level refusal's shape under ([`DOOR_API_NAMESPACE`]).
const BODY_REJECTION_CODE: &str = "com.amazon.kinesis.video.v20170930.InvalidArgumentException";
const INVALID_REQUEST_BODY: &str = "Invalid request body";

/// The API namespace the layer AHEAD of the operations qualifies that shape with, written out
/// from the recorded refusal rather than read off the implementation.
const DOOR_API_NAMESPACE: &str = "com.amazon.kinesis.video.v20170930.";

/// The bare modelled SHAPE a header value names, whichever form the layer that answered wrote
/// it in: the name with [`DOOR_API_NAMESPACE`] stripped, if it carried it.
fn bare_shape(named: &str) -> &str {
    named.strip_prefix(DOOR_API_NAMESPACE).unwrap_or(named)
}

/// The shape this service's own code names for a value it cannot use, and the one the
/// registry names for a channel it does not hold.
const INVALID_ARGUMENT_SHAPE: &str = "InvalidArgumentException";
const NOT_FOUND_SHAPE: &str = "ResourceNotFoundException";

/// The discriminator member that must NEVER appear in this endpoint's error bodies.
const SHAPE_DISCRIMINATOR: &str = "__type";

/// Upper bound of the modelled `@length` on `ClientId` and on `Username`
/// (`smithy_query(query="shape", shape="ClientId,Username")`: len 1..256).
const CLIENT_ID_MAX: usize = 256;

/// Upper bound of the modelled `@length` on `ResourceARN`, the shape both routes take their
/// `ChannelARN` from (`smithy_query(query="shape", shape="ResourceARN")`: len 1..1024).
const CHANNEL_ARN_MAX: usize = 1024;

/// The emulator a row drives: the shared engine, and a router carrying this one service.
fn emulator() -> (Arc<InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(signaling::EmulatedService::new(Arc::clone(&engine)));
    (engine, router)
}

/// A request addressed to this service the way an AWS SDK addresses it.
fn request(path: &str, body: &str) -> http::Request<Bytes> {
    http::Request::builder()
        .method("POST")
        .uri(format!("https://kinesisvideo.us-east-1.amazonaws.com{path}"))
        .header("host", "kinesisvideo.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed")
}

/// One answered call: the status, the error shape named in the header, and the body document.
#[derive(Debug)]
struct Answered {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

impl Answered {
    /// The shape a client RESOLVES from what the header named, asserted first to be the WHOLE
    /// value the header carried in the form the layer that answered writes it
    /// (`error_type_header_form` owns that rule; a row here pins the whole value so neither
    /// half can drift alone).
    fn shape(&self) -> Option<String> {
        let named = self.error_type.as_deref()?;
        let resolved = service_common::error_type_locator::header_shape_named(named);
        assert_eq!(
            named, resolved,
            "an error shape must be named without a locator suffix, got {named:?}"
        );
        Some(resolved.to_string())
    }

    /// The member names the body document carries, or `None` when it is not an object.
    fn members(&self) -> Option<BTreeSet<String>> {
        Some(self.body.as_object()?.keys().cloned().collect())
    }

    /// The text under `member`, if the body carries it as a string.
    fn text(&self, member: &str) -> Option<&str> {
        self.body.get(member).and_then(Value::as_str)
    }
}

async fn call(router: &MultiServiceRouter, path: &str, body: &str) -> Answered {
    let response = router.dispatch(request(path, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answered {
        status,
        error_type,
        body,
    }
}

/// Register the channel the rows address.
fn seed(engine: &InMemoryEngine, arn: &str) {
    let channel = SignalingChannel::from_arn(arn)
        .unwrap_or_else(|| panic!("{arn} must parse as a signaling channel ARN"));
    assert!(
        engine
            .state::<SignalingState>()
            .lock()
            .register_channel(channel),
        "the registry must accept the seeded channel"
    );
}

/// A `SendAlexaOfferToMaster` body.
fn offer_body(arn: &str, sender: &str, payload: &str) -> String {
    serde_json::json!({
        "ChannelARN": arn,
        "SenderClientId": sender,
        "MessagePayload": payload,
    })
    .to_string()
}

/// One failure row: the request, and the envelope the endpoint owes it.
struct Row {
    case: &'static str,
    route: &'static str,
    body: String,
    status: u16,
    /// The bare error name the header must carry.
    shape: &'static str,
    /// The member the sentence travels under — the only member the body may carry.
    member: &'static str,
}

/// RULE: a body the layer ahead of the service refuses is answered under the error shape THIS
/// MODEL declares for an invalid input value, named in `x-amzn-errortype`, with the
/// one fixed sentence under `message` and NOTHING else
/// in the document — no discriminator, no member name, no limit and no value of the request.
///
/// The rows span both routes, every member carrying a modelled `@length` bound (below its
/// minimum and past its maximum), and the one enumerated member outside its value set; the
/// controls at the end are the same members AT their bound, which are served.
#[tokio::test]
async fn a_refused_body_carries_the_shared_validators_sentence_and_nothing_else() {
    let (engine, router) = emulator();
    seed(&engine, ARN);

    let over_long_arn = format!(
        "arn:aws:kinesisvideo:us-east-1:123456789012:channel/{}/1700000000",
        "c".repeat(CHANNEL_ARN_MAX)
    );
    let rows: Vec<Row> = vec![
        Row {
            case: "a ClientId one character past its modelled maximum",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "c".repeat(CLIENT_ID_MAX + 1),
            })
            .to_string(),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
        Row {
            case: "an empty ClientId",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({ "ChannelARN": ARN, "ClientId": "" }).to_string(),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
        Row {
            case: "a Username one character past its modelled maximum",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "viewer-1",
                "Username": "u".repeat(CLIENT_ID_MAX + 1),
            })
            .to_string(),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
        Row {
            case: "an empty Username",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({ "ChannelARN": ARN, "Username": "" }).to_string(),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
        Row {
            // The modelled `Service` enumeration admits `TURN` alone
            // (`smithy_query(query="shape", shape="Service")`).
            case: "a Service outside the modelled value set",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "viewer-1",
                "Service": "STUN",
            })
            .to_string(),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
        Row {
            case: "a ChannelARN past its modelled maximum, on the viewer route",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({ "ChannelARN": over_long_arn, "ClientId": "viewer-1" })
                .to_string(),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
        Row {
            case: "a SenderClientId one character past its modelled maximum",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: offer_body(ARN, &"s".repeat(CLIENT_ID_MAX + 1), "eA=="),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
        Row {
            case: "an empty SenderClientId",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: offer_body(ARN, "", "eA=="),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
        Row {
            case: "an empty MessagePayload",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: offer_body(ARN, "alexa-1", ""),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
        Row {
            case: "a ChannelARN past its modelled maximum, on the offer route",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: offer_body(&over_long_arn, "alexa-1", "eA=="),
            status: 400,
            shape: BODY_REJECTION_CODE,
            member: FRONT_DOOR_MESSAGE_MEMBER,
        },
    ];

    for row in &rows {
        let answered = call(&router, row.route, &row.body).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected HTTP {}, got {:?}",
            row.case, row.status, answered
        );
        assert_eq!(
            answered.shape().as_deref(),
            Some(row.shape),
            "case {:?}: expected the error {:?} named in the header restJson1 resolves one \
             from, got {:?}",
            row.case,
            row.shape,
            answered
        );
        let members = answered
            .members()
            .unwrap_or_else(|| panic!("case {:?}: expected a JSON object, got {:?}", row.case, answered));
        assert_eq!(
            members,
            BTreeSet::from([row.member.to_string()]),
            "case {:?}: expected the document to carry {:?} and nothing else (no {:?}), got {:?}",
            row.case,
            row.member,
            SHAPE_DISCRIMINATOR,
            answered
        );
        let sentence = answered
            .text(row.member)
            .unwrap_or_else(|| panic!("case {:?}: no sentence in {:?}", row.case, answered));
        assert_eq!(
            sentence, INVALID_REQUEST_BODY,
            "case {:?}: expected the one fixed sentence, got {sentence:?}",
            row.case
        );
    }

    // Non-vacuity: the same members AT their bound, and the one value the enumeration admits,
    // are SERVED — so what the rows above pin is the refusal, not the route.
    for (case, route, body) in [
        (
            "a ClientId at its modelled maximum",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({ "ChannelARN": ARN, "ClientId": "c".repeat(CLIENT_ID_MAX) })
                .to_string(),
        ),
        (
            "a Username at its modelled maximum",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "viewer-1",
                "Username": "u".repeat(CLIENT_ID_MAX),
            })
            .to_string(),
        ),
        (
            "the one Service the modelled value set admits",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "viewer-1",
                "Service": "TURN",
            })
            .to_string(),
        ),
    ] {
        let answered = call(&router, route, &body).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a value at its bound must be served, got {answered:?}"
        );
        assert_eq!(
            answered.error_type, None,
            "case {case:?}: a success names no error shape, got {answered:?}"
        );
        assert!(
            answered.body.get("IceServerList").is_some(),
            "case {case:?}: the served document must carry its modelled member, got {answered:?}"
        );
        assert!(
            answered.body.get(SHAPE_DISCRIMINATOR).is_none(),
            "case {case:?}: a success names no shape at all, got {answered:?}"
        );
    }
}

/// RULE: a refusal this service's own layers state names the MODELLED shape in
/// `x-amzn-errortype` and carries that shape's own `Message` and nothing else — the same
/// envelope rule, one layer further in.
///
/// The rows span the layers that state such a refusal (a handler's own modelled error for a
/// value it cannot use, the registry's answer for a channel it does not hold, and the
/// framework's constraint walk worded by this service for a member the request omits) and
/// both routes.
#[tokio::test]
async fn a_refusal_the_service_states_carries_its_modelled_message_alone() {
    let (engine, router) = emulator();
    seed(&engine, ARN);

    let rows: Vec<Row> = vec![
        Row {
            case: "a ChannelARN the service cannot parse, on the viewer route",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({ "ChannelARN": "not-an-arn", "ClientId": "viewer-1" })
                .to_string(),
            status: 400,
            shape: INVALID_ARGUMENT_SHAPE,
            member: MODELLED_MESSAGE_MEMBER,
        },
        Row {
            case: "a ChannelARN the service cannot parse, on the offer route",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: offer_body("arn:aws:kinesis:us-east-1:123456789012:stream/demo/1", "a-1", "eA=="),
            status: 400,
            shape: INVALID_ARGUMENT_SHAPE,
            member: MODELLED_MESSAGE_MEMBER,
        },
        Row {
            case: "a well-formed channel ARN the registry does not hold",
            route: GET_ICE_SERVER_CONFIG,
            body: serde_json::json!({ "ChannelARN": ABSENT_ARN, "ClientId": "viewer-1" })
                .to_string(),
            status: 404,
            shape: NOT_FOUND_SHAPE,
            member: MODELLED_MESSAGE_MEMBER,
        },
        Row {
            // The framework's own constraint walk renders this one, worded by this service
            // (`override_refusal` names the modelled shape); it states its sentence under the
            // lowercase member the layer ahead of the service uses rather than under the
            // shape's own `Message`, so this row pins the ENVELOPE rule — one sentence member,
            // no discriminator — and not which casing that layer picks.
            case: "a required member the request omits",
            route: SEND_ALEXA_OFFER_TO_MASTER,
            body: serde_json::json!({ "ChannelARN": ARN, "SenderClientId": "alexa-1" })
                .to_string(),
            status: 400,
            shape: INVALID_ARGUMENT_SHAPE,
            member: MODELLED_MESSAGE_MEMBER,
        },
    ];

    for row in &rows {
        let answered = call(&router, row.route, &row.body).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected HTTP {}, got {:?}",
            row.case, row.status, answered
        );
        assert_eq!(
            answered.shape().as_deref(),
            Some(row.shape),
            "case {:?}: expected the modelled shape {:?} named in the header, got {:?}",
            row.case,
            row.shape,
            answered
        );
        let members = answered
            .members()
            .unwrap_or_else(|| panic!("case {:?}: expected a JSON object, got {:?}", row.case, answered));
        let stated: Vec<&String> = members
            .iter()
            .filter(|member| {
                member.as_str() == MODELLED_MESSAGE_MEMBER
                    || member.as_str() == FRONT_DOOR_MESSAGE_MEMBER
            })
            .collect();
        assert_eq!(
            (members.len(), stated.len()),
            (1, 1),
            "case {:?}: expected the document to carry the sentence member ({:?} as the shape \
             declares it, or {:?} where the layer rendering it words that way) and nothing \
             else (no {:?}), got {:?}",
            row.case,
            MODELLED_MESSAGE_MEMBER,
            FRONT_DOOR_MESSAGE_MEMBER,
            SHAPE_DISCRIMINATOR,
            answered
        );
        let sentence = stated
            .first()
            .and_then(|member| answered.text(member))
            .unwrap_or_else(|| panic!("case {:?}: no sentence in {:?}", row.case, answered));
        assert!(
            !sentence.is_empty(),
            "case {:?}: the modelled sentence must say something, got {sentence:?}",
            row.case
        );
    }
}

/// Every error shape THIS service's model declares: the four bound to every operation, and the
/// two the viewer route adds (`smithy_query(query="digest")` reports common_errors
/// `ClientLimitExceededException,InvalidArgumentException,NotAuthorizedException,
/// ResourceNotFoundException`, and `GetIceServerConfig` errors `InvalidClientException,
/// SessionExpiredException`). Written out from the model rather than read off the
/// implementation, so a refusal this endpoint raises under a name no client of this model can
/// resolve fails this suite — whichever of its layers raised it.
const MODELLED_ERROR_SHAPES: &[&str] = &[
    "ClientLimitExceededException",
    "InvalidArgumentException",
    "NotAuthorizedException",
    "ResourceNotFoundException",
    "InvalidClientException",
    "SessionExpiredException",
];

/// Which layer of this endpoint noticed the value a row's request carries: the body validator
/// AHEAD of the service, or the service's own code. The name in the header is one of
/// [`MODELLED_ERROR_SHAPES`] either way — that is the rule the rows below pin — so this says
/// which layer the row exercises, not which family of names to expect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RaisedBy {
    /// The shared body validator each operation is served behind, before any handler runs.
    TheDoorAheadOfTheService,
    /// This service's own layers: a handler's modelled error, the registry's answer, or the
    /// framework's constraint walk as this service words it.
    TheServiceItself,
}

/// RULE: whichever layer of this endpoint refuses a request a modelled operation was addressed
/// with, the name it writes into `x-amzn-errortype` is a shape THIS MODEL declares — a
/// `restJson1` client resolves the failure's shape from that header and can resolve only a
/// declared one, so a name outside the model classifies as nothing at all. A value of a
/// modelled member the endpoint will not accept is the shape declared for an invalid input
/// value, whichever layer noticed it, so one logical failure keeps one code.
///
/// The rows span the layers that refuse one (the shared validator ahead of the operations, the
/// framework's constraint walk worded by this service, the handler's own modelled errors), both
/// routes, and the classes those layers refuse: a value outside a `@length` bound (below its
/// minimum and past its maximum), a value outside an
/// enumerated type's value set, a member the request omits, a value the service cannot parse,
/// and a channel the registry does not hold.
#[tokio::test]
async fn every_refusal_names_a_shape_this_model_declares() {
    let (engine, router) = emulator();
    seed(&engine, ARN);

    // `Some(name)` where the layer fixes which error the class is announced under; `None`
    // where the row only asserts that the name belongs to the layer that raised it.
    let rows: Vec<(&str, &str, String, RaisedBy, Option<&str>)> = vec![
        (
            "a ClientId past its modelled maximum",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "c".repeat(CLIENT_ID_MAX + 1),
            })
            .to_string(),
            RaisedBy::TheDoorAheadOfTheService,
            Some(BODY_REJECTION_CODE),
        ),
        (
            "a Service outside the modelled value set",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({
                "ChannelARN": ARN,
                "ClientId": "viewer-1",
                "Service": "STUN",
            })
            .to_string(),
            RaisedBy::TheDoorAheadOfTheService,
            Some(BODY_REJECTION_CODE),
        ),
        (
            "an empty SenderClientId on the offer route",
            SEND_ALEXA_OFFER_TO_MASTER,
            offer_body(ARN, "", "eA=="),
            RaisedBy::TheDoorAheadOfTheService,
            Some(BODY_REJECTION_CODE),
        ),
        (
            "a SenderClientId past its modelled maximum",
            SEND_ALEXA_OFFER_TO_MASTER,
            offer_body(ARN, &"s".repeat(CLIENT_ID_MAX + 1), "eA=="),
            RaisedBy::TheDoorAheadOfTheService,
            Some(BODY_REJECTION_CODE),
        ),
        (
            "an empty MessagePayload on the offer route",
            SEND_ALEXA_OFFER_TO_MASTER,
            offer_body(ARN, "alexa-1", ""),
            RaisedBy::TheDoorAheadOfTheService,
            Some(BODY_REJECTION_CODE),
        ),
        (
            "an empty Username on the viewer route",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({ "ChannelARN": ARN, "ClientId": "viewer-1", "Username": "" })
                .to_string(),
            RaisedBy::TheDoorAheadOfTheService,
            Some(BODY_REJECTION_CODE),
        ),
        (
            "a ChannelARN past its modelled maximum",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({
                "ChannelARN": format!(
                    "arn:aws:kinesisvideo:us-east-1:123456789012:channel/{}/1700000000",
                    "c".repeat(CHANNEL_ARN_MAX)
                ),
                "ClientId": "viewer-1",
            })
            .to_string(),
            RaisedBy::TheDoorAheadOfTheService,
            Some(BODY_REJECTION_CODE),
        ),
        (
            "a required member the request omits",
            SEND_ALEXA_OFFER_TO_MASTER,
            serde_json::json!({ "ChannelARN": ARN, "SenderClientId": "alexa-1" }).to_string(),
            RaisedBy::TheServiceItself,
            Some(INVALID_ARGUMENT_SHAPE),
        ),
        (
            "a ChannelARN the service cannot parse",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({ "ChannelARN": "not-an-arn", "ClientId": "viewer-1" }).to_string(),
            RaisedBy::TheServiceItself,
            Some(INVALID_ARGUMENT_SHAPE),
        ),
        (
            "a channel the registry does not hold, on the viewer route",
            GET_ICE_SERVER_CONFIG,
            serde_json::json!({ "ChannelARN": ABSENT_ARN, "ClientId": "viewer-1" }).to_string(),
            RaisedBy::TheServiceItself,
            None,
        ),
        (
            "a channel the registry does not hold, on the offer route",
            SEND_ALEXA_OFFER_TO_MASTER,
            offer_body(ABSENT_ARN, "alexa-1", "eA=="),
            RaisedBy::TheServiceItself,
            None,
        ),
    ];

    for (case, route, body, raised_by, expected) in &rows {
        let answered = call(&router, route, body).await;
        assert!(
            answered.status >= 400,
            "case {case:?}: expected a refusal, got {answered:?}"
        );
        let named = answered
            .shape()
            .unwrap_or_else(|| panic!("case {case:?}: a failure must name an error, got {answered:?}"));
        let modelled = MODELLED_ERROR_SHAPES.contains(&bare_shape(&named));
        assert!(
            modelled,
            "case {case:?}: a refusal raised by the {raised_by:?} must name one of the shapes \
             this model declares ({MODELLED_ERROR_SHAPES:?}), got {named:?}"
        );
        if let Some(expected) = expected {
            assert_eq!(
                named.as_str(),
                *expected,
                "case {case:?}: expected the error {expected:?} for this class, raised by the \
                 {raised_by:?}, got {named:?}"
            );
        }
    }
}
