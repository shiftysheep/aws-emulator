// SPDX-License-Identifier: CC0-1.0

//! The WIRE FIELDS of a pool's hosted OAuth2 answers AT THE ADDRESS the pool's discovery
//! document publishes them at, driven through the router as a client that bootstrapped from
//! that document drives them.
//!
//! The rules under test, each one level above the case it was reported for:
//!
//! > 1. Every JSON answer of a pool's hosted token endpoint — the grants it serves and the
//! >    refusals it gives alike — is typed `Content-Type: application/json;charset=UTF-8`, at
//! >    EVERY address that endpoint is published and served at, so a client that selects its
//! >    parser from the response media type can read what it was handed. The value is fixed
//! >    text: nothing in it comes from the request, the pool or the run.
//! > 2. Every refusal of the hosted user-info endpoint carries the bearer challenge of RFC
//! >    6750 §3 — `WWW-Authenticate: Bearer realm=<the refusing pool's issuer>,
//! >    error=<ERROR>` — with the error token spelled in upper case and naming the same class
//! >    as the `error` of the body beside it, so a client learns why it was refused and
//! >    whether refreshing its credential recovers. The realm is the issuer of the pool whose
//! >    authorization server refused the request, and a request that resolves no pool of this
//! >    emulator names no protection space, so its challenge states the scheme and the error
//! >    alone.
//!
//! `crate::hosted_oauth2_answer_wire_form` holds both rules at the addresses that NAME the
//! pool — the domain-prefixed path and the pool's own hosted domain as the `Host` — where
//! rule 2's realm is always nameable. What this suite adds is the ADDRESS dimension those
//! rows do not reach: the endpoint's OWN path, which is what the pool's discovery document
//! names a client that follows it (`UserPool::hosted_ui_base`, whose locators lead back to
//! the endpoint this emulator is reached at, since a name under the pool's AWS hosted domain
//! is not an address this emulator answers at). One row under the domain-prefixed path stands
//! beside them as the contrast that shows which half of rule 2's challenge the address
//! decides. None of these endpoints is a modelled operation: the answers are the OAuth2 wire
//! (RFC 6749 §5.2, RFC 6750 §3) and recorded behaviour, while the control plane that
//! configures them is modelled
//! (`smithy_query(query="operation",operation="CreateUserPoolDomain")`).
//!
//! The wire harness — the router, the modelled call, the request sender and the answer it
//! reads — is `crate::hosted_sign_in_form_token`'s `pub(crate)` one, which the browser-facing
//! suites of the same hosted server already drive, rather than a second copy of it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_sign_in_form_token::{
    ok, post_form, router, send, Answered, GOOD_PASSWORD, LOCAL_HOST, USERNAME,
};

/// The media type every JSON answer of these endpoints is typed with — RULE 1, written out in
/// full so the assertion states the whole value rather than re-deriving it the way the code
/// under test does.
const JSON_MEDIA_TYPE: &str = "application/json;charset=UTF-8";

