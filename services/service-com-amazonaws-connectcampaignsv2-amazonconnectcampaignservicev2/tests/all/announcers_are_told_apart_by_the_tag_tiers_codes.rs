// SPDX-License-Identifier: CC0-1.0

//! WHICH ANNOUNCER answered a reply, as the wire a client reads says it — and why the
//! question is the tag tier's own error CODES and not "does this code name a modelled
//! shape?".
//!
//! This service's wire carries two announcers: its modelled front door, whose replies are
//! recorded under `application/x-amz-json-1.1`, and the TAG tier in front of it, whose
//! refusals are recorded under the protocol's own `application/json`. The rule under test:
//! a reply is the tag tier's exactly when its error code is one of the two that tier's own
//! producer stamps, and every other reply — success, modelled refusal, framework-rendered
//! refusal alike — is the front door's and is announced under the front door's media type.
//!
//! Whether the code names a shape the model declares answers NOTHING here, which is the
//! point of this suite: the layer that READS a request into an input shape refuses a
//! request missing a `@required` member with an error type that names no shape this model
//! declares either, and so does the routing failure a request naming no operation at all is
//! answered with — both of them the front door's. So the two sets — "codes naming no
//! modelled shape" and "codes of the tag tier" — are not the same set, and only the second
//! one decides the media type.
//!
//! Asserted over a TABLE whose rows differ along which layer answered (the router's own
//! routing failure, the reading layer, the weighing layer, a handler's modelled error, the
//! tag tier's two refusals, a success), the operation and plane it came from (the tag
//! plane's three operations, the campaign plane, the batch plane), the status class (200,
//! 400, 404, 501) and whether the code the reply carries names a shape the model declares.
//! A second case reads the model back out of `smithy-model/` and pins that last column, so
//! a refreshed model cannot quietly turn the modelled-shape question into a discriminator
//! it still is not.

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::service::RESPONSE_MEDIA_TYPE;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    TAG_BAD_REQUEST_CODE, TAG_NOT_FOUND_CODE,
};
use service_common::serialization_refusal::SERIALIZATION_EXCEPTION;

use super::common::{
    a_tagged_campaign, announced, call_with_headers, router, tag_path, untag_path, wire_error_code,
};

/// The region every case here signs for; which announcer answered is a property of the
/// service and not of a region, so one is enough.
const REGION: &str = "us-east-1";

/// The Connect instance the fixture's campaign lives on.
const INSTANCE: &str = "announcer-instance";

/// The error code the router's own routing failure carries — the answer to a request that
/// reached this service but named no modelled operation, rendered in the framework's
/// synthetic shape rather than in one of this model's.
const ROUTING_FAILURE_CODE: &str = "NotImplemented";

/// One row: the call to make, the status it must answer, the wire error code it must carry
/// (the empty text for a success) and whether the body is the empty JSON document a
/// reading-layer refusal carries (`Some("")`), carries a member (`Some(member)`) or is no
/// body at all (`None`).
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Value,
    status: u16,
    code: String,
    member: Option<&'static str>,
}

