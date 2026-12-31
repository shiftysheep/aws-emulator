// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal class `AssociateWebACL` answers for an API Gateway REST API stage that is
//! not there, on the emulator as it is ASSEMBLED.
//!
//! RULE: **an association target the service that owns it does not hand over is refused by
//! `AssociateWebACL` with HTTP 400, and the class says what is KNOWN about it: where that
//! service STATED the absence — it holds the resource the ARN addresses the target inside
//! (the REST API a stage is named under,
//! `arn:partition:apigateway:region::/restapis/api-id/stages/stage-name`) and no such member
//! of it — the refusal is the terminal `WAFNonexistentItemException`, "AWS WAF couldn’t
//! perform the operation because your resource doesn’t exist.", because there is nothing
//! left to wait for; where nothing about the target could be retrieved at all — the API
//! itself is one that service holds nothing for — it stays the propagation-aware
//! `WAFUnavailableEntityException`, "AWS WAF couldn’t retrieve the resource that you
//! requested. Retry your request.". Neither refusal binds anything, and the identical call
//! succeeds once the stage is created.**
//!
//! Whether a stage is there is API Gateway's answer and nobody else's, so only a
//! cross-service suite can drive this: the web ACL and the binding are WAFv2's records while
//! the API, its deployment and its stages are API Gateway's, each created through that
//! service's own wire, so every ARN below names a stage that service really does or does not
//! hold.
//!
//! The rows differ along what the rule generalises over: WHICH stage name of a held API is
//! absent (one no create minted, one a character from the held one, one differing from it
//! only in case, the shortest name the API publishes and one of the greatest length it
//! publishes) and HOW it came not to be there (never created, and created and then deleted);
//! the second test varies the one fact the class turns on — whether the API the stage is
//! named under is held — over an api-id nothing created and an API that was created and
//! deleted, with the held API as the control.
//!
//! The WAFv2 call, refusal and web-ACL helpers are the ones
//! [`crate::wafv2_association_with_a_resource_no_owner_holds`] owns, called rather than
//! copied: this crate's one integration-test target links every service crate of the
//! workspace, so a second copy of a helper is compiled code the link budget pays for twice.
//! Only this suite's OWN router and its API Gateway control-plane calls are built here.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wafv2_association_with_a_resource_no_owner_holds::{
    given_web_acl, listed_resources, refused_as, waf_ok, NONEXISTENT_ITEM, REGION,
    UNAVAILABLE_ENTITY,
};

/// The `ResourceType` an API Gateway REST API stage is listed under (`ResourceType`'s own
/// value set), which is also how a listing selects it.
const API_GATEWAY: &str = "API_GATEWAY";

/// The stage every API below is deployed to — the one stage its owner really holds.
const HELD_STAGE: &str = "live";

/// One emulator carrying WAFv2 — which holds the web ACL and the bindings — and API Gateway,
/// which owns the REST APIs and their stages, over ONE shared engine, as the assembled
/// emulator mounts them. Without the owner mounted nobody answers about a stage at all.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: every call carries a credential scope so
    // the router can name the target service, and no signature is verified.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_wafv2_awswaf_20190729::EmulatedService::new(
        engine,
    ));
    router
}

/// One API Gateway control-plane call, answered with its status and its body as JSON
/// (`Value::Null` when the answer carries none).
async fn apigateway_call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let host = format!("apigateway.{REGION}.amazonaws.com");
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/apigateway\
                 /aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One API Gateway control-plane call that has to answer `expected`.
async fn apigateway_ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let (status, parsed) = apigateway_call(router, method, path, body).await;
    assert_eq!(
        status, expected,
        "setup {case:?}: {method} {path} must answer HTTP {expected}, got {status} with {parsed}"
    );
    parsed
}

/// The member `name` of a body that has to carry it.
fn member(case: &str, body: &Value, name: &str) -> String {
    body[name]
        .as_str()
        .unwrap_or_else(|| panic!("setup {case:?}: the answer must carry {name}, got {body}"))
        .to_string()
}

/// A REGIONAL REST API with one `GET` method on its root resource behind a `MOCK`
/// integration, deployed to [`HELD_STAGE`] — answered as `(api-id, deployment-id)`, so a
/// further stage of the SAME deployment can be created from it.
async fn deployed_api(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let created = apigateway_ok(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({
            "name": name,
            "endpointConfiguration": { "types": ["REGIONAL"] },
        })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");
    let method = format!("/restapis/{api}/resources/{root}/methods/GET");
    apigateway_ok(
        router,
        "PutMethod",
        "PUT",
        &method,
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    apigateway_ok(
        router,
        "PutIntegration",
        "PUT",
        &format!("{method}/integration"),
        Some(json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": "{\"statusCode\": 200}" },
        })),
        201,
    )
    .await;
    let deployment = apigateway_ok(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": HELD_STAGE })),
        201,
    )
    .await;
    let deployment = member("CreateDeployment", &deployment, "id");
    (api, deployment)
}

