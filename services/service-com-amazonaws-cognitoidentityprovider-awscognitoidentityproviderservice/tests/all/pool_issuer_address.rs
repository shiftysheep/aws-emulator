// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ISSUER a user pool's tokens name, and the address this
//! emulator serves the documents under it at.
//!
//! The rule, one level above the recorded case (a pool whose tokens named a host that
//! publishes no OpenID Connect document at all):
//!
//! > A pool's token issuer is the URL it SERVES its OpenID Connect documents under — the
//! > discovery document and the key set it locates — because that is the URL a verifier
//! > dereferences after reading `iss` off a token: the endpoint the create reached for a
//! > client that resolves nothing else, and the documented PROVIDER NAME
//! > `https://cognito-idp.<region>.<dns-suffix>/<UserPoolId>` (with the `issuer-` label in
//! > front of the endpoint prefix for the `UPDATED` issuer type) for one that resolves AWS's
//! > own hostnames. That one string is the `iss` claim of every token the pool mints,
//! > whatever endpoint each LATER caller reaches. The discovery document itself states as its
//! > `issuer` the base it was FETCHED under, and the pool answers for the provider-name
//! > spelling too, so a verifier holding a token's `iss`, one bootstrapped from the document
//! > and one configured from AWS's documentation all resolve the same pool.
//!
//! The issuer itself is token content, which this service's model does not describe:
//! `IssuerConfigurationType.Type`
//! (`smithy_query(query="shape",shape="IssuerConfigurationType")`) is the only place the
//! model states an issuer, and it states the two forms AWS documents — "Original issuers
//! have the format of `https://cognito-idp.[region].amazonaws.com/[userPoolId]`" and
//! "updated issuers have the format of
//! `https://issuer-cognito-idp.[region].amazonaws.com/[userPoolId]`, where region is the
//! primary Amazon Web Services Region of your user pool". That same string is what
//! `CognitoIdentityProvider$ProviderName` carries in Amazon Cognito Identity ("The provider
//! name for an Amazon Cognito user pool. For example:
//! cognito-idp.us-east-1.amazonaws.com/us-east-1_123456789") and what
//! `AWS::Cognito::UserPool`'s `ProviderName`/`ProviderURL` return, so a pool answers for that
//! spelling of its issuer as well as for the one its tokens announce.
//!
//! The rows span what the rule generalises over: the endpoint the creating request was
//! addressed at (an IPv4 loopback literal with a port, a loopback NAME on another port, a
//! bracketed IPv6 literal, this service's own published regional host, and a request naming
//! no host at all), the Region the pool lives in, and the issuer configuration it holds
//! (none, `ORIGINAL`, `UPDATED`). The recorded case is ONE row.
//!
//! What each row asserts is the whole round trip the issuer exists for: both signed tokens
//! name the base the pool's documents are served under as their `iss`, the discovery document
//! served for the pool names the base it was fetched under and locates the key set on an
//! address this emulator answers on, and the key set fetched from that locator holds the key
//! the token's `kid` names. Every fetch is addressed at the authority the published locator
//! itself names and carries no credential, exactly as a relying party's would.
//!
//! `token_issuer_endpoint` holds the rest of the same member's rule: one pool announces ONE
//! issuer however each LATER caller addresses this emulator, and
//! `pool_issuer_is_reachable_when_served` the half of this one about the address the
//! documents are served at when this emulator IS served on a port. The parts of the fixture
//! that are not about the endpoint a request reached — the wire prefix, the credential
//! scope, the anonymous fetch and the JOSE reading — are `pub(crate)` here and shared with
//! those suites, so the sign-in fixture is written once.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The local name of this service's Smithy shape, which is the `X-Amz-Target` prefix a
/// client writes.
pub(crate) const TARGET_PREFIX: &str = "AWSCognitoIdentityProviderService";

/// This service's SigV4 signing name, the 4th field of a credential scope.
pub(crate) const SIGNING_NAME: &str = "cognito-idp";

/// A password satisfying a default pool's password policy, written for this suite.
pub(crate) const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The user every row signs in.
pub(crate) const USERNAME: &str = "heron";

/// The two members of `AuthenticationResult` that carry a SIGNED token, both of which
/// announce the minting pool's issuer.
pub(crate) const TOKEN_MEMBERS: [&str; 2] = ["IdToken", "AccessToken"];

