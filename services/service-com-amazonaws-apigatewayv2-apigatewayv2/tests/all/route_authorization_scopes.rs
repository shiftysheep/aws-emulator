// SPDX-License-Identifier: CC0-1.0

//! Which route may carry `AuthorizationScopes`.
//!
//! The rule these cases assert, one level above the recorded case (a create naming scopes on
//! a route whose authorization type cannot evaluate any):
//!
//! > **A route's `AuthorizationScopes` are claims of a TOKEN** — "the authorization scopes
//! > supported by this route … the scopes are used with a JWT authorizer to authorize the
//! > method invocation" (`Route$AuthorizationScopes`) — **so only a route whose
//! > `AuthorizationType` makes its decision from a token's scopes may list any.** A route of
//! > any other type that lists scopes lists claims nothing would ever read, and is refused 400
//! > `BadRequestException` with the sentence `Invalid Route authorization type specified.
//! > Authorization Scopes are only valid for COGNITO_USER_POOLS and JWT authorization types`
//! > by every writer of a route, with nothing written: a refused create mints no route, and a
//! > refused patch leaves the stored route exactly as it was. A route listing NO scope asks
//! > for nothing to be evaluated and is refused under no type at all.
//!
//! The rows span what the rule generalises over: every value of the modelled
//! `AuthorizationType` catalog (`crate::ops::types::AUTHORIZATION_TYPE_VALUES`, read here
//! rather than written out) including the value a request that names none is defaulted to,
//! how many scopes the route lists (none, one, several), the route key, and both writers of a
//! route.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::ops::types::AUTHORIZATION_TYPE_VALUES;
use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    AUTHORIZATION_SCOPES_TYPE_MESSAGE, JWT_AUTHORIZATION_TYPE,
};

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The error this service refuses a request its own input is wrong in with.
const BAD_REQUEST: &str = "BadRequestException";

/// A well-formed Lambda authorizer URI, the form `AuthorizerUri` documents.
fn lambda_uri() -> String {
    "arn:aws:apigateway:eu-west-1:lambda:path/2015-03-31/functions/\
     arn:aws:lambda:eu-west-1:123456789012:function:scoped-routes/invocations"
        .to_string()
}

/// Create one HTTP api and answer its `ApiId`: "For HTTP APIs, valid values are NONE …, JWT …,
/// AWS_IAM … and CUSTOM", so every value of the catalog is one this api's routes may carry.
async fn create_api(emulator: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Create one authorizer of `authorizer_type` under `api_id` and answer its `AuthorizerId`.
async fn create_authorizer(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    authorizer_type: &str,
) -> String {
    let mut request = json!({
        "name": format!("scopes-{}", authorizer_type.to_lowercase()),
        "authorizerType": authorizer_type,
        "identitySource": ["$request.header.Authorization"]
    });
    if authorizer_type == JWT_AUTHORIZATION_TYPE {
        request["jwtConfiguration"] = json!({ "issuer": "https://example-issuer.test/oauth2" });
    } else {
        request["authorizerUri"] = json!(lambda_uri());
        request["authorizerPayloadFormatVersion"] = json!("2.0");
    }
    let (status, created) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/authorizers"),
        Some(request),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateAuthorizer, got {status} {created}"
    );
    as_str(&created, "authorizerId")
}