/// The ARN `AssociateWebACLRequest$ResourceArn` documents for a REST API stage: "for an
/// Amazon API Gateway REST API:
/// arn:partition:apigateway:region::/restapis/api-id/stages/stage-name".
fn stage_arn(api: &str, stage: &str) -> String {
    format!("arn:aws:apigateway:{REGION}::/restapis/{api}/stages/{stage}")
}

/// The web ACL API Gateway reports in front of the stage `stage` of `api` — "the ARN of the
/// WebAcl associated with the Stage" (`Stage$webAclArn`) — or `None` where it reports none.
async fn stage_web_acl(router: &MultiServiceRouter, api: &str, stage: &str) -> Option<String> {
    let reported = apigateway_ok(
        router,
        "GetStage",
        "GET",
        &format!("/restapis/{api}/stages/{stage}"),
        None,
        200,
    )
    .await;
    reported
        .get("webAclArn")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The stage names of a held API that are not there, each named so the assertion says which.
///
/// The names span what the owning service publishes for one: "stage names can only contain
/// alphanumeric characters, hyphens, and underscores. Maximum length is 128 characters"
/// (`CreateStageRequest$stageName`), so the shortest name and one of the greatest length are
/// both rows, beside names that differ from the held stage by one character and by case
/// alone.
fn absent_stage_names() -> Vec<(&'static str, String)> {
    vec![
        ("a stage name no create minted", "ghost".to_string()),
        (
            "a stage name one character from the held one",
            format!("{HELD_STAGE}2"),
        ),
        (
            "a stage name differing from the held one only in case",
            HELD_STAGE.to_uppercase(),
        ),
        ("a stage name of one character", "a".to_string()),
        (
            "a stage name of the greatest length the API publishes",
            "s".repeat(128),
        ),
        (
            "a stage name carrying the other characters a name may have",
            "never_created-0".to_string(),
        ),
    ]
}

/// RULE: a stage the REST API it is named under does not have is an absence API Gateway
/// STATED, so the association refuses it as a resource that does not exist, binds nothing —
/// and the identical call is served once that stage is created.
#[tokio::test]
async fn an_absent_stage_of_a_held_rest_api_is_refused_as_a_resource_that_does_not_exist() {
    let router = emulator();
    let web_acl = given_web_acl(&router, "stage-absence-acl").await;
    let (api, deployment) = deployed_api(&router, "stage-absence-api").await;
    let held = stage_arn(&api, HELD_STAGE);

    // The control the rows differ from by the stage's absence alone: the stage API Gateway
    // really holds is bound by the very call every row below is refused by, and the binding
    // reads back through both services.
    waf_ok(
        &router,
        "AssociateWebACL",
        json!({ "ResourceArn": &held, "WebACLArn": &web_acl }),
    )
    .await;
    let reported = waf_ok(
        &router,
        "GetWebACLForResource",
        json!({ "ResourceArn": &held }),
    )
    .await;
    assert_eq!(
        reported["WebACL"]["ARN"].as_str(),
        Some(web_acl.as_str()),
        "case \"the held stage\": WAF must report the web ACL {web_acl} for it, got {reported}"
    );
    let fronted = stage_web_acl(&router, &api, HELD_STAGE).await;
    assert_eq!(
        fronted.as_deref(),
        Some(web_acl.as_str()),
        "case \"the held stage\": its owner must report the web ACL in front of it, got \
         {fronted:?}"
    );

    // A stage that was created from the same deployment and then deleted: its name is one
    // this API really had, and the API still holds nothing under it.
    let gone = "deleted-stage";
    apigateway_ok(
        &router,
        "CreateStage",
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": gone, "deploymentId": &deployment })),
        201,
    )
    .await;
    apigateway_ok(
        &router,
        "DeleteStage",
        "DELETE",
        &format!("/restapis/{api}/stages/{gone}"),
        None,
        202,
    )
    .await;

    let mut rows = absent_stage_names();
    rows.push(("a stage that was created and then deleted", gone.to_string()));
    for (case, stage) in &rows {
        let arn = stage_arn(&api, stage);
        assert_ne!(
            arn, held,
            "case {case:?}: the ARN must name another stage than the held one"
        );
        refused_as(
            &router,
            case,
            "AssociateWebACL",
            json!({ "ResourceArn": &arn, "WebACLArn": &web_acl }),
            NONEXISTENT_ITEM,
        )
        .await;
        // The reads of a BINDING report the binding's own absence, which is the same class
        // for every ARN this service holds none for.
        for read in ["GetWebACLForResource", "DisassociateWebACL"] {
            refused_as(
                &router,
                case,
                read,
                json!({ "ResourceArn": &arn }),
                NONEXISTENT_ITEM,
            )
            .await;
        }
        // Nothing was bound: the web ACL is in front of exactly the stage that exists.
        let listed = listed_resources(&router, &web_acl, API_GATEWAY).await;
        assert_eq!(
            listed,
            vec![held.clone()],
            "case {case:?}: a refused association must bind nothing, got {listed:?}"
        );
    }

    // And the refusal was about the stage's absence: create one of the refused names from the
    // same deployment and the identical call is served, with the binding reported by both
    // services.
    let (case, stage) = &rows[0];
    apigateway_ok(
        &router,
        "CreateStage",
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": stage, "deploymentId": &deployment })),
        201,
    )
    .await;
    let arn = stage_arn(&api, stage);
    waf_ok(
        &router,
        "AssociateWebACL",
        json!({ "ResourceArn": &arn, "WebACLArn": &web_acl }),
    )
    .await;
    let fronted = stage_web_acl(&router, &api, stage).await;
    assert_eq!(
        fronted.as_deref(),
        Some(web_acl.as_str()),
        "case {case:?}: once created, the stage must report the web ACL put in front of it, \
         got {fronted:?}"
    );
    let mut listed = listed_resources(&router, &web_acl, API_GATEWAY).await;
    listed.sort();
    let mut expected = vec![held, arn];
    expected.sort();
    assert_eq!(
        listed, expected,
        "case {case:?}: the web ACL must be in front of both bound stages, got {listed:?}"
    );
}

/// RULE: the class turns on whether the REST API the stage is named under is held — a stage
/// of an API its owner holds nothing for is a target nothing could be retrieved about, so it
/// keeps the propagation-aware class, while the same stage name under the API that IS held
/// resolves.
#[tokio::test]
async fn a_stage_of_a_rest_api_nothing_holds_is_refused_as_a_resource_that_was_not_retrieved() {
    let router = emulator();
    let web_acl = given_web_acl(&router, "absent-api-acl").await;
    let (held_api, _deployment) = deployed_api(&router, "held-api").await;

    // An API that was created and then deleted, so its id is one API Gateway really minted
    // and holds nothing for any more.
    let (deleted_api, _deleted_deployment) = deployed_api(&router, "deleted-api").await;
    apigateway_ok(
        &router,
        "DeleteRestApi",
        "DELETE",
        &format!("/restapis/{deleted_api}"),
        None,
        202,
    )
    .await;

    // The rows differ along the ONE fact the class turns on: the API the stage is named
    // under. Every stage name is tried under each absent API — including the name the held
    // API really has, so what the refusal reports is the API and not the name.
    let apis: Vec<(&str, String)> = vec![
        ("an api-id no create minted", "a1b2c3d4e5".to_string()),
        ("an API that was created and then deleted", deleted_api),
    ];
    let mut stages = absent_stage_names();
    stages.push(("the stage name the held API really has", HELD_STAGE.to_string()));
    for (api_case, api) in &apis {
        for (stage_case, stage) in &stages {
            let case = format!("{api_case}, {stage_case}");
            refused_as(
                &router,
                &case,
                "AssociateWebACL",
                json!({ "ResourceArn": stage_arn(api, stage), "WebACLArn": &web_acl }),
                UNAVAILABLE_ENTITY,
            )
            .await;
        }
        let listed = listed_resources(&router, &web_acl, API_GATEWAY).await;
        assert!(
            listed.is_empty(),
            "case {api_case:?}: a refused association must bind nothing, got {listed:?}"
        );
    }

    // The control: that same stage name under the API that IS held binds, so the rows above
    // were refused for the API's absence and not for the name or the kind.
    let held = stage_arn(&held_api, HELD_STAGE);
    waf_ok(
        &router,
        "AssociateWebACL",
        json!({ "ResourceArn": &held, "WebACLArn": &web_acl }),
    )
    .await;
    let listed = listed_resources(&router, &web_acl, API_GATEWAY).await;
    assert_eq!(
        listed,
        vec![held],
        "case \"the held API's own stage\": the web ACL must be in front of it, got {listed:?}"
    );
}