/// The path under a pool's published base its OpenID Connect discovery document is served
/// at, and the path under it its key set is: the two well-known locations every OIDC relying
/// party reads (RFC 8414 §3, and the Amazon Cognito Developer Guide's "Verifying a JSON web
/// token").
pub(crate) const OPENID_CONFIGURATION: &str = "/.well-known/openid-configuration";
pub(crate) const JWKS: &str = "/.well-known/jwks.json";

/// One row: the endpoint the creating request is addressed at, the Region it is signed for,
/// the issuer type it configures, and the authority the pool's documents are therefore
/// served at.
struct Row {
    case: &'static str,
    /// The `Host` the creating request carries — `None` for a request naming no host.
    host: Option<&'static str>,
    region: &'static str,
    /// The `IssuerConfiguration.Type` the create asks for, or `None` for a pool that
    /// configures none.
    issuer_type: Option<&'static str>,
    /// Whether the creating client resolves nothing but the endpoint it reached, which is
    /// then the authority the pool's documents are served at.
    reaches_only_the_emulator: bool,
    /// The authority the pool's published documents must be served at for such a client:
    /// the endpoint it reached, as it reached it. Empty for a row whose client resolves
    /// AWS's own hostnames, which is given the documented host.
    announced_authority: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded case: a client configured with the emulator's loopback \
                   endpoint",
            host: Some("127.0.0.1:45923"),
            region: "us-west-2",
            issuer_type: None,
            reaches_only_the_emulator: true,
            announced_authority: "127.0.0.1:45923",
        },
        Row {
            case: "the same endpoint named by its loopback NAME on another port",
            host: Some("localhost:9297"),
            region: "eu-west-1",
            issuer_type: Some("ORIGINAL"),
            reaches_only_the_emulator: true,
            announced_authority: "localhost:9297",
        },
        Row {
            case: "the same endpoint named by a bracketed IPv6 literal",
            host: Some("[::1]:9297"),
            region: "ap-southeast-2",
            issuer_type: Some("UPDATED"),
            reaches_only_the_emulator: true,
            announced_authority: "[::1]:9297",
        },
        Row {
            case: "a client that resolves AWS's own hosts: this service's regional endpoint",
            host: Some("cognito-idp.us-east-1.amazonaws.com"),
            region: "us-east-1",
            issuer_type: None,
            reaches_only_the_emulator: false,
            announced_authority: "",
        },
        Row {
            case: "a client that resolves AWS's own hosts, with the updated issuer in \
                   another Region",
            host: Some("cognito-idp.eu-north-1.amazonaws.com"),
            region: "eu-north-1",
            issuer_type: Some("UPDATED"),
            reaches_only_the_emulator: false,
            announced_authority: "",
        },
        Row {
            case: "a request naming no host at all, which addresses no endpoint to publish",
            host: None,
            region: "us-east-2",
            issuer_type: None,
            reaches_only_the_emulator: false,
            announced_authority: "",
        },
    ]
}

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    // Signature verification belongs to the emulator, not to this check.
    router.set_request_authentication(false);
    router
}

