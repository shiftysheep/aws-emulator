// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH routes a deployment requires a target of, and for the
//! sentence each protocol refuses an api holding no route at all with.
//!
//! The rules these cases assert, one level above the recorded case:
//!
//! > A route DISPATCHES the call it matched to the TARGET it names, so a deployment requires a
//! > target of exactly the routes that dispatch one: on a WEBSOCKET api that is every route a
//! > MESSAGE can select — the catch-all included — and neither of the two connection-lifecycle
//! > keys, which carry no message of their own. A `$connect` route therefore deploys while it
//! > names no target: the handshake is gated by that route's own authorization and no
//! > integration runs behind it, so the connection is admitted.
//!
//! > An api that holds no route at all has nothing to deploy, and each protocol's control
//! > plane words that refusal in its own fixed sentence.
//!
//! The rows vary what the rules generalise over: the route key (both lifecycle keys, the
//! catch-all, selector keys the issue did and did not cite), whether the route names a target,
//! the api's protocol, and — for the handshake — whether an integration stands behind
//! `$connect` at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};
use crate::websocket_transport_data_plane::{
    create_api, create_integration, create_integration_response, create_route, create_stage,
    exchanged_reply, handshake_at,
};

/// The sentence a WEBSOCKET api's control plane refuses a deployment of an api holding no
/// route with — entirely fixed text, carrying nothing from the request or the store.
const AT_LEAST_ONE_ROUTE_MESSAGE: &str = "At least one route is required before deploying the Api.";

/// And the sentence an HTTP api's control plane words the same refusal with.
const NO_VALID_ROUTES_MESSAGE: &str = "Unable to deploy API because no valid routes exist in this API";

/// The `DeploymentStatus` a released deployment carries, from the values `DeploymentStatus`
/// declares — `PENDING | FAILED | DEPLOYED`
/// (`smithy_query(query="shape", shape="DeploymentStatus")`).
const DEPLOYED: &str = "DEPLOYED";

/// A WebSocket api: `RouteSelectionExpression` "is required for WebSocket APIs"
/// (`CreateApi$RouteSelectionExpression`).
fn websocket_api(name: &str) -> Value {
    json!({
        "name": name,
        "protocolType": "WEBSOCKET",
        "routeSelectionExpression": "$request.body.action"
    })
}

/// Create one api of the request `body` and answer its `ApiId`.
async fn api_of(emulator: &MultiServiceRouter, case: &str, body: Value) -> String {
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(body)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Create one route of `api_id` from `body` and answer its `RouteId`.
async fn route_of(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    body: Value,
) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(body),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateRoute, got {status} {created}"
    );
    as_str(&created, "routeId")
}

/// Create one MOCK integration of `api_id` whose rendered request template names a `2xx`, and
/// answer the `Target` a route is wired to it by.
async fn mock_target(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> String {
    let integration = create_integration(
        emulator,
        case,
        api_id,
        json!({
            "integrationType": "MOCK",
            "requestTemplates": { "$default": "{\"statusCode\": 200}" }
        }),
    )
    .await;
    format!("integrations/{integration}")
}

/// `POST /v2/apis/{api}/deployments` for `api_id`.
async fn deploy(
    emulator: &MultiServiceRouter,
    api_id: &str,
    request: Value,
) -> (u16, Value) {
    call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/deployments"),
        Some(request),
    )
    .await
}

/// The `Items` of `GetDeployments` for one api.
async fn deployments(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> Vec<Value> {
    let (status, listed) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/deployments"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetDeployments, got {status} {listed}"
    );
    listed["items"].as_array().cloned().unwrap_or_default()
}

/// How API Gateway words the refusal of a deployment of an api one of whose routes names no
/// target: the route's own id and key are its only variable parts, both read from the api's
/// state. Spelled out here rather than built by the service's own helper, so the wording is
/// pinned to what a client reads.
fn undefined_route_target_message(route_id: &str, route_key: &str) -> String {
    format!(
        "A route target (typically an Integration) must be defined for route {route_id} with \
         key {route_key}"
    )
}

