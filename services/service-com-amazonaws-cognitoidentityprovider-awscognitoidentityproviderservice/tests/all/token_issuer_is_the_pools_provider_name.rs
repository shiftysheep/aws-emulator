// SPDX-License-Identifier: CC0-1.0

//! The `iss` claim EVERY token-minting path of a user pool stamps, against the URL that pool
//! publishes its OpenID Connect documents under.
//!
//! The rule under test, one level above the reported case (an ID token minted for a
//! user-pool sign-in whose `iss` named a host that publishes no document at all):
//!
//! > A user pool's token issuer is the URL it SERVES its OpenID Connect documents under —
//! > the endpoint of this emulator the pool was created through with the pool's id as the
//! > whole path, and the pool's PROVIDER NAME
//! > `https://cognito-idp.<region>.<dns-suffix>/<UserPoolId>` (with the `issuer-` label in
//! > front of the endpoint prefix for the `UPDATED` issuer type) for a pool created by a
//! > client that resolves AWS's own hostnames — and every token the pool mints carries
//! > exactly that string in `iss`, whichever minting path issued it. Both spellings resolve
//! > to the pool for every verifier of a user-pool token, which is what lets a client take
//! > the issuer off a token, or key a `Logins` map by the pool's provider name, and name this
//! > one pool.
//!
//! An issuer is the URL a verifier DEREFERENCES: it reads `iss`, fetches
//! `<iss>/.well-known/openid-configuration` and then the key set that document locates
//! (Amazon Cognito Developer Guide, "Verifying a JSON web token"), which is why the claim is
//! the base those documents are served under. On AWS that base is the provider-name form
//! `IssuerConfigurationType.Type` states
//! (`smithy_query(query="shape",shape="IssuerConfigurationType")`) — "the issuer URL is
//! hosted in the user pool's region… Original issuers have the format of
//! `https://cognito-idp.[region].amazonaws.com/[userPoolId]`", and "updated issuers have the
//! format of `https://issuer-cognito-idp.[region].amazonaws.com/[userPoolId]`" — which Amazon
//! Cognito Identity's `CognitoIdentityProvider$ProviderName` carries as well ("the
//! provider name for an Amazon Cognito user pool. For example:
//! cognito-idp.us-east-1.amazonaws.com/us-east-1_123456789"), and which still resolves to the
//! pool here. The claim set inside the JWS is recorded behaviour; WHERE those documents are
//! served is `pool_issuer_address`'s subject.
//!
//! The rows span what the rule generalises over: the Region the pool lives in, the issuer
//! configuration it holds (none, `ORIGINAL`, `UPDATED` — which moves the documented host's
//! first label) and the endpoint the caller dialled (a loopback literal with a port, the
//! loopback name on another port, a bracketed IPv6 literal, and this service's own published
//! regional host, which is a caller resolving nothing of this emulator). Each row drives EVERY
//! path that mints a token — the admin sign-in, the refresh of that sign-in, and the
//! machine-to-machine client-credentials grant — because the rule is about the token-issuance
//! component the three share, and asserts for each minted token that its `iss` is the pool's
//! published issuer and that this value resolves to that pool.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

// The JOSE reading and the string-member helper this test target already writes once
// (`crate::pool_issuer_address`), imported rather than copied.
use crate::pool_issuer_address::{header_and_claims, member};

/// The local name of this service's Smithy shape, which is the `X-Amz-Target` prefix a client
/// writes.
const TARGET_PREFIX: &str = "AWSCognitoIdentityProviderService";

/// This service's SigV4 signing name, the 4th field of a credential scope.
const SIGNING_NAME: &str = "cognito-idp";

/// The user every row signs in, and a password satisfying a default pool's policy.
const USERNAME: &str = "tenant-a";
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// A `ClientSecretType`-shaped secret (pattern `^[\w+]+$`, length 24..64) every row's app
/// client holds, so the client-credentials grant can present it.
const CLIENT_SECRET: &str = "m2msecret00000000000000001";

/// The resource server and the scope its app clients are allowed, so the grant has a scope to
/// authorize.
const RESOURCE_SERVER: &str = "tenants";
const SCOPE: &str = "tenants/read";

