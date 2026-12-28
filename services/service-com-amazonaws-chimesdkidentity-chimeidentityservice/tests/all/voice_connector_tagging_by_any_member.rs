// SPDX-License-Identifier: CC0-1.0

//! A Voice Connector's ARN on the family's shared tagging routes, from each member that can
//! serve the call.
//!
//! The Amazon Chime family binds the three generic tagging routes (`GET /tags?arn=…`,
//! `POST /tags?operation=tag-resource`, `POST /tags?operation=untag-resource`) in five of its
//! six models, and nothing in a tag or untag request's `Parts` names a service: the resource
//! ARN travels in the request BODY. So a request that names a family endpoint host is served
//! by THAT endpoint, and one that names none — an SDK client pointed at the emulator's own
//! address — is served by the family's declared tagging owner, Chime SDK Identity, whichever
//! member's resource the ARN names.
//!
//! The RULE under test: a tagging call's `ResourceARN` has to ADDRESS a taggable resource, and
//! an ARN of the Chime SDK Voice connector type addresses one only while that connector
//! exists. So a value naming no live connector — one nothing ever minted, one a delete has
//! removed, or a live connector's id under another Region, account or id separator — is
//! refused with HTTP 400 `BadRequestException`, `Code` `BadRequest` and the sentence `Invalid
//! resource`, and that same refusal comes from BOTH members: which one serves the call is a
//! routing detail the client does not choose, and the member that serves it cannot read the
//! owner's store, so what tells it the ARN names nothing is the record the owner publishes in
//! the family's shared directory. A live connector's own ARN is served by both, so each
//! refusal is about the ARN and not about the route.
//!
//! The table spans what the rule generalises over: how the ARN fails to name a live connector
//! (never minted, deleted, another Region, another account, another id separator), which of
//! the three routes is called, which member serves it, and whether the connector carried tags.
//!
//! The suite runs in this crate, which serves the family's shared tagging routes for every
//! member's resource, with Chime SDK Voice mounted beside it (a dev-dependency of this crate).
//! It needs only those two service crates, so it runs here rather than in the router's one
//! integration-test target, which links every service crate and whose compiled code has to stay
//! inside the link budget.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::app_instance_lifecycle::uri_encode;

type Identity = service_com_amazonaws_chimesdkidentity_chimeidentityservice::EmulatedService<
    engine::InMemoryEngine,
>;
type Voice = service_com_amazonaws_chimesdkvoice_chimesdktelephonyservice::EmulatedService<
    engine::InMemoryEngine,
>;

/// A SigV4 `Authorization` header whose credential scope names the signing name all six Chime
/// services share, which is what routes a request to the family.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The Chime SDK Voice endpoint host: a request naming it is served by that service.
const VOICE_HOST: &str = "voice-chime.us-east-1.amazonaws.com";

/// The emulator's own address: a request naming it names no family endpoint, so the family's
/// declared tagging owner serves its `/tags` calls.
const EMULATOR_HOST: &str = "localhost:9297";

/// The whole sentence a tagging call naming an ARN that addresses no taggable resource is
/// refused with — fixed text, naming no value of the request.
const INVALID_RESOURCE: &str = "Invalid resource";

/// The `Code` that refusal carries, the `BadRequest` value of each model's `ErrorCode` enum.
const BAD_REQUEST_CODE: &str = "BadRequest";

/// Chime SDK Identity and Chime SDK Voice, mounted on ONE engine exactly as the production
/// router mounts them, so the tag directory they share is one directory.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(Identity::new(Arc::clone(&engine)));
    router.register_service(Voice::new(engine));
    router
}

/// One answer: the HTTP status, the restJson1 error code, and the parsed body.
struct Reply {
    status: u16,
    code: String,
    body: Value,
}

async fn call(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    body: Option<&Value>,
) -> Reply {
    let payload = body.map_or_else(Vec::new, |value| {
        serde_json::to_vec(value).expect("a request body serializes")
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let code = header_code
        .or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        })
        .unwrap_or_default();
    Reply { status, code, body }
}

/// The three tagging routes, as `(name, method, path, body)` for `resource_arn`.
///
/// The list route carries the ARN in a query parameter, percent-encoded with this test crate's
/// one encoder ([`crate::app_instance_lifecycle::uri_encode`]) rather than a copy of it.
fn tagging_routes(resource_arn: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    vec![
        (
            "ListTagsForResource",
            "GET",
            format!("/tags?arn={}", uri_encode(resource_arn)),
            None,
        ),
        (
            "TagResource",
            "POST",
            "/tags?operation=tag-resource".to_string(),
            Some(json!({
                "ResourceARN": resource_arn,
                "Tags": [{ "Key": "env", "Value": "dev" }],
            })),
        ),
        (
            "UntagResource",
            "POST",
            "/tags?operation=untag-resource".to_string(),
            Some(json!({ "ResourceARN": resource_arn, "TagKeys": ["env"] })),
        ),
    ]
}