#[tokio::test]
async fn only_a_websocket_route_a_message_can_select_has_to_name_a_target() {
    /// One row: a WEBSOCKET route key created with NO target, and whether a deployment of the
    /// api holding it is refused for that.
    struct Row {
        case: &'static str,
        route_key: &'static str,
        /// Whether the deployment must be refused while the route names no target.
        needs_a_target: bool,
    }

    // The rows span the keys a WEBSOCKET api routes on: the two connection-lifecycle keys,
    // which carry no message, the catch-all (a message like any other), the selector key the
    // recorded api dispatches with, and another selector key the issue never cited.
    let rows = [
        Row {
            case: "the route that serves the opening handshake",
            route_key: "$connect",
            needs_a_target: false,
        },
        Row {
            case: "the route that serves the close",
            route_key: "$disconnect",
            needs_a_target: false,
        },
        Row {
            case: "the catch-all, which serves every unmatched message",
            route_key: "$default",
            needs_a_target: true,
        },
        Row {
            case: "the selector key the recorded api dispatches a message with",
            route_key: "whoami",
            needs_a_target: true,
        },
        Row {
            case: "another selector key, cited nowhere in the report",
            route_key: "sendMessage",
            needs_a_target: true,
        },
    ];

    let emulator = emulator();
    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let api_id = api_of(
            &emulator,
            case,
            websocket_api(&format!("target-requirement-api-{index}")),
        )
        .await;
        let route_id = route_of(
            &emulator,
            case,
            &api_id,
            json!({ "routeKey": row.route_key }),
        )
        .await;

        let (status, answered) = deploy(&emulator, &api_id, json!({})).await;
        if row.needs_a_target {
            assert_eq!(
                status, 400,
                "case {case:?}: a route a message selects and that names no target cannot be \
                 deployed, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "BadRequestException",
                "case {case:?}: expected BadRequestException, got {answered}"
            );
            let expected = undefined_route_target_message(&route_id, row.route_key);
            assert_eq!(
                as_str(&answered, "message"),
                expected,
                "case {case:?}: expected the refusal to be worded {expected:?}, got {answered}"
            );
            let listed = deployments(&emulator, case, &api_id).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: a refused deployment must persist nothing, got {listed:?}"
            );

            // Wire that route to a target and the IDENTICAL call is accepted: the target is
            // what the route had nothing of.
            let target = mock_target(&emulator, case, &api_id).await;
            let (status, patched) = call(
                &emulator,
                "PATCH",
                &format!("/v2/apis/{api_id}/routes/{route_id}"),
                Some(json!({ "target": target })),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from UpdateRoute, got {status} {patched}"
            );
            let (status, deployed) = deploy(&emulator, &api_id, json!({})).await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 once the route names a target, got {status} \
                 {deployed}"
            );
            continue;
        }

        assert_eq!(
            status, 201,
            "case {case:?}: a lifecycle route dispatches no message, so it deploys while it \
             names no target, got {status} {answered}"
        );

        // And the deployment the answer named reads back through the single-resource reader,
        // released: the accepted call persisted it.
        let deployment_id = as_str(&answered, "deploymentId");
        let (status, fetched) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/deployments/{deployment_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetDeployment, got {status} {fetched}"
        );
        assert_eq!(
            fetched.get("deploymentStatus"),
            Some(&json!(DEPLOYED)),
            "case {case:?}: expected DeploymentStatus {DEPLOYED}, got {fetched}"
        );
    }
}

