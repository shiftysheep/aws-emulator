// SPDX-License-Identifier: CC0-1.0

//! The `iss` a `COGNITO_USER_POOLS` authorizer publishes to the integration, and whether a
//! relying party can dereference it.
//!
//! The rule the rows assert, one level above the recorded case (a deployed stage that handed
//! the integration `claims.iss = https://cognito-idp.<region>.amazonaws.com/<poolId>`, a host
//! this emulator does not answer on):
//!
//! > A user pool's token issuer is the address of THIS emulator the pool is published on with
//! > the pool's id as the whole path, because an issuer is the base a relying party
//! > dereferences `/.well-known/openid-configuration` and the key set that document locates
//! > under — so a value this emulator publishes as an issuer has to be an authority it answers
//! > on. The gate in front of a `COGNITO_USER_POOLS`-authorized method publishes the claim set
//! > of the token it accepted verbatim, so `$context.authorizer.claims.iss` is that same value,
//! > byte for byte, and the integration can read the provider metadata and the key set under it
//! > and verify the token the request carried. The same gate answers a presentation it cannot
//! > accept — nothing at the identity source, a value that is no token — with `401`
//! > `{"message":"Unauthorized"}` before the integration, so a claim reaches the integration
//! > only when a pool the authorizer names signed the token.
//!
//! Neither the claim set nor the two well-known documents are modelled shapes: `Authorizer`
//! states only which pools a gate accepts and where it reads the token from
//! (`smithy_query(query="operation",operation="CreateAuthorizer")`: `providerARNs`, "a list of
//! the Amazon Cognito user pool ARNs for the COGNITO_USER_POOLS authorizer", and
//! `identitySource`), and `IssuerConfigurationType.Type`
//! (`smithy_query(query="shape",shape="IssuerConfigurationType")`) is the only place the
//! user-pool model states an issuer at all — "Original issuers have the format of
//! `https://cognito-idp.[region].amazonaws.com/[userPoolId]`", the host AWS itself serves those
//! documents on. What this emulator serves them on is the endpoint its own caller reached.
//!
//! The rows span what the rule generalises over: the endpoint of this emulator the pool was
//! created through (an IPv4 loopback literal with a port, the loopback NAME on another port, a
//! bracketed IPv6 literal with a port) and which signed token the request presents (the identity
//! token, the access token). The recorded case is ONE row.
//!
//! `stage_cognito_token_refusal_class` owns which refusal a token the gate does not accept
//! earns, `stage_cognito_gate_spares_its_backend` and
//! `stage_cognito_gate_absence_is_an_unmade_log_group` that a refused request leaves no run in
//! the backend function's own log group, and the user-pool crate's `pool_issuer_address` the
//! minting side of the same rule; this suite is the seam between them — what the gate hands on,
//! and whether it can be dereferenced. The fixture's shared parts (the two services on one
//! engine, the wire dispatch, the control-plane call and the JOSE reading) are that suite's
//! `pub(crate)` ones rather than a second copy here.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_cognito_token_refusal_class::{
    apigw, as_str, authorization, dispatch, emulator, parts_of, REGION, TOKEN_HEADER,
};

/// The stage each row's api is deployed to.
const STAGE: &str = "prod";

/// The permanent password each row's fixture user signs in with — a value written for this
/// test and used nowhere else. It satisfies a pool's default password policy.
const GOOD_PASSWORD: &str = "Str0ng-Passw0rd!";

/// The two well-known locations a relying party reads under an issuer: the provider metadata
/// (RFC 8414 §3) and the key set it locates (Amazon Cognito Developer Guide, "Verifying a JSON
/// web token").
const OPENID_CONFIGURATION: &str = "/.well-known/openid-configuration";
const JWKS: &str = "/.well-known/jwks.json";

/// The sentence the `UNAUTHORIZED` gateway response carries, which is what a request this
/// authorizer does not admit is answered with at `401`.
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The body the `MOCK` integration behind the gated resource answers: the two claims of the
/// accepted token this suite is about, read through the `$context` member path a mapping
/// template reads a published claim by.
const ISSUER_TEMPLATE: &str =
    "{\"iss\":\"$context.authorizer.claims.iss\",\"sub\":\"$context.authorizer.claims.sub\"}";

/// One deployment: the endpoint of this emulator the pool is created through, and which signed
/// token of the sign-in the request presents.
struct Row {
    case: &'static str,
    /// The `Host` every user-pool call of the row carries, which is the endpoint of this
    /// emulator the pool is published on.
    created_at: &'static str,
    /// The `AuthenticationResult` member the request presents at the authorizer's identity
    /// source.
    token_member: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded case: a pool created through this emulator's loopback endpoint",
        created_at: "127.0.0.1:45923",
        token_member: "IdToken",
    },
    Row {
        case: "the access token of the same deployment",
        created_at: "127.0.0.1:45923",
        token_member: "AccessToken",
    },
    Row {
        case: "a pool created at the loopback NAME on another port",
        created_at: "localhost:9297",
        token_member: "IdToken",
    },
    Row {
        case: "a pool created at a bracketed IPv6 loopback literal",
        created_at: "[::1]:8443",
        token_member: "AccessToken",
    },
];