/// One deployment: the Region the pool lives in, the issuer configuration it holds, the
/// endpoint the caller dials, and the issuer HOST its tokens must therefore name.
struct Row {
    case: &'static str,
    region: &'static str,
    /// The `IssuerConfiguration.Type` the create asks for, or `None` for a pool that
    /// configures none.
    issuer_type: Option<&'static str>,
    /// The `Host` every call of the row carries.
    dialled_host: &'static str,
    /// The AUTHORITY the issuer of this pool's tokens carries — the endpoint the create
    /// reached when that is an endpoint of this emulator, and the provider-name host for a
    /// client that resolves AWS's own hostnames — written out in full so a row states the
    /// whole value rather than re-deriving it the way the code under test does.
    issuer_authority: &'static str,
    /// The host the pool's provider name carries, which still resolves to the pool for a
    /// verifier configured from AWS's own documentation.
    issuer_host: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the reported case: a client configured with this emulator's loopback endpoint",
        region: "us-west-2",
        issuer_type: None,
        dialled_host: "127.0.0.1:45563",
        issuer_authority: "127.0.0.1:45563",
        issuer_host: "cognito-idp.us-west-2.amazonaws.com",
    },
    Row {
        case: "another Region, reached at the loopback NAME on another port",
        region: "eu-central-1",
        issuer_type: Some("ORIGINAL"),
        dialled_host: "localhost:9297",
        issuer_authority: "localhost:9297",
        issuer_host: "cognito-idp.eu-central-1.amazonaws.com",
    },
    Row {
        case: "the UPDATED issuer type on a bracketed IPv6 literal",
        region: "ap-northeast-1",
        issuer_type: Some("UPDATED"),
        dialled_host: "[::1]:8443",
        issuer_authority: "[::1]:8443",
        issuer_host: "issuer-cognito-idp.ap-northeast-1.amazonaws.com",
    },
    Row {
        case: "a client that resolves AWS's own hostnames, on this service's regional host",
        region: "us-east-1",
        issuer_type: None,
        dialled_host: "cognito-idp.us-east-1.amazonaws.com",
        issuer_authority: "cognito-idp.us-east-1.amazonaws.com",
        issuer_host: "cognito-idp.us-east-1.amazonaws.com",
    },
];

/// One emulator with just this service mounted, beside the engine its state lives in.
fn router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    // Signature verification belongs to the emulator, not to this check.
    router.set_request_authentication(false);
    (router, engine)
}

/// Call `operation` on the endpoint `row.dialled_host` addresses, signed for `row.region`,
/// requiring success, and answer its response body.
async fn ok(router: &MultiServiceRouter, row: &Row, operation: &str, body: &Value) -> Value {
    let response = router
        .dispatch(
            http::Request::builder()
                .method("POST")
                .uri("/")
                .header("host", row.dialled_host)
                .header("content-type", "application/x-amz-json-1.1")
                .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
                .header(
                    "authorization",
                    format!(
                        "AWS4-HMAC-SHA256 \
                         Credential=AKIDEXAMPLE/20260101/{}/{SIGNING_NAME}/aws4_request, \
                         SignedHeaders=host;x-amz-date, Signature=0000",
                        row.region
                    ),
                )
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "case {:?}: {operation} answered a body that is not JSON ({error}): {:?}",
            row.case,
            String::from_utf8_lossy(response.body())
        )
    });
    assert_eq!(
        status, 200,
        "case {:?}: {operation} must succeed, got {status} with {payload}",
        row.case
    );
    payload
}

/// The claim set of the compact JWS `token`, read with the shared JOSE reading.
fn claims(case: &str, token: &str) -> Value {
    header_and_claims(case, token).1
}

/// The pool, the app clients and the user `row` needs, created through the endpoint it
/// dials.
struct Fixture {
    user_pool_id: String,
    /// The public app client the sign-in and the refresh are driven through.
    client_id: String,
    /// The confidential app client the machine-to-machine grant is driven through, which
    /// holds [`CLIENT_SECRET`].
    m2m_client_id: String,
}

async fn fixture(router: &MultiServiceRouter, row: &Row, index: usize) -> Fixture {
    let mut create = json!({ "PoolName": format!("provider-name-pool-{index}") });
    if let Some(issuer_type) = row.issuer_type {
        create["IssuerConfiguration"] = json!({ "Type": issuer_type });
    }
    let user_pool_id = member(
        row.case,
        &ok(router, row, "CreateUserPool", &create).await["UserPool"],
        "Id",
    );
    // A resource server, so the client-credentials grant has a scope of this pool to
    // authorize ("each scope must belong to a resource server in your user pool",
    // `GetClientToken.Scopes`).
    ok(
        router,
        row,
        "CreateResourceServer",
        &json!({
            "UserPoolId": user_pool_id,
            "Identifier": RESOURCE_SERVER,
            "Name": "the tenants resource server",
            "Scopes": [{ "ScopeName": "read", "ScopeDescription": "read a tenant" }],
        }),
    )
    .await;
    let client_id = member(
        row.case,
        &ok(
            router,
            row,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": "provider-name-client",
                "ExplicitAuthFlows": [
                    "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                    "ALLOW_REFRESH_TOKEN_AUTH",
                ],
            }),
        )
        .await["UserPoolClient"],
        "ClientId",
    );
    // "To use this operation, you must configure the app client with a client secret and
    // enable the ALLOW_CLIENT_TOKEN_AUTH authentication flow" (`GetClientToken`), so the
    // machine-to-machine grant is driven through a client of its own.
    let mut m2m = Map::new();
    m2m.insert("UserPoolId".to_string(), json!(user_pool_id));
    m2m.insert("ClientName".to_string(), json!("provider-name-m2m-client"));
    m2m.insert("ClientSecret".to_string(), json!(CLIENT_SECRET));
    m2m.insert(
        "ExplicitAuthFlows".to_string(),
        json!(["ALLOW_CLIENT_TOKEN_AUTH"]),
    );
    m2m.insert("AllowedOAuthFlows".to_string(), json!(["client_credentials"]));
    m2m.insert("AllowedOAuthFlowsUserPoolClient".to_string(), json!(true));
    m2m.insert("AllowedOAuthScopes".to_string(), json!([SCOPE]));
    let m2m_client_id = member(
        row.case,
        &ok(router, row, "CreateUserPoolClient", &Value::Object(m2m)).await["UserPoolClient"],
        "ClientId",
    );
    ok(
        router,
        row,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        router,
        row,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    Fixture {
        user_pool_id,
        client_id,
        m2m_client_id,
    }
}