/// A credential scope naming this service in `region`, which is what routes a call here
/// whatever host it addressed — and what decides the Region a created pool lives in.
pub(crate) fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{SIGNING_NAME}/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// Call `operation` on the endpoint `host` addresses, signed for `region`, requiring
/// success, and answer its response body.
async fn ok(
    router: &MultiServiceRouter,
    row: &Row,
    operation: &str,
    body: &Value,
) -> Value {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization(row.region));
    if let Some(host) = row.host {
        request = request.header("host", host);
    }
    let response = router
        .dispatch(
            request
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

/// An ANONYMOUS GET of the URL `url`, addressed at the authority the URL itself names —
/// which is what a relying party holding a token does with the locators it reads.
///
/// Answers the status and the body, which must be JSON for a document this emulator serves.
pub(crate) async fn fetch(router: &MultiServiceRouter, case: &str, url: &str) -> (u16, Value) {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: {url:?} must be an https URL"));
    let (authority, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let response = router
        .dispatch(
            http::Request::builder()
                .method("GET")
                .uri(path)
                .header("host", authority)
                .body(Bytes::new())
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let body = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: {url} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, body)
}

/// A base64url segment's JSON, with the padding RFC 7515 §2 strips restored.
fn segment_json(case: &str, segment: &str) -> Value {
    let mut standard = segment.replace('-', "+").replace('_', "/");
    while !standard.len().is_multiple_of(4) {
        standard.push('=');
    }
    let bytes = aws_smithy_types::base64::decode(&standard)
        .unwrap_or_else(|error| panic!("case {case:?}: {segment:?} must be base64url ({error})"));
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: {segment:?} must carry JSON ({error})"))
}

/// The JOSE header and the claim set of the compact JWS `token`.
pub(crate) fn header_and_claims(case: &str, token: &str) -> (Value, Value) {
    let mut segments = token.split('.');
    let header = segments
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: a token is a compact JWS"));
    let claims = segments
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: a token carries a claims segment"));
    (
        segment_json(case, header),
        segment_json(case, claims),
    )
}

/// The string member `name` of `document`.
pub(crate) fn member(case: &str, document: &Value, name: &str) -> String {
    document[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} in {document}"))
        .to_string()
}

/// The issuer form AWS DOCUMENTS for a pool of `region` with the issuer type `issuer_type`,
/// which is that pool's provider name as an `https` URL.
///
/// The two forms are the ones `IssuerConfigurationType.Type` states
/// (`smithy_query(query="shape",shape="IssuerConfigurationType")`): the original
/// `https://cognito-idp.[region].amazonaws.com/[userPoolId]`, and the updated
/// `https://issuer-cognito-idp.[region].amazonaws.com/[userPoolId]`.
pub(crate) fn documented_issuer(
    region: &str,
    issuer_type: Option<&str>,
    pool_id: &str,
) -> String {
    let host_prefix = if issuer_type == Some("UPDATED") {
        "issuer-cognito-idp"
    } else {
        "cognito-idp"
    };
    format!("https://{host_prefix}.{region}.amazonaws.com/{pool_id}")
}

/// Create a pool as `row` asks, with an app client and a `CONFIRMED` user, and answer the
/// pool id and the tokens of one admin sign-in.
async fn signed_in(router: &MultiServiceRouter, row: &Row, index: usize) -> (String, Value) {
    let mut create = json!({ "PoolName": format!("issuer-address-pool-{index}") });
    if let Some(issuer_type) = row.issuer_type {
        create["IssuerConfiguration"] = json!({ "Type": issuer_type });
    }
    let user_pool_id = member(
        row.case,
        &ok(router, row, "CreateUserPool", &create).await["UserPool"],
        "Id",
    );
    let client_id = member(
        row.case,
        &ok(
            router,
            row,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": "issuer-address-client",
                "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
            }),
        )
        .await["UserPoolClient"],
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
    let authenticated = ok(
        router,
        row,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    (
        user_pool_id,
        authenticated["AuthenticationResult"].clone(),
    )
}

/// Every token a pool mints names the base its documents are served under as its issuer, and
/// those documents are served on the endpoint the pool was created through.
#[tokio::test]
async fn a_pool_mints_its_published_issuer_as_iss_and_serves_its_documents_where_it_was_created()
{
    let router = router();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let (user_pool_id, result) = signed_in(&router, row, index).await;

        // The documents under the issuer are served where a client of this emulator can
        // fetch them: the endpoint the create reached for a client that resolves nothing
        // else, and the documented host for one that resolves AWS's own.
        let served_base = match row.reaches_only_the_emulator {
            true => format!("https://{}/{user_pool_id}", row.announced_authority),
            false => documented_issuer(row.region, row.issuer_type, &user_pool_id),
        };
        // Which is the issuer every token of the pool names.
        let expected = served_base.clone();

        // Both signed tokens of one sign-in name that issuer.
        let mut key_ids = Vec::new();
        for token_member in TOKEN_MEMBERS {
            let token = result[token_member]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a sign-in returns {token_member}"));
            let (header, claims) = header_and_claims(case, token);
            let announced = member(case, &claims, "iss");
            assert_eq!(
                announced, expected,
                "case {case:?}: {token_member} must name iss {expected:?}, got {announced:?}"
            );
            key_ids.push(member(case, &header, "kid"));
        }

        // The discovery document, fetched where the pool publishes it, states the base it
        // was fetched under as its issuer and locates the key set there.
        let discovery_url = format!("{served_base}{OPENID_CONFIGURATION}");
        let (status, document) = fetch(&router, case, &discovery_url).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {discovery_url} must be served by this emulator, got {status} \
             with {document}"
        );
        let stated = member(case, &document, "issuer");
        assert_eq!(
            stated, served_base,
            "case {case:?}: the discovery document must state the base it was fetched under \
             ({served_base:?}) as its issuer, got {stated:?}"
        );
        let jwks_uri = member(case, &document, "jwks_uri");
        assert_eq!(
            jwks_uri,
            format!("{served_base}{JWKS}"),
            "case {case:?}: the discovery document must locate the key set where the pool's \
             documents are served, got {jwks_uri:?}"
        );

        // The key set, fetched from the locator the document published, holds the key each
        // token's `kid` names — so a verifier that bootstraps from the document can check
        // the token.
        let (status, key_set) = fetch(&router, case, &jwks_uri).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {jwks_uri} must be served by this emulator, got {status} with \
             {key_set}"
        );
        let published: Vec<String> = key_set["keys"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: a key set holds a keys array, got {key_set}"))
            .iter()
            .map(|key| member(case, key, "kid"))
            .collect();
        for key_id in &key_ids {
            assert!(
                published.contains(key_id),
                "case {case:?}: the key set at {jwks_uri} must hold the key {key_id:?} a \
                 token names, got {published:?}"
            );
        }
    }
}