#[tokio::test]
async fn a_connect_route_carrying_only_an_authorization_deploys_to_its_stage() {
    // The recorded shape, as ONE row of the rule above: an authorization-only `$connect`, a
    // message route that does carry a target, and a stage the release names.
    let case = "an AWS_IAM $connect route beside a targeted message route";
    let emulator = emulator();
    let stage = "dev";
    let api_id = api_of(&emulator, case, websocket_api("authorization-only-connect")).await;

    // "AWS_IAM for using AWS IAM permissions" (`Route$AuthorizationType`), settable on this
    // api's `$connect` route — and NO target at all.
    let connect_id = route_of(
        &emulator,
        case,
        &api_id,
        json!({ "routeKey": "$connect", "authorizationType": "AWS_IAM" }),
    )
    .await;
    let target = mock_target(&emulator, case, &api_id).await;
    route_of(
        &emulator,
        case,
        &api_id,
        json!({ "routeKey": "whoami", "target": target }),
    )
    .await;

    let (status, created) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": stage })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateStage, got {status} {created}"
    );

    let (status, deployed) = deploy(&emulator, &api_id, json!({ "stageName": stage })).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateDeployment, got {status} {deployed}"
    );
    assert_eq!(
        deployed.get("deploymentStatus"),
        Some(&json!(DEPLOYED)),
        "case {case:?}: expected DeploymentStatus {DEPLOYED}, got {deployed}"
    );
    let deployment_id = as_str(&deployed, "deploymentId");

    // The stage the release named serves it, and the route still reports the authorization it
    // was created with and no target.
    let (status, served) = call(
        &emulator,
        "GET",
        &format!("/v2/apis/{api_id}/stages/{stage}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetStage, got {status} {served}"
    );
    assert_eq!(
        served.get("deploymentId"),
        Some(&json!(deployment_id)),
        "case {case:?}: expected the stage to serve {deployment_id:?}, got {served}"
    );
    let (status, route) = call(
        &emulator,
        "GET",
        &format!("/v2/apis/{api_id}/routes/{connect_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetRoute, got {status} {route}"
    );
    assert_eq!(
        route.get("authorizationType"),
        Some(&json!("AWS_IAM")),
        "case {case:?}: expected the route to keep its authorization, got {route}"
    );
    assert_eq!(
        route.get("target"),
        None,
        "case {case:?}: expected the route to name no target, got {route}"
    );
}

#[tokio::test]
async fn a_connect_route_that_dispatches_nothing_admits_the_handshake() {
    // No integration runs at the handshake of an authorization-only `$connect`, so the
    // connection is admitted and the api goes on serving messages: the route that dispatches
    // one answers it.
    let case = "a $connect route naming no target at all";
    let emulator = emulator();
    let api = create_api(&emulator, case, "connect-without-a-target").await;
    route_of(&emulator, case, &api.api_id, json!({ "routeKey": "$connect" })).await;

    let integration = create_integration(
        &emulator,
        case,
        &api.api_id,
        json!({
            "integrationType": "MOCK",
            "requestTemplates": { "$default": "{\"statusCode\": 200}" }
        }),
    )
    .await;
    create_integration_response(
        &emulator,
        case,
        &api.api_id,
        &integration,
        json!({
            "integrationResponseKey": "/2\\d\\d/",
            "responseTemplates": { "$default": "{\"served\":\"whoami\"}" }
        }),
    )
    .await;
    create_route(&emulator, case, &api.api_id, "whoami", &integration, true).await;
    create_stage(&emulator, case, &api.api_id, "prod", true).await;

    let mut socket = handshake_at(case, &api.authority, "/prod")
        .await
        .unwrap_or_else(|status| {
            panic!(
                "case {case:?}: a $connect route that dispatches nothing refuses no \
                 connection, got a handshake refused {status}"
            )
        });
    let answered = exchanged_reply(case, &mut socket, r#"{"action":"whoami"}"#).await;
    assert_eq!(
        answered, r#"{"served":"whoami"}"#,
        "case {case:?}: expected the dispatching route's own reply, got {answered:?}"
    );
}

#[tokio::test]
async fn each_protocol_words_the_no_route_refusal_in_its_own_sentence() {
    /// One row: an api holding no route at all, and the sentence its protocol's control plane
    /// refuses the deployment with.
    struct Row {
        case: &'static str,
        api: Value,
        refusal: &'static str,
    }

    let rows = [
        Row {
            case: "a WEBSOCKET api that holds no route",
            api: websocket_api("routeless-socket-api"),
            refusal: AT_LEAST_ONE_ROUTE_MESSAGE,
        },
        Row {
            case: "an HTTP api that holds no route",
            api: json!({ "name": "routeless-http-api", "protocolType": "HTTP" }),
            refusal: NO_VALID_ROUTES_MESSAGE,
        },
    ];

    let emulator = emulator();
    for row in rows {
        let case = row.case;
        let api_id = api_of(&emulator, case, row.api).await;
        let (status, refused) = deploy(&emulator, &api_id, json!({})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from CreateDeployment, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {refused}"
        );
        assert_eq!(
            as_str(&refused, "message"),
            row.refusal,
            "case {case:?}: expected the refusal to be worded {:?}, got {refused}",
            row.refusal
        );
        let listed = deployments(&emulator, case, &api_id).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused deployment must persist nothing, got {listed:?}"
        );
    }
}
