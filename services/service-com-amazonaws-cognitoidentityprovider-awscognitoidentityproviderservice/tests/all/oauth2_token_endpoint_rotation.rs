// SPDX-License-Identifier: CC0-1.0

//! The hosted token endpoint's `refresh_token` grant against the app client's ROTATION
//! configuration.
//!
//! RULE under test: **a refresh-token exchange renews the session the way the APP CLIENT is
//! configured to renew it, whichever surface the exchange is made on.**
//! `RefreshTokenRotationType` is "the configuration of your app client for refresh token
//! rotation. When enabled, your app client issues new ID, access, and refresh tokens when users
//! renew their sessions with refresh tokens. When disabled, token refresh issues only ID and
//! access tokens" (this service's model), and the renewal it describes "issues a new refresh
//! token and invalidates the original refresh token after an optional grace period"
//! (`GetTokensFromRefreshToken`), the grace period being the window in which "the original
//! refresh token that you're rotating out can remain valid ... This allows for client-side
//! retries" (`RefreshTokenRotationType.RetryGracePeriodSeconds`). That configuration belongs to
//! the client rather than to one operation, so the pool's hosted authorization server answers
//! the grant by it too (RFC 6749 §6: the authorization server MAY issue a new refresh token,
//! and then "the client MUST discard the old refresh token and replace it with the new refresh
//! token"):
//!
//! * a ROTATING client is answered a `refresh_token` of its own, the submitted one stops
//!   authorizing a refresh once its retry window lapses, and a retry inside that window
//!   supersedes the successor it abandoned;
//! * a client that does NOT rotate is answered no `refresh_token` at all and the one the caller
//!   already holds stays in force.
//!
//! The rows differ along what the rule generalises over: the rotation configuration the app
//! client holds — absent, switched off (with and without a grace period), switched on with no
//! grace period, with the member's published minimum, and with its published maximum — and
//! nothing here waits for a window to lapse: `0` is what the member documents as "the grace
//! period is disabled and a successful request immediately invalidates the submitted refresh
//! token", and the rows that need a live window use a value from the rest of the `@range 0..60`.
//!
//! Each row names the case it asserts and every assertion reports the actual value.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes the modelled calls of this suite to the
/// service; the signature itself is never checked here.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The published regional endpoint host the modelled calls of this suite are made on.
const PUBLISHED_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// A local address this emulator is reached at, which is where the hosted endpoints answer.
const LOCAL_HOST: &str = "127.0.0.1:9297";

/// The media type an OAuth2 request's form-encoded body travels in.
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The user every row signs in.
const USERNAME: &str = "rotating";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", PUBLISHED_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "{operation} answered a body that is not JSON ({error}): {:?}",
            String::from_utf8_lossy(response.body())
        )
    });
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// What one request to a hosted endpoint answered.
struct Answered {
    status: u16,
    body: Value,
}

impl Answered {
    /// The `error` code the answer carries, or `<none>` when it carries none.
    fn error(&self) -> &str {
        self.body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("<none>")
    }