/// A pool created through this emulator's own endpoint mints THAT endpoint as the `iss` of
/// its tokens — the base its documents are served under, so the key set a verifier following
/// the claim asks for is answered — while its PROVIDER NAME still resolves this one pool for
/// a verifier configured from AWS's own documentation.
///
/// The assertion the recorded case needs, stated on its own so a failure says WHICH part of
/// the issuer is wrong: the scheme, the authority being the endpoint the create reached, the
/// whole path being the pool's id, and the key set being served under it.
#[tokio::test]
async fn a_locally_created_pool_mints_the_endpoint_it_was_created_through_as_iss() {
    let router = router();

    for (index, row) in rows()
        .iter()
        .enumerate()
        .filter(|(_, row)| row.reaches_only_the_emulator)
    {
        let case = row.case;
        let reached = row.host.expect("a row reaching only the emulator names a host");
        let (user_pool_id, result) = signed_in(&router, row, 100 + index).await;
        let token = result["IdToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a sign-in returns an IdToken"));
        let (_, claims) = header_and_claims(case, token);
        let announced = member(case, &claims, "iss");

        let rest = announced
            .strip_prefix("https://")
            .unwrap_or_else(|| panic!("case {case:?}: expected an https issuer, got {announced:?}"));
        let (authority, path) = rest
            .split_once('/')
            .unwrap_or_else(|| panic!("case {case:?}: expected a path, got {announced:?}"));
        assert_eq!(
            announced,
            format!("https://{reached}/{user_pool_id}"),
            "case {case:?}: the issuer must be the base the pool's documents are served \
             under, got {announced:?}"
        );
        assert_eq!(
            authority, reached,
            "case {case:?}: the issuer's authority must be the endpoint the create reached, \
             got {announced:?}"
        );
        assert_eq!(
            path, user_pool_id,
            "case {case:?}: the issuer's whole path must be the pool's id, got {announced:?}"
        );

        // The claim leads a verifier to this pool's key set, and the pool's PROVIDER NAME —
        // the spelling `CognitoIdentityProvider$ProviderName` carries — still names this one
        // pool, so a client keying a `Logins` map by it reaches the same pool.
        assert!(
            cognito_idp::state::is_pool_issuer(row.region, &user_pool_id, &announced),
            "case {case:?}: the issuer {announced:?} must still name this pool"
        );
        let provider_name = documented_issuer(row.region, row.issuer_type, &user_pool_id);
        assert!(
            cognito_idp::state::is_pool_issuer(row.region, &user_pool_id, &provider_name),
            "case {case:?}: the provider name {provider_name:?} must still name this pool"
        );
        let (status, key_set) = fetch(&router, case, &format!("{announced}{JWKS}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the key set must be served at {announced}{JWKS}, got {status} with \
             {key_set}"
        );
    }
}