/// The rows: one per layer that answers a reply, across the planes those layers sit in
/// front of.
///
/// `stored_arn` is the ARN of a campaign the fixture created and tagged, so the tag rows
/// that must succeed do and the refusals are refusals of the request rather than of the
/// fixture.
fn rows(stored: &str, stored_arn: &str) -> Vec<Row> {
    // An ARN of this service whose resource path names none of its own resources, and a
    // campaign ARN this region stores nothing under: the two grounds the TAG tier refuses
    // on, each under its own wire code.
    let not_a_resource = format!(
        "arn:aws:connect-campaigns:{REGION}:{}:queue/announcer",
        emulator_server::emulator_account_id()
    );
    let absent_campaign = format!(
        "arn:aws:connect-campaigns:{REGION}:{}:campaign/00000000-0000-0000-0000-000000000000",
        emulator_server::emulator_account_id()
    );
    let held_key = vec!["owner".to_string()];
    vec![
        // `UntagResource`'s `@required` member is bound to the QUERY string, and a
        // required query binding is one of the facts the REST router tells operations
        // sharing a method and URI template apart by — so a `DELETE /v2/tags/{arn}`
        // carrying no `tagKeys` names no route at all and is answered by the router's own
        // routing failure, under a code that names no shape this model declares either.
        Row {
            case: "UntagResource with the required tagKeys absent (the routing failure)",
            method: "DELETE",
            path: untag_path(stored_arn, &[]),
            body: Value::Null,
            status: 501,
            code: ROUTING_FAILURE_CODE.to_string(),
            member: Some("message"),
        },
        // The reading layer, on a BODY-bound required member: a member the request does
        // not carry never becomes the operation's input, so that layer answers with its
        // own error type — which names no shape this model declares — and the empty
        // document.
        Row {
            case: "CreateCampaign with the required name absent (the reading layer)",
            method: "PUT",
            path: "/v2/campaigns".to_string(),
            body: json!({
                "connectInstanceId": INSTANCE,
                "channelSubtypeConfig": {"telephony": {
                    "outboundMode": {"agentless": {}},
                    "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"},
                }},
            }),
            status: 400,
            code: SERIALIZATION_EXCEPTION.to_string(),
            member: Some(""),
        },
        // And on the one operation whose weighing-layer refusal is double-encoded: the
        // reading layer answers it with no document at all, double-encoded or otherwise.
        Row {
            case: "PutOutboundRequestBatch with its required list absent (the reading layer)",
            method: "PUT",
            path: format!("/v2/campaigns/{stored}/outbound-requests"),
            body: json!({}),
            status: 400,
            code: SERIALIZATION_EXCEPTION.to_string(),
            member: Some(""),
        },
        // The weighing layer, on the same tag operation: a key the request DID carry,
        // refused in this service's modelled shape.
        Row {
            case: "UntagResource with a key the key shape excludes (the weighing layer)",
            method: "DELETE",
            path: untag_path(stored_arn, &["aws:reserved".to_string()]),
            body: Value::Null,
            status: 400,
            code: "ValidationException".to_string(),
            member: Some("message"),
        },
        // A handler's modelled error, on another plane.
        Row {
            case: "DescribeCampaign on an unknown id (a handler's modelled error)",
            method: "GET",
            path: "/v2/campaigns/no-such-campaign".to_string(),
            body: Value::Null,
            status: 404,
            code: "ResourceNotFoundException".to_string(),
            member: Some("message"),
        },
        // The TAG tier's own two refusals, reached through each of the three tag
        // operations, so the codes are the tier's rather than one operation's.
        Row {
            case: "UntagResource on an ARN of another resource (the tag tier)",
            method: "DELETE",
            path: untag_path(&not_a_resource, &held_key),
            body: Value::Null,
            status: 400,
            code: TAG_BAD_REQUEST_CODE.to_string(),
            member: Some("message"),
        },
        Row {
            case: "UntagResource on a campaign this region does not hold (the tag tier)",
            method: "DELETE",
            path: untag_path(&absent_campaign, &held_key),
            body: Value::Null,
            status: 404,
            code: TAG_NOT_FOUND_CODE.to_string(),
            member: Some("message"),
        },
        Row {
            case: "ListTagsForResource on an ARN of another resource (the tag tier)",
            method: "GET",
            path: tag_path(&not_a_resource),
            body: Value::Null,
            status: 400,
            code: TAG_BAD_REQUEST_CODE.to_string(),
            member: Some("message"),
        },
        Row {
            case: "TagResource on a campaign this region does not hold (the tag tier)",
            method: "POST",
            path: tag_path(&absent_campaign),
            body: json!({"tags": {"owner": "announcer"}}),
            status: 404,
            code: TAG_NOT_FOUND_CODE.to_string(),
            member: Some("message"),
        },
        // A success of the very operation the tag tier refuses: no code at all, and the
        // front door's media type on a reply whose output declares no members.
        Row {
            case: "UntagResource on the stored campaign (a success)",
            method: "DELETE",
            path: untag_path(stored_arn, &["absent".to_string()]),
            body: Value::Null,
            status: 200,
            code: String::new(),
            member: None,
        },
    ]
}