    /// The `refresh_token` the answer carries, if any.
    fn refresh_token(&self) -> Option<String> {
        self.body
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// POST a form to the hosted endpoint at `path`.
async fn post_form(router: &MultiServiceRouter, path: &str, fields: &[(&str, &str)]) -> Answered {
    let body: String = fields
        .iter()
        .map(|(name, value)| {
            format!(
                "{}={}",
                ::url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>(),
                ::url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>()
            )
        })
        .collect::<Vec<String>>()
        .join("&");
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", LOCAL_HOST)
        .header("content-type", FORM_MEDIA_TYPE)
        .body(Bytes::from(body))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "a hosted endpoint answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    Answered { status, body }
}

/// A pool with a hosted domain, one app client configured with `rotation`, and one user signed
/// in through it.
struct Hosted {
    domain: String,
    client_id: String,
    /// The refresh token the sign-in issued.
    refresh_token: String,
}

impl Hosted {
    /// The path of this pool's token endpoint.
    fn token_path(&self) -> String {
        format!("/{}/oauth2/token", self.domain)
    }

    /// The path of this pool's revocation endpoint.
    fn revoke_path(&self) -> String {
        format!("/{}/oauth2/revoke", self.domain)
    }
}

/// Create a pool with the domain `domain`, an app client configured with `rotation`, and a
/// confirmed user signed in through that client.
async fn hosted(router: &MultiServiceRouter, domain: &str, rotation: Option<Value>) -> Hosted {
    let user_pool_id = ok(
        router,
        "CreateUserPool",
        &json!({ "PoolName": format!("{domain}-pool") }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let mut body = Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("ClientName".to_string(), json!("hosted-client"));
    // An app client that ROTATES its refresh tokens carries no `ALLOW_REFRESH_TOKEN_AUTH`: the
    // rotation replaces that legacy flow, and a create naming both is refused.
    let rotates = rotation
        .as_ref()
        .and_then(|rotation| rotation.get("Feature"))
        .and_then(Value::as_str)
        == Some("ENABLED");
    let mut flows = vec!["ALLOW_USER_PASSWORD_AUTH"];
    if !rotates {
        flows.push("ALLOW_REFRESH_TOKEN_AUTH");
    }
    body.insert("ExplicitAuthFlows".to_string(), json!(flows));
    if let Some(rotation) = rotation {
        body.insert("RefreshTokenRotation".to_string(), rotation);
    }
    let client_id = ok(router, "CreateUserPoolClient", &Value::Object(body)).await
        ["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    ok(
        router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
    )
    .await;
    ok(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let refresh_token = signed_in["AuthenticationResult"]["RefreshToken"]
        .as_str()
        .expect("a sign-in carries a refresh token")
        .to_string();
    Hosted {
        domain: domain.to_string(),
        client_id,
        refresh_token,
    }
}

/// Exchange `refresh_token` at `pool`'s token endpoint.
async fn exchange(router: &MultiServiceRouter, pool: &Hosted, refresh_token: &str) -> Answered {
    post_form(
        router,
        &pool.token_path(),
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &pool.client_id),
            ("refresh_token", refresh_token),
        ],
    )
    .await
}

/// One row: the rotation configuration an app client holds, and what the grant owes under it.
struct Row {
    /// The case this row asserts.
    case: &'static str,
    /// The `RefreshTokenRotation` the app client is created with.
    rotation: Option<Value>,
    /// Whether the exchange issues a replacement refresh token at all.
    rotates: bool,
    /// Whether the SUBMITTED token still authorizes an exchange afterwards: a client that does
    /// not rotate keeps it in force, and a rotating client keeps it only while its retry grace
    /// period has not lapsed.
    submitted_survives: bool,
}

/// The domain label each row's pool is created with: a label of the form a prefix domain takes,
/// one per row so the rows do not share a hosted authorization server.
fn domain_of(index: usize) -> String {
    format!("rotation-grant-{index}")
}

#[tokio::test]
async fn the_hosted_token_endpoint_renews_the_session_as_the_app_client_is_configured_to() {
    let rows = [
        Row {
            case: "no rotation configuration at all",
            rotation: None,
            rotates: false,
            submitted_survives: true,
        },
        Row {
            case: "rotation switched off",
            rotation: Some(json!({ "Feature": "DISABLED" })),
            rotates: false,
            submitted_survives: true,
        },
        Row {
            case: "rotation switched off with a grace period configured",
            rotation: Some(json!({ "Feature": "DISABLED", "RetryGracePeriodSeconds": 30 })),
            rotates: false,
            submitted_survives: true,
        },
        Row {
            case: "rotation switched on, grace period left out",
            rotation: Some(json!({ "Feature": "ENABLED" })),
            rotates: true,
            submitted_survives: false,
        },
        Row {
            case: "rotation switched on at the published minimum grace period",
            rotation: Some(json!({ "Feature": "ENABLED", "RetryGracePeriodSeconds": 0 })),
            rotates: true,
            submitted_survives: false,
        },
        Row {
            case: "rotation switched on at the published maximum grace period",
            rotation: Some(json!({ "Feature": "ENABLED", "RetryGracePeriodSeconds": 60 })),
            rotates: true,
            submitted_survives: true,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let router = router();
        let pool = hosted(&router, &domain_of(index), row.rotation).await;
        let submitted = pool.refresh_token.clone();

        let first = exchange(&router, &pool, &submitted).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the refresh grant must be served, got {} with {}",
            first.status, first.body
        );
        let issued = first.refresh_token();
        assert_eq!(
            issued.is_some(),
            row.rotates,
            "case {case:?}: expected the grant to carry a refresh token: {}, got {}",
            row.rotates,
            first.body
        );

        let replay = exchange(&router, &pool, &submitted).await;
        if row.submitted_survives {
            assert_eq!(
                replay.status, 200,
                "case {case:?}: the submitted refresh token must still authorize an exchange, got \
                 {} with {}",
                replay.status, replay.body
            );
        } else {
            assert_eq!(
                (replay.status, replay.error()),
                (400, "invalid_grant"),
                "case {case:?}: a rotated-out refresh token must be refused, got {} with {}",
                replay.status,
                replay.body
            );
        }

        let Some(issued) = issued else {
            continue;
        };
        assert_ne!(
            issued, submitted,
            "case {case:?}: the issued refresh token must not be the submitted one"
        );
        // A retry inside a live grace period abandons the successor the first attempt issued, so
        // the token in force after the replay is whichever token the LAST served exchange
        // issued; either way the caller holds exactly one that renews the session again.
        let in_force = replay.refresh_token().unwrap_or(issued);
        let again = exchange(&router, &pool, &in_force).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: the refresh token the rotation issued must renew the session, got {} \
             with {}",
            again.status, again.body
        );
        assert!(
            again
                .refresh_token()
                .is_some_and(|rotated| rotated != in_force),
            "case {case:?}: that renewal rotates in its turn, got {}",
            again.body
        );
    }
}

/// The replacement a rotation issued continues the SIGN-IN the submitted token belonged to, so
/// the revocation endpoint — which "revokes all of the access tokens generated by, and at the
/// same time as, the specified refresh token" (`RevokeToken` in this service's model) — ends the
/// whole lineage whichever of its refresh tokens is presented to it.
#[tokio::test]
async fn revoking_a_rotated_refresh_token_ends_the_sign_in_it_continues() {
    // Both halves of the lineage: the token the rotation issued, and the one the sign-in did.
    for (index, revoke_the_replacement) in [true, false].into_iter().enumerate() {
        let case = format!("revoking the replacement: {revoke_the_replacement}");
        let router = router();
        let pool = hosted(
            &router,
            &format!("rotation-revoke-{index}"),
            Some(json!({ "Feature": "ENABLED", "RetryGracePeriodSeconds": 60 })),
        )
        .await;
        let submitted = pool.refresh_token.clone();

        let rotated = exchange(&router, &pool, &submitted).await;
        let replacement = rotated.refresh_token().unwrap_or_else(|| {
            panic!(
                "case {case:?}: a rotating client must issue a new refresh token, got {}",
                rotated.body
            )
        });

        let presented = if revoke_the_replacement {
            replacement.clone()
        } else {
            submitted.clone()
        };
        let revoked = post_form(
            &router,
            &pool.revoke_path(),
            &[("token", &presented), ("client_id", &pool.client_id)],
        )
        .await;
        assert_eq!(
            revoked.status, 200,
            "case {case:?}: the revocation must be served, got {} with {}",
            revoked.status, revoked.body
        );

        for (label, token) in [("the replacement", &replacement), ("the original", &submitted)] {
            let answered = exchange(&router, &pool, token).await;
            assert_eq!(
                (answered.status, answered.error()),
                (400, "invalid_grant"),
                "case {case:?}: {label} must grant nothing once the sign-in is revoked, got {} \
                 with {}",
                answered.status,
                answered.body
            );
        }
    }
}
