// SPDX-License-Identifier: CC0-1.0

//! What a pool's token endpoint answers a `client_credentials` grant it cannot issue.
//!
//! RULE under test: **the token endpoint refuses a `client_credentials` grant the app
//! client's stored configuration does not authorize — the grant absent from its
//! `AllowedOAuthFlows`, or any scope the request asks for outside its `AllowedOAuthScopes` —
//! with HTTP 400 and the `error` code `invalid_grant`, issuing no token at all.** `unauthorized_client` is the code Amazon Cognito's token endpoint reserves
//! for the flows that answer a USER's sign-in — "the client isn't allowed for code grant flow
//! or for refreshing tokens" (Amazon Cognito Developer Guide, "Token endpoint") — so a
//! machine-to-machine grant this authorization server cannot issue is reported as the grant
//! the client does not have, whichever part of its configuration withholds it. A client
//! branches on that code, so one grant it cannot make is never reported two ways.
//!
//! The rows span what the rule generalises over: WHICH part of the stored configuration
//! withholds the grant (a client configured for the authorization-code flow alone, a client
//! configured for no OAuth flow at all, a client asking for a scope outside the ones it may
//! authorize, and a client asking for such a scope beside one it may), and the boundary in the
//! other direction — a request that asks only for scopes the client MAY authorize, and one
//! that asks for none at all, are served.
//!
//! Nothing is asserted against a value baked into the service: every client id, secret and
//! scope comes back from the state the setup calls created.
//!
//! The harness is the one `hosted_sign_in_form_token.rs` builds for this service's hosted
//! authorization server, reached through the test crate root rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_sign_in_form_token::{
    hosted_pool, ok, post_form, router, RESOURCE_SCOPES, RESOURCE_SERVER,
};

/// The `error` code a grant the app client's configuration does not authorize earns.
const INVALID_GRANT: &str = "invalid_grant";

/// Create one more app client of the fixture pool with `configuration` merged into it, and
/// answer its id and secret.
async fn extra_client(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    name: &str,
    configuration: ::serde_json::Value,
) -> (String, String) {
    let mut body = ::serde_json::json!({
        "UserPoolId": user_pool_id,
        "ClientName": name,
        "GenerateSecret": true,
    });
    if let (Some(target), Some(members)) = (body.as_object_mut(), configuration.as_object()) {
        for (member, value) in members {
            target.insert(member.clone(), value.clone());
        }
    }
    let created = ok(router, "CreateUserPoolClient", &body).await;
    let client = &created["UserPoolClient"];
    (
        client["ClientId"]
            .as_str()
            .expect("a minted client id")
            .to_string(),
        client["ClientSecret"]
            .as_str()
            .expect("a generated client secret")
            .to_string(),
    )
}

/// One row: the case, the app client credentials the grant is made with, the scope it asks
/// for, and the scopes the token must carry — `None` where the grant is refused instead.
type Row = (
    &'static str,
    (String, String),
    Option<String>,
    Option<Vec<String>>,
);

#[tokio::test]
async fn a_client_credentials_grant_the_configuration_withholds_is_an_invalid_grant() {
    let router = router();
    let hosted = hosted_pool(&router, "m2m-refusal-pool", "m2m-refusal-domain").await;
    let user_pool_id = hosted.user_pool_id.clone();
    let token_path = hosted.under_domain("/oauth2/token");
    let permitted: Vec<String> = RESOURCE_SCOPES
        .iter()
        .map(|scope| hosted.scope(scope))
        .collect();
    let undefined = format!("{RESOURCE_SERVER}/not-a-scope-this-client-may-authorize");

    // An app client configured for NO OAuth flow at all: the grant is absent from its stored
    // configuration altogether.
    let no_flows = extra_client(
        &router,
        &user_pool_id,
        "m2m-no-flows",
        ::serde_json::json!({}),
    )
    .await;

    let rows: Vec<Row> = vec![
        (
            "a client configured for the authorization-code flow alone",
            (hosted.client_id.clone(), hosted.client_secret.clone()),
            None,
            None,
        ),
        (
            "a client configured for the code flow, asking for a scope it holds",
            (hosted.client_id.clone(), hosted.client_secret.clone()),
            Some("openid".to_string()),
            None,
        ),
        (
            "a client configured for no OAuth flow at all",
            no_flows,
            None,
            None,
        ),
        (
            "a client holding the grant, asking for a scope outside its own",
            (
                hosted.machine_client_id.clone(),
                hosted.machine_client_secret.clone(),
            ),
            Some(undefined.clone()),
            None,
        ),
        (
            "a client holding the grant, asking for a scope it may authorize",
            (
                hosted.machine_client_id.clone(),
                hosted.machine_client_secret.clone(),
            ),
            Some(permitted[1].clone()),
            Some(vec![permitted[1].clone()]),
        ),
        (
            "a client holding the grant, asking for one of each",
            (
                hosted.machine_client_id.clone(),
                hosted.machine_client_secret.clone(),
            ),
            Some(format!("{} {undefined}", permitted[0])),
            None,
        ),
        (
            "a client holding the grant, asking for both scopes it may authorize",
            (
                hosted.machine_client_id.clone(),
                hosted.machine_client_secret.clone(),
            ),
            Some(format!("{} {}", permitted[0], permitted[1])),
            Some(vec![permitted[0].clone(), permitted[1].clone()]),
        ),
    ];

    for (case, (client_id, client_secret), asked, granted) in rows {
        let mut fields: Vec<(&str, &str)> = vec![
            ("grant_type", "client_credentials"),
            ("client_id", &client_id),
            ("client_secret", &client_secret),
        ];
        if let Some(asked) = asked.as_deref() {
            fields.push(("scope", asked));
        }
        let answered = post_form(&router, &token_path, &fields).await;
        let body = answered.json();
        let Some(granted) = granted else {
            assert_eq!(
                (answered.status, body["error"].as_str()),
                (400, Some(INVALID_GRANT)),
                "case {case:?}: expected 400 {INVALID_GRANT:?}, got {answered:?}"
            );
            assert_eq!(
                body.get("access_token"),
                None,
                "case {case:?}: a refused grant issues no token, got {answered:?}"
            );
            continue;
        };
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the grant must be served, got {answered:?}"
        );
        let access_token = body["access_token"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a served grant answers a token: {body}"));
        let claimed: Vec<String> = ::service_common::jwt::read(access_token)
            .unwrap_or_else(|defect| {
                panic!("case {case:?}: expected a signed token, got {defect:?}")
            })
            .claimed_scopes()
            .into_iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            claimed, granted,
            "case {case:?}: expected the token to carry {granted:?}, got {claimed:?}"
        );
    }
}