/// A reply is announced under the TAG tier's media type exactly when it carries one of
/// that tier's own two error codes, and under the front door's otherwise — whatever the
/// code it carries says about the model's shape names.
#[tokio::test]
async fn the_announcer_is_decided_by_the_tag_tiers_own_error_codes() {
    // The two values the rows are asserted against, stated here as the literals a client
    // reads rather than taken on trust from the pair: the front door's own label, and the
    // `restJson1` protocol's own, which is what the tag tier's producer stamped.
    assert_eq!(
        (RESPONSE_MEDIA_TYPE.announced(), RESPONSE_MEDIA_TYPE.implied()),
        ("application/x-amz-json-1.1", "application/json"),
        "the pair this suite reads the expected media types off drifted from the wire"
    );
    let router = router();
    let (stored, stored_arn) = a_tagged_campaign(
        &router,
        REGION,
        INSTANCE,
        "announcer-campaign",
        json!({"owner": "announcer"}),
    )
    .await;
    let tag_tier_codes = [TAG_BAD_REQUEST_CODE, TAG_NOT_FOUND_CODE];

    for row in rows(&stored, &stored_arn) {
        let (status, headers, body) =
            call_with_headers(&router, REGION, row.method, &row.path, &row.body).await;
        assert_eq!(
            status, row.status,
            "case {:?}: expected HTTP {}, got {status} {body}",
            row.case, row.status
        );
        let code = wire_error_code(&headers, &body);
        assert_eq!(
            code, row.code,
            "case {:?}: expected the wire error code {:?}, got {code:?} ({status} {body})",
            row.case, row.code
        );
        match row.member {
            Some("") => assert_eq!(
                body,
                json!({}),
                "case {:?}: expected the empty document a reading-layer refusal carries, \
                 got {body}",
                row.case
            ),
            Some(member) => assert!(
                body.get(member).is_some(),
                "case {:?}: expected the body to carry {member:?}, got {body}",
                row.case
            ),
            None => assert_eq!(
                body,
                Value::Null,
                "case {:?}: expected no body, got {body}",
                row.case
            ),
        }
        // The rule, derived from the code the reply carries rather than transcribed per
        // row: the tag tier's two codes are announced under the protocol's own media
        // type, and every other reply under the front door's.
        let expected = if tag_tier_codes.contains(&code.as_str()) {
            RESPONSE_MEDIA_TYPE.implied()
        } else {
            RESPONSE_MEDIA_TYPE.announced()
        };
        assert_eq!(
            announced(&headers),
            expected,
            "case {:?}: a reply carrying {code:?} must announce {expected:?}, got {:?}",
            row.case,
            announced(&headers)
        );
    }
}

/// The `shapes` object of the service's own `smithy-model/`, which the case below reads
/// the model's shape names back out of.
fn modelled_shapes() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2.json"
    );
    let text = std::fs::read_to_string(path).expect("the service's Smithy model is readable");
    let model: Value = serde_json::from_str(&text).expect("the service's Smithy model is JSON");
    model["shapes"].clone()
}

/// Whether `shapes` declares a shape whose name is `code` — the shape ids are namespaced,
/// so the name is the segment after the `#`.
fn declares_a_shape_named(shapes: &Value, code: &str) -> bool {
    shapes
        .as_object()
        .expect("the model's shapes are an object")
        .keys()
        .any(|id| id.split('#').next_back() == Some(code))
}

/// Codes that name no shape this model declares are answered by BOTH announcers, so that
/// question cannot be the one that tells them apart.
///
/// Read back out of `smithy-model/` rather than restated: the tag tier's two codes, the
/// reading layer's error type and the routing failure's code are each the name of no shape
/// here, while the codes the front door answers in the model's own shapes are. A refreshed
/// model that declared a shape of one of those names — or dropped one of these — would
/// change nothing about which announcer answered, and this case is what says so.
#[test]
fn a_code_naming_no_modelled_shape_is_answered_on_both_sides_of_the_split() {
    let shapes = modelled_shapes();

    // The TAG tier's codes: not the model's shape names, which is how the crate's own
    // constants describe them.
    for code in [TAG_BAD_REQUEST_CODE, TAG_NOT_FOUND_CODE] {
        assert!(
            !declares_a_shape_named(&shapes, code),
            "case {code:?}: the tag tier's code must name no shape this model declares"
        );
    }

    // And the FRONT DOOR answers two of its own: the error type of the layer that reads a
    // request into an input shape, and the code of the routing failure. So "names no
    // modelled shape" holds on both sides of the split.
    for code in [SERIALIZATION_EXCEPTION, ROUTING_FAILURE_CODE] {
        assert!(
            !declares_a_shape_named(&shapes, code),
            "case {code:?}: a front-door answer's code must be able to name no shape this \
             model declares, which is why that question cannot be the discriminator"
        );
    }

    // While these two front-door codes DO name modelled shapes — so the question is
    // answered both ways on the front door's side alone.
    for code in ["ValidationException", "ResourceNotFoundException"] {
        assert!(
            declares_a_shape_named(&shapes, code),
            "case {code:?}: expected the model to declare the shape this front-door \
             refusal is answered in"
        );
    }
}