/// The one string member `member` of `document`, or a panic naming the case.
fn member(case: &str, document: &Value, member: &str) -> String {
    document[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the member {member}, got {document}"))
        .to_string()
}

/// A pool with a hosted domain, an app client that refreshes, a signed-in user, and the
/// addresses the pool's own discovery document publishes its hosted endpoints at.
struct Published {
    user_pool_id: String,
    client_id: String,
    refresh_token: String,
    access_token: String,
    /// The PATH of the published `token_endpoint`, as a client that followed the document
    /// requests it.
    token_path: String,
    /// The PATH of the published `userinfo_endpoint`.
    user_info_path: String,
    /// The domain the pool's authorization server is reached under, which names the pool in
    /// the path form this emulator also serves.
    domain: String,
}

/// Create the pool and read the addresses out of its published discovery document.
async fn published(router: &MultiServiceRouter, name: &str) -> Published {
    let user_pool_id = member(
        name,
        &ok(router, "CreateUserPool", &json!({ "PoolName": name })).await["UserPool"],
        "Id",
    );
    let client_id = member(
        name,
        &ok(
            router,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": format!("{name}-client"),
                "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            }),
        )
        .await["UserPoolClient"],
        "ClientId",
    );
    let domain = format!("{name}-domain");
    ok(
        router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
    )
    .await;
    ok(
        router,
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
    .await["AuthenticationResult"]
        .clone();

    // The document a relying party bootstraps from, fetched the way it fetches it:
    // anonymously, under the pool's own token issuer.
    let document = send(
        router,
        "GET",
        &format!("/{user_pool_id}/.well-known/openid-configuration"),
        &[],
        "",
    )
    .await;
    assert_eq!(
        document.status,
        200,
        "the pool's discovery document must be served, got {} with {}",
        document.status,
        document.json()
    );
    let path_of = |locator: &str| {
        let published = member(name, &document.json(), locator);
        published
            .split_once(LOCAL_HOST)
            .map(|(_, path)| path.to_string())
            .unwrap_or_else(|| {
                panic!("the document must publish {locator} on this emulator, got {published:?}")
            })
    };
    Published {
        token_path: path_of("token_endpoint"),
        user_info_path: path_of("userinfo_endpoint"),
        client_id,
        refresh_token: member(name, &signed_in, "RefreshToken"),
        access_token: member(name, &signed_in, "AccessToken"),
        user_pool_id,
        domain,
    }
}

/// One row of [`the_published_token_endpoint_types_every_answer_it_gives`]: the case, the
/// form fields the request carries, and the status it is answered with.
type TokenRow<'r> = (&'r str, Vec<(&'r str, &'r str)>, u16);

/// One row of [`the_published_user_info_endpoint_challenges_every_refusal`]: the case, the
/// path it is made at, the `Authorization` header it carries, the status and `error` code it
/// is answered with, and the realm its challenge names (`None` where it names none).
type UserInfoRow<'r> = (
    &'r str,
    &'r str,
    Option<&'r str>,
    u16,
    &'r str,
    Option<&'r str>,
);

/// Assert that `answered` carries the media type every JSON answer of these endpoints states.
fn assert_typed_json(case: &str, path: &str, answered: &Answered) {
    let typed = answered.header("content-type");
    assert_eq!(
        typed.as_deref(),
        Some(JSON_MEDIA_TYPE),
        "case {case:?} at {path:?}: expected the answer typed {JSON_MEDIA_TYPE:?}, got {typed:?} \
         with {answered:?}"
    );
    assert!(
        answered.json().is_object(),
        "case {case:?} at {path:?}: the typed answer must be the JSON document it says it is, \
         got {}",
        answered.json()
    );
}

/// RULE 1: every answer the published token endpoint gives — the refresh grant it serves and
/// each refusal it words — is a JSON document typed `application/json;charset=UTF-8`.
#[tokio::test]
async fn the_published_token_endpoint_types_every_answer_it_gives() {
    let router = router();
    let hosted = published(&router, "published-token").await;

    // The rows differ along WHAT the endpoint answered: the grant it serves, and one refusal
    // of each class a refresh exchange can earn.
    let unknown_client = format!("{}xyz", hosted.client_id);
    let rows: Vec<TokenRow<'_>> = vec![
        (
            "the refresh grant this app client is served",
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", hosted.client_id.as_str()),
                ("refresh_token", hosted.refresh_token.as_str()),
            ],
            200,
        ),
        (
            "a refresh token this authorization server never issued",
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", hosted.client_id.as_str()),
                ("refresh_token", "not-a-token-this-server-issued"),
            ],
            400,
        ),
        (
            "a refresh grant stating no refresh token at all",
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", hosted.client_id.as_str()),
            ],
            400,
        ),
        (
            "an app client this pool does not hold",
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", unknown_client.as_str()),
                ("refresh_token", hosted.refresh_token.as_str()),
            ],
            400,
        ),
    ];

    for (case, fields, status) in rows {
        let answered = post_form(&router, &hosted.token_path, &fields).await;
        assert_eq!(
            answered.status, status,
            "case {case:?} at {:?}: expected {status}, got {} with {}",
            hosted.token_path,
            answered.status,
            answered.json()
        );
        assert_typed_json(case, &hosted.token_path, &answered);
    }
}