/// Every token every minting path issues names the URL the pool publishes its documents
/// under as its `iss`, and that value — like the pool's provider name — resolves to the pool
/// it was minted by.
#[tokio::test]
async fn every_minted_token_names_the_pools_published_issuer() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = router_and_engine();
        let fixture = fixture(&router, row, index).await;
        let expected = format!("https://{}/{}", row.issuer_authority, fixture.user_pool_id);
        // The pool's provider name, which a `Logins` map, a `CognitoIdentityProviders` entry
        // or a principal-tag mapping is keyed by, resolves to this pool whatever endpoint it
        // was created through.
        let provider_name = format!("https://{}/{}", row.issuer_host, fixture.user_pool_id);
        assert!(
            state::is_pool_issuer(row.region, &fixture.user_pool_id, &provider_name),
            "case {case:?}: the provider name {provider_name:?} must resolve to the pool"
        );

        // The admin sign-in, and the refresh of that same sign-in, and the
        // machine-to-machine grant: every path this service mints a token on.
        let signed_in = ok(
            &router,
            row,
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": fixture.user_pool_id,
                "ClientId": fixture.client_id,
                "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                "AuthParameters": {
                    "USERNAME": USERNAME,
                    "PASSWORD": GOOD_PASSWORD,
                },
            }),
        )
        .await["AuthenticationResult"]
            .clone();
        let refresh_token = member(case, &signed_in, "RefreshToken");
        let refreshed = ok(
            &router,
            row,
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": fixture.user_pool_id,
                "ClientId": fixture.client_id,
                "AuthFlow": "REFRESH_TOKEN_AUTH",
                "AuthParameters": {
                    "REFRESH_TOKEN": refresh_token,
                },
            }),
        )
        .await["AuthenticationResult"]
            .clone();
        let granted = ok(
            &router,
            row,
            "GetClientToken",
            &json!({
                "ClientId": fixture.m2m_client_id,
                "Secret": CLIENT_SECRET,
                "Scopes": [SCOPE],
            }),
        )
        .await["ClientAuthenticationResult"]
            .clone();

        let minted = [
            ("the sign-in's identity token", member(case, &signed_in, "IdToken")),
            ("the sign-in's access token", member(case, &signed_in, "AccessToken")),
            ("the refreshed identity token", member(case, &refreshed, "IdToken")),
            ("the refreshed access token", member(case, &refreshed, "AccessToken")),
            (
                "the client-credentials access token",
                member(case, &granted, "AccessToken"),
            ),
        ];
        for (path, token) in &minted {
            let announced = member(case, &claims(case, token), "iss");
            assert_eq!(
                announced, expected,
                "case {case:?} / {path}: iss must be the URL the pool publishes its documents \
                 under, {expected:?}, got {announced:?}"
            );
            // The same string resolves to the pool that minted the token, which is what a
            // client keying a `Logins` map with the issuer it read relies on.
            assert!(
                state::is_pool_issuer(row.region, &fixture.user_pool_id, &announced),
                "case {case:?} / {path}: the issuer {announced:?} must resolve to the pool \
                 that minted it"
            );
        }
    }
}

/// A value that is NOT this pool's issuer does not resolve to it: the documented host of
/// another Region, another service's endpoint host in the pool's own Region, and the pool's
/// own host with another pool's id as its path.
///
/// Stated beside the positive rows so the agreement above cannot be met by a reading that
/// accepts everything.
#[tokio::test]
async fn a_host_that_is_not_the_pools_issuer_resolves_to_no_pool() {
    let row = &ROWS[0];
    let (router, _engine) = router_and_engine();
    let fixture = fixture(&router, row, 100).await;
    let pool = &fixture.user_pool_id;

    let foreign: &[(&str, String)] = &[
        (
            "the documented issuer host of another Region",
            format!("https://cognito-idp.me-south-1.amazonaws.com/{pool}"),
        ),
        (
            "another service's endpoint host in the pool's own Region",
            format!("https://s3.{}.amazonaws.com/{pool}", row.region),
        ),
        (
            "the pool's own issuer host with another pool's id",
            format!("https://{}/{}_000000000", row.issuer_host, row.region),
        ),
        (
            "the pool's id deeper in the path",
            format!("https://{}/tenants/{pool}", row.issuer_host),
        ),
    ];
    for (spelling, issuer) in foreign {
        assert!(
            !state::is_pool_issuer(row.region, pool, issuer),
            "case {spelling:?} ({issuer:?}): must resolve to no pool of this Region"
        );
    }
}