/// Create a Voice Connector through the Chime SDK Voice endpoint and answer its
/// `(VoiceConnectorId, VoiceConnectorArn)`.
async fn voice_connector(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
) -> (String, String) {
    let created = call(router, "POST", VOICE_HOST, "/voice-connectors", Some(request)).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected CreateVoiceConnector to answer 201, got {} with {:?}",
        created.status, created.body
    );
    let connector = created.body["VoiceConnector"].clone();
    let id = connector["VoiceConnectorId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no VoiceConnectorId in {connector:?}"))
        .to_string();
    let arn = connector["VoiceConnectorArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no VoiceConnectorArn in {connector:?}"))
        .to_string();
    (id, arn)
}

/// Assert that every tagging route refuses `resource_arn` the same way from both members.
async fn assert_refused_by_both(router: &MultiServiceRouter, case: &str, resource_arn: &str) {
    for host in [VOICE_HOST, EMULATOR_HOST] {
        for (operation, method, route, body) in tagging_routes(resource_arn) {
            let reply = call(router, method, host, &route, body.as_ref()).await;
            assert_eq!(
                (
                    reply.status,
                    reply.code.as_str(),
                    reply.body["Code"].as_str(),
                    reply.body["Message"].as_str(),
                ),
                (
                    400,
                    "BadRequestException",
                    Some(BAD_REQUEST_CODE),
                    Some(INVALID_RESOURCE),
                ),
                "case {case:?} ({operation} at {host}, {resource_arn}): expected the \
                 malformed-request refusal from whichever member serves the call, got {} {:?} \
                 with {:?}",
                reply.status,
                reply.code,
                reply.body
            );
            // The refusal names the request it answers, as every client error of this family
            // does, whichever member rendered it.
            assert!(
                reply.body["RequestId"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty()),
                "case {case:?} ({operation} at {host}): expected a RequestId member, got {:?}",
                reply.body
            );
        }
    }
}

/// Assert that every tagging route is served for `resource_arn` by both members.
async fn assert_served_by_both(router: &MultiServiceRouter, case: &str, resource_arn: &str) {
    for host in [VOICE_HOST, EMULATOR_HOST] {
        for (operation, method, route, body) in tagging_routes(resource_arn) {
            let reply = call(router, method, host, &route, body.as_ref()).await;
            assert!(
                reply.status < 300,
                "case {case:?} ({operation} at {host}, {resource_arn}): expected it served, \
                 got {} {:?} with {:?}",
                reply.status,
                reply.code,
                reply.body
            );
        }
    }
}

/// One row: how the connector is created, and the ARN forms that name no live connector once
/// it exists.
struct Case {
    case: &'static str,
    request: Value,
}

#[tokio::test]
async fn an_arn_naming_no_live_voice_connector_is_refused_by_whichever_member_serves_the_call() {
    let rows: Vec<Case> = vec![
        Case {
            case: "a connector created with no tags",
            request: json!({ "Name": "plain-connector", "RequireEncryption": true }),
        },
        Case {
            case: "a connector created WITH tags, in another Region",
            request: json!({
                "Name": "tagged-connector",
                "RequireEncryption": false,
                "AwsRegion": "eu-west-1",
                "Tags": [{ "Key": "team", "Value": "voice" }],
            }),
        },
    ];

    for Case { case, request } in rows {
        let router = router();
        let (id, arn) = voice_connector(&router, case, &request).await;

        // While the connector exists, both members serve every tagging route for its own ARN.
        assert_served_by_both(&router, case, &arn).await;

        // Values that name no live connector, with the connector still there: the id under
        // another Region or account, the colon id separator, an id nothing minted (in the
        // modelled uuid form the service's own ARNs do not use), and the resource type with
        // no id at all.
        for (label, other) in [
            (
                "the id under another Region",
                format!("arn:aws:chime:ap-northeast-1:000000000000:vc/{id}"),
            ),
            (
                "the id under another account",
                format!("arn:aws:chime:us-east-1:111122223333:vc/{id}"),
            ),
            (
                "the id after the colon separator",
                format!("arn:aws:chime:us-east-1:000000000000:vc:{id}"),
            ),
            (
                "an id nothing minted",
                "arn:aws:chime:us-east-1:000000000000:vc/00000000-0000-4000-8000-000000000000"
                    .to_string(),
            ),
            (
                "the resource type with no id",
                "arn:aws:chime:us-east-1:000000000000:vc".to_string(),
            ),
        ] {
            assert_refused_by_both(&router, label, &other).await;
        }

        // And once the connector is deleted under them, its own ARN addresses nothing either:
        // the same refusal, from the same two members.
        let deleted = call(
            &router,
            "DELETE",
            VOICE_HOST,
            &format!("/voice-connectors/{id}"),
            None,
        )
        .await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: expected DeleteVoiceConnector to answer 204, got {} with {:?}",
            deleted.status, deleted.body
        );
        assert_refused_by_both(&router, case, &arn).await;
    }
}