/// RULE 2: every refusal of the published user-info endpoint carries the bearer challenge of
/// the scheme it authenticates its caller under, naming the error class — and the refusing
/// pool's issuer as the realm wherever the request names that pool.
#[tokio::test]
async fn the_published_user_info_endpoint_challenges_every_refusal() {
    let router = router();
    let hosted = published(&router, "published-user-info").await;
    let realm = format!("https://{LOCAL_HOST}/{}", hosted.user_pool_id);

    // The rows differ along WHICH requirement the presented credential failed, and along the
    // ADDRESS the request was made at: the endpoint's own path, which the pool's document
    // publishes and which names no pool of its own, and — as the contrast — the
    // domain-prefixed path, which does. A request that resolves no pool names no protection
    // space, so its challenge states the scheme and the error alone.
    let domain_path = format!("/{}/oauth2/userInfo", hosted.domain);
    let rows: Vec<UserInfoRow<'_>> = vec![
        (
            "a bearer value that is no token of this server's form",
            hosted.user_info_path.as_str(),
            Some("Bearer not-a-jwt"),
            401,
            "invalid_token",
            None,
        ),
        (
            "a request presenting no credential at all",
            hosted.user_info_path.as_str(),
            None,
            400,
            "invalid_request",
            None,
        ),
        (
            "the same malformed value under the domain that names the pool",
            domain_path.as_str(),
            Some("Bearer not-a-jwt"),
            401,
            "invalid_token",
            Some(realm.as_str()),
        ),
    ];

    for (case, path, credential, status, code, named_realm) in rows {
        let headers: Vec<(&str, &str)> = credential
            .map(|value| vec![("authorization", value)])
            .unwrap_or_default();
        let answered = send(&router, "GET", path, &headers, "").await;
        assert_eq!(
            (
                answered.status,
                answered.json()["error"].as_str().map(str::to_string)
            ),
            (status, Some(code.to_string())),
            "case {case:?} at {path:?}: expected ({status}, {code:?}), got {} with {}",
            answered.status,
            answered.json()
        );
        // The challenge names the scheme and the error class in upper case, plus the realm
        // wherever the request resolved the pool whose server refused it.
        let expected = match named_realm {
            Some(realm) => format!("Bearer realm={realm}, error={}", code.to_ascii_uppercase()),
            None => format!("Bearer error={}", code.to_ascii_uppercase()),
        };
        let challenge = answered.header("www-authenticate");
        assert_eq!(
            challenge.as_deref(),
            Some(expected.as_str()),
            "case {case:?} at {path:?}: expected the challenge {expected:?}, got {challenge:?} \
             with {answered:?}"
        );
        // Every refusal is typed like every other JSON answer of these endpoints (RULE 1).
        assert_typed_json(case, path, &answered);
    }

    // The control, so the refusals above are not met by an endpoint that refuses everything:
    // the access token of this pool's own sign-in reads the user's claims at the published
    // address, and that answer carries no challenge at all.
    let served = send(
        &router,
        "GET",
        &hosted.user_info_path,
        &[("authorization", &format!("Bearer {}", hosted.access_token))],
        "",
    )
    .await;
    assert_eq!(
        (served.status, served.header("www-authenticate")),
        (200, None),
        "an accepted access token reads the claims with no challenge, got {} with {}",
        served.status,
        served.json()
    );
    assert_eq!(
        served.json()["username"].as_str(),
        Some(USERNAME),
        "the claims must name the user the token was issued for, got {}",
        served.json()
    );
}