/// How many routes an api holds, read back through `GetRoutes`.
async fn route_count(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> usize {
    let (status, listed) = call(emulator, "GET", &format!("/v2/apis/{api_id}/routes"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetRoutes, got {status} {listed}"
    );
    listed
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// Assert `body` is the refusal a route listing scopes its type cannot evaluate earns.
fn assert_refused(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: scopes on a type that cannot evaluate them must be refused 400, got \
         {status} {body}"
    );
    assert_eq!(
        error_code(body),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {body}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(AUTHORIZATION_SCOPES_TYPE_MESSAGE),
        "case {case:?}: expected the member's own sentence, got {body}"
    );
}

/// The `AuthorizerId` a route of `authorization_type` has to name, out of the ids the api
/// minted: `JWT` is authorized by a JWT authorizer, `CUSTOM` by a `REQUEST` one, and the
/// other types name none.
fn authorizer_for(authorization_type: &str, jwt: &str, request: &str) -> Option<String> {
    match authorization_type {
        JWT_AUTHORIZATION_TYPE => Some(jwt.to_string()),
        "CUSTOM" => Some(request.to_string()),
        _ => None,
    }
}

/// RULE, over the create: the whole modelled `AuthorizationType` catalog crossed with the
/// scopes a route lists. Only the token-scoped type may list any; every other type is refused
/// and mints no route, and a route that lists none is accepted under every type.
#[tokio::test]
async fn only_a_token_scoped_route_is_created_with_authorization_scopes() {
    let emulator = emulator();
    let case = "the scopes table";
    let api_id = create_api(&emulator, case, "route-scopes").await;
    let jwt = create_authorizer(&emulator, case, &api_id, "JWT").await;
    let request = create_authorizer(&emulator, case, &api_id, "REQUEST").await;

    // The scope lists a row can ask for: none, one, several. `None` is a request that names
    // no `authorizationScopes` member at all.
    let scope_lists: &[(&str, Option<Value>)] = &[
        ("naming no scopes member at all", None),
        ("an empty scopes list", Some(json!([]))),
        ("one scope", Some(json!(["profile"]))),
        (
            "several scopes",
            Some(json!(["profile", "orders/read", "orders/write"])),
        ),
    ];

    let mut minted = 0;
    let mut route = 0;
    for authorization_type in AUTHORIZATION_TYPE_VALUES {
        for (scopes_label, scopes) in scope_lists {
            let label = format!("{authorization_type} {scopes_label}");
            let lists_scopes = scopes
                .as_ref()
                .and_then(Value::as_array)
                .is_some_and(|entries| !entries.is_empty());
            let accepted = !lists_scopes || *authorization_type == JWT_AUTHORIZATION_TYPE;

            let mut body = json!({
                "routeKey": format!("GET /scoped-{route}"),
                "authorizationType": authorization_type
            });
            if let Some(scopes) = scopes {
                body["authorizationScopes"] = scopes.clone();
            }
            if let Some(authorizer_id) = authorizer_for(authorization_type, &jwt, &request) {
                body["authorizerId"] = json!(authorizer_id);
            }
            route += 1;

            let (status, answered) = call(
                &emulator,
                "POST",
                &format!("/v2/apis/{api_id}/routes"),
                Some(body),
            )
            .await;
            if accepted {
                minted += 1;
                assert_eq!(
                    status, 201,
                    "case {label:?}: expected 201 from CreateRoute, got {status} {answered}"
                );
                // The round trip: what the create answered is what a later read reports.
                let route_id = as_str(&answered, "routeId");
                let (status, fetched) = call(
                    &emulator,
                    "GET",
                    &format!("/v2/apis/{api_id}/routes/{route_id}"),
                    None,
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: expected 200 from GetRoute, got {status} {fetched}"
                );
                // A route holding no entries under a collection reports no such member at all
                // (`crate::route_empty_collections`).
                let expected = lists_scopes.then(|| scopes.clone().unwrap_or_default());
                assert_eq!(
                    fetched.get("authorizationScopes").cloned(),
                    expected,
                    "case {label:?}: GetRoute must report {expected:?}, got {fetched}"
                );
            } else {
                assert_refused(&label, status, &answered);
            }
            // A refused create mints nothing, so the api holds exactly the accepted rows.
            let held = route_count(&emulator, &label, &api_id).await;
            assert_eq!(
                held, minted,
                "case {label:?}: expected the api to hold {minted} route(s), got {held}"
            );
        }
    }
}

/// A route that names NO authorization type is open access ("valid values are NONE for open
/// access", `Route$AuthorizationType`), which decides without a token — so it may list no
/// scope either.
#[tokio::test]
async fn a_route_naming_no_authorization_type_may_list_no_scope() {
    let emulator = emulator();
    let case = "a route naming no authorization type";
    let api_id = create_api(&emulator, case, "route-scopes-defaulted").await;

    let (status, refused) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({ "routeKey": "GET /defaulted", "authorizationScopes": ["profile"] })),
    )
    .await;
    assert_refused(case, status, &refused);
    let held = route_count(&emulator, case, &api_id).await;
    assert_eq!(
        held, 0,
        "case {case:?}: the refused create must mint no route, got {held}"
    );
}

/// RULE, over the other writer: a patch that would leave the MERGED route listing scopes its
/// authorization type cannot evaluate is refused and changes nothing — whether it adds the
/// scopes or moves a scoped route onto such a type.
#[tokio::test]
async fn a_patch_cannot_leave_a_route_listing_scopes_its_type_cannot_evaluate() {
    let emulator = emulator();
    let case = "patched scopes";
    let api_id = create_api(&emulator, case, "route-scopes-patch").await;
    let jwt = create_authorizer(&emulator, case, &api_id, "JWT").await;

    // (what the row is, the route as created, the patch)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "scopes added to an open route",
            json!({ "routeKey": "GET /open", "authorizationType": "NONE" }),
            json!({ "authorizationScopes": ["profile"] }),
        ),
        (
            "scopes added to an IAM-authorized route",
            json!({ "routeKey": "GET /iam", "authorizationType": "AWS_IAM" }),
            json!({ "authorizationScopes": ["profile", "orders/read"] }),
        ),
        (
            "a scoped route moved onto open access",
            json!({
                "routeKey": "GET /scoped",
                "authorizationType": "JWT",
                "authorizerId": jwt,
                "authorizationScopes": ["profile"]
            }),
            json!({ "authorizationType": "NONE" }),
        ),
    ];

    for (case, create, patch) in rows {
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(create),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateRoute, got {status} {created}"
        );
        let route_id = as_str(&created, "routeId");

        let (status, refused) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}/routes/{route_id}"),
            Some(patch),
        )
        .await;
        assert_refused(case, status, &refused);

        let (status, after) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/routes/{route_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRoute, got {status} {after}"
        );
        assert_eq!(
            after, created,
            "case {case:?}: the refused patch must change nothing; expected {created}, got \
             {after}"
        );
    }

    // The patch that CLEARS the scopes alongside the type it moves to is accepted: the merged
    // route lists none.
    let case = "a scoped route moved onto open access, clearing its scopes";
    let (status, created) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({
            "routeKey": "GET /cleared",
            "authorizationType": "JWT",
            "authorizerId": jwt,
            "authorizationScopes": ["profile"]
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateRoute, got {status} {created}"
    );
    let route_id = as_str(&created, "routeId");
    let (status, patched) = call(
        &emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}/routes/{route_id}"),
        Some(json!({ "authorizationType": "NONE", "authorizationScopes": [] })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from UpdateRoute, got {status} {patched}"
    );
    assert_eq!(
        patched.get("authorizationScopes"),
        None,
        "case {case:?}: the merged route lists no scope, so no such member is reported, got \
         {patched}"
    );
}