/// One awsJson1_1 call to the user-pools service, addressed at `host`, which must succeed.
async fn cognito_at(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let target = format!("AWSCognitoIdentityProviderService.{operation}");
    let answer = dispatch(
        router,
        "POST",
        host,
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &target),
            ("authorization", &authorization("cognito-idp")),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: cognito-idp {operation} must answer 200, got {}",
        answer.summary()
    );
    answer.body
}

/// An ANONYMOUS GET of `url`, addressed at the authority the URL itself names — the request a
/// relying party makes for a locator it read — answered as its status and its JSON body.
async fn fetch(router: &MultiServiceRouter, case: &str, url: &str) -> (u16, Value) {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: {url:?} must be an https URL"));
    let (authority, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let answer = dispatch(router, "GET", authority, path, &[], Bytes::new()).await;
    (answer.status, answer.body)
}

/// What one row's user pool produced: its id, its ARN and the token the row presents.
struct Signed {
    pool_id: String,
    arn: String,
    token: String,
}

/// Create the row's pool through the endpoint it names, with one app client and one confirmed
/// user, and sign that user in.
async fn signed_in(router: &MultiServiceRouter, row: &Row, index: usize) -> Signed {
    let case = row.case;
    let username = "claims-user";
    let created = cognito_at(
        router,
        case,
        row.created_at,
        "CreateUserPool",
        &json!({ "PoolName": format!("claims-iss-pool-{index}") }),
    )
    .await;
    let pool_id = as_str("CreateUserPool", &created["UserPool"], "Id");
    let arn = as_str("CreateUserPool", &created["UserPool"], "Arn");
    let client = cognito_at(
        router,
        case,
        row.created_at,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": pool_id,
            "ClientName": format!("claims-iss-client-{index}"),
            // The flow the sign-in below uses, plus the refresh flow AWS requires beside any
            // other `ALLOW_` flow.
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = as_str("CreateUserPoolClient", &client["UserPoolClient"], "ClientId");
    cognito_at(
        router,
        case,
        row.created_at,
        "AdminCreateUser",
        &json!({ "UserPoolId": pool_id, "Username": username }),
    )
    .await;
    cognito_at(
        router,
        case,
        row.created_at,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": pool_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = cognito_at(
        router,
        case,
        row.created_at,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    Signed {
        pool_id,
        arn,
        token: as_str(
            "AdminInitiateAuth",
            &signed_in["AuthenticationResult"],
            row.token_member,
        ),
    }
}

/// One REST api whose single gated resource is authorized by a `COGNITO_USER_POOLS` authorizer
/// over `pool_arn` and answers the claims that authorizer published; the api's id is answered.
async fn gated_api(router: &MultiServiceRouter, case: &str, index: usize, pool_arn: &str) -> String {
    let api = apigw(
        router,
        case,
        "POST",
        "/restapis",
        Some(json!({ "name": format!("claims-iss-api-{index}") })),
        201,
    )
    .await;
    let api_id = as_str("CreateRestApi", &api, "id");
    let root = as_str("CreateRestApi", &api, "rootResourceId");
    let authorizer = apigw(
        router,
        case,
        "POST",
        &format!("/restapis/{api_id}/authorizers"),
        Some(json!({
            "name": "by-the-pool",
            "type": "COGNITO_USER_POOLS",
            "providerARNs": [pool_arn],
            "identitySource": format!("method.request.header.{TOKEN_HEADER}"),
        })),
        201,
    )
    .await;
    let authorizer_id = as_str("CreateAuthorizer", &authorizer, "id");
    let resource = apigw(
        router,
        case,
        "POST",
        &format!("/restapis/{api_id}/resources/{root}"),
        Some(json!({ "pathPart": "secure" })),
        201,
    )
    .await;
    let resource_id = as_str("CreateResource", &resource, "id");
    apigw(
        router,
        case,
        "PUT",
        &format!("/restapis/{api_id}/resources/{resource_id}/methods/GET"),
        Some(json!({
            "authorizationType": "COGNITO_USER_POOLS",
            "authorizerId": authorizer_id,
        })),
        201,
    )
    .await;
    apigw(
        router,
        case,
        "PUT",
        &format!("/restapis/{api_id}/resources/{resource_id}/methods/GET/integration"),
        Some(json!({ "type": "MOCK" })),
        201,
    )
    .await;
    apigw(
        router,
        case,
        "PUT",
        &format!("/restapis/{api_id}/resources/{resource_id}/methods/GET/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        router,
        case,
        "PUT",
        &format!("/restapis/{api_id}/resources/{resource_id}/methods/GET/integration/responses/200"),
        Some(json!({ "responseTemplates": { "application/json": ISSUER_TEMPLATE } })),
        201,
    )
    .await;
    apigw(
        router,
        case,
        "POST",
        &format!("/restapis/{api_id}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    api_id
}

/// The `iss` the gate hands the integration is the issuer the pool publishes — an authority
/// this emulator answers on — and the provider metadata and key set under that very value are
/// served here and verify the presented token.
#[tokio::test]
async fn the_iss_a_cognito_gate_publishes_is_an_issuer_this_emulator_serves() {
    let (router, _engine) = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let pool = signed_in(&router, row, index).await;
        // The issuer the pool publishes: the endpoint the create reached, with the pool's id as
        // the whole path.
        let expected = format!("https://{}/{}", row.created_at, pool.pool_id);

        // The minting side: the token itself names that issuer.
        let (_header, claims) = parts_of(&pool.token);
        let minted = as_str(row.token_member, &claims, "iss");
        assert_eq!(
            minted, expected,
            "case {case:?}: {} must name iss {expected:?}, got {minted:?}",
            row.token_member
        );

        // The gate publishes the claim set of the token it accepted, which the integration
        // answers with.
        let api_id = gated_api(&router, case, index, &pool.arn).await;
        let answer = dispatch(
            &router,
            "GET",
            &format!("{api_id}.execute-api.{REGION}.amazonaws.com"),
            &format!("/{STAGE}/secure"),
            &[(TOKEN_HEADER, pool.token.as_str())],
            Bytes::new(),
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the gate must admit the pool's own token, got {}",
            answer.summary()
        );
        let published = answer.member("iss");
        assert_eq!(
            published, expected,
            "case {case:?}: the integration must see claims.iss {expected:?}, got {}",
            answer.summary()
        );

        // What the published issuer is FOR: the authority it carries is one this emulator
        // answers on rather than an endpoint host of AWS's own...
        let authority = published
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or_else(|| panic!("case {case:?}: an issuer is an https URL, got {published:?}"))
            .to_string();
        assert!(
            !service_common::data_plane_addressing::addresses_an_aws_endpoint(&authority),
            "case {case:?}: the published issuer must not name an endpoint host of AWS's own, \
             got {published:?}"
        );

        // ...the provider metadata is served under it and states it as its own issuer...
        let discovery_url = format!("{published}{OPENID_CONFIGURATION}");
        let (status, document) = fetch(&router, case, &discovery_url).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GET {discovery_url} must be served by this emulator, got {status} \
             with {document}"
        );
        let stated = as_str("the discovery document", &document, "issuer");
        assert_eq!(
            stated, published,
            "case {case:?}: the document must state the base it was fetched under, got {document}"
        );

        // ...and the key set it locates verifies the very token the request presented.
        let jwks_uri = as_str("the discovery document", &document, "jwks_uri");
        assert_eq!(
            jwks_uri,
            format!("{published}{JWKS}"),
            "case {case:?}: the key set must sit under the published issuer, got {jwks_uri:?}"
        );
        let (status, key_set) = fetch(&router, case, &jwks_uri).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GET {jwks_uri} must be served by this emulator, got {status} with \
             {key_set}"
        );
        service_common::jwt::verify(&pool.token, &key_set).unwrap_or_else(|defect| {
            panic!(
                "case {case:?}: the {} the gate admitted must verify against the key set at \
                 {jwks_uri}, got {defect:?}",
                row.token_member
            )
        });

        // The other side of the same gate: a presentation it cannot accept is answered BEFORE
        // the integration, so the `iss` above reached it only because a pool the authorizer
        // names had signed the token. Nothing of either refusal carries a claim.
        let refusals: &[(&str, Option<&str>)] = &[
            ("no value at the authorizer's identity source", None),
            ("a value that is no token at all", Some("Bearer not-a-real-jwt.at.all")),
        ];
        for (presentation, presented) in refusals {
            let headers: Vec<(&str, &str)> = presented
                .map(|value| vec![(TOKEN_HEADER, value)])
                .unwrap_or_default();
            let refused = dispatch(
                &router,
                "GET",
                &format!("{api_id}.execute-api.{REGION}.amazonaws.com"),
                &format!("/{STAGE}/secure"),
                &headers,
                Bytes::new(),
            )
            .await;
            assert_eq!(
                (refused.status, refused.member("message")),
                (401, UNAUTHORIZED_MESSAGE.to_string()),
                "case {case:?} / {presentation}: expected 401 {UNAUTHORIZED_MESSAGE:?}, got {}",
                refused.summary()
            );
            assert!(
                refused.body.get("iss").is_none(),
                "case {case:?} / {presentation}: the integration must not have answered, got {}",
                refused.summary()
            );
        }
    }
}
