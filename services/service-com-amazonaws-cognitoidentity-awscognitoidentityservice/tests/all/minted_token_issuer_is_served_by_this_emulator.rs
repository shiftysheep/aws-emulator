// SPDX-License-Identifier: CC0-1.0

//! WHO a minted OpenID Connect token says issued it, against WHERE the mint was reached.
//!
//! RULE: the `iss` claim of every token an identity pool mints is the FIXED identity of the
//! federated provider that issued it — the issuer AWS documents for this service, whose whole
//! text is fixed and no part of which comes from the request, the pool, the Region or the
//! address the issuing request reached the endpoint at — and THIS emulator serves that issuer's
//! two documents, so the check a holder of the token makes completes: it reads `iss`, fetches
//! `<iss>/.well-known/openid-configuration`, reads the `jwks_uri` that document announces and
//! checks the signature against the key the token's `kid` names there (OpenID Connect Discovery
//! 1.0 §4, RFC 7515 §5.2).
//!
//! The provider half of the rule lives beside this one
//! (`crate::minted_token_issuer_is_not_the_serving_endpoint`): the NAME this service is known
//! by, which every consumer matches a token of it by, is the same fixed text — so a client that
//! correlates the token it holds against the `Provider` the Security Token Service reports for
//! the session sees ONE issuer for the federation.
//!
//! Why it matters: a relying party verifies such a token by checking `iss` against that one
//! documented issuer and resolving the discovery document under it. An issuer built from the
//! address the mint was dialled at matches nothing a relying party, a trust policy or a token
//! cache holds, disagrees with the provider the exchange reports, and makes the token
//! unportable — it encodes the caller's dial address.
//!
//! The rows differ along what the rule generalises over: the ADDRESS the issuing request is
//! sent to (a loopback endpoint with a port, an IPv6 literal endpoint, a name under the
//! loopback zone, this service's own regional endpoint host, and no address at all) and the
//! operation that mints the token (`GetOpenIdTokenForDeveloperIdentity`, `GetOpenIdToken` for
//! a federated login, `GetOpenIdToken` for a guest identity). What authenticated the identity
//! is the other thing the claim could wrongly be derived from; it does not move it.
//!
//! The harness is `vended_role_session`'s: this service and the Security Token Service on ONE
//! shared engine behind the same `MultiServiceRouter` the production router builds. The
//! document fetches are `published_issuer_documents`' anonymous GET. The fixture helpers — the
//! addresses, the mints and the call that states an address — are shared with the sibling
//! suite rather than written twice.

use serde_json::{json, Value};

use crate::developer_identity_tokens::jws_header_and_claims;
use crate::published_issuer_documents::get_document;
use crate::vended_role_session::{trust_policy, Emulator};

/// The Region every call below is signed for, and so the Region a pool's id is minted in.
pub(crate) const REGION: &str = "us-east-1";

/// The issuer AWS documents for an Amazon Cognito Identity OIDC token
/// (`crate::state::OIDC_TOKEN_ISSUER`), spelled out here as a literal so the wire-visible
/// value is pinned by the test rather than read back out of the code under test. It is the
/// provider name every consumer matches such a token by, and the issuer a mint that reached no
/// address of this emulator announces.
pub(crate) const DOCUMENTED_ISSUER: &str = "https://cognito-identity.amazonaws.com";

/// The path under an issuer its discovery document is published at (OpenID Connect Discovery
/// 1.0 §4, RFC 8414 §3).
const DISCOVERY_PATH: &str = "/.well-known/openid-configuration";

/// The pool's own `DeveloperProviderName`, which a developer-authenticated login is keyed by.
pub(crate) const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// A public login provider the fixture pool is fronted by.
pub(crate) const PUBLIC_PROVIDER: &str = "graph.facebook.com";

/// The session name every exchange of a token minted here asks for.
pub(crate) const SESSION_NAME: &str = "issuer-agreement";

/// Which operation a row mints with, and what it presents.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Mint {
    /// `GetOpenIdTokenForDeveloperIdentity` for a user the caller's own back end
    /// authenticated.
    Developer,
    /// `GetOpenIdToken` for an identity reached through a public provider's login.
    Federated,
    /// `GetOpenIdToken` for a guest identity, which presents no login at all.
    Guest,
}

/// One address a row's mint is reached at: the case, the authority the request states
/// (`None` for a request that addresses no host of its own) and the bare host of that
/// authority.
pub(crate) struct Address {
    pub(crate) case: &'static str,
    pub(crate) authority: Option<&'static str>,
    pub(crate) host: Option<&'static str>,
}

/// The addresses the mints below are reached at: the loopback forms a client on this machine
/// dials this process at, the service's own regional endpoint host, and no address at all.
///
/// Every one of them mints a token announcing the one documented issuer: that is the rule, and
/// these are the forms the address it could wrongly be derived from takes.
pub(crate) fn addresses() -> Vec<Address> {
    vec![
        Address {
            case: "a loopback endpoint with a port",
            authority: Some("127.0.0.1:9297"),
            host: Some("127.0.0.1"),
        },
        Address {
            case: "an IPv6 literal endpoint",
            authority: Some("[::1]:9297"),
            host: Some("::1"),
        },
        Address {
            case: "a name under the loopback zone",
            authority: Some("localhost.localdomain:9297"),
            host: Some("localhost.localdomain"),
        },
        Address {
            case: "this service's own regional endpoint host",
            authority: Some("cognito-identity.us-east-1.amazonaws.com"),
            host: Some("cognito-identity.us-east-1.amazonaws.com"),
        },
        Address {
            case: "no address at all",
            authority: None,
            host: None,
        },
    ]
}

/// One awsJson1_1 call to this service, SENT TO `authority` — the address the request states
/// in its target and its `Host`, which is the address the endpoint was reached at. A request
/// that states no authority carries neither.
///
/// Signed with the credential scope this service reads the caller and the Region from, as the
/// harness's own calls are: every operation driven here is served for a signed caller, and the
/// two the model marks anonymous are served for one too.
pub(crate) async fn call_at(
    emulator: &Emulator,
    authority: Option<&str>,
    operation: &str,
    body: &Value,
) -> Value {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(match authority {
            Some(authority) => format!("https://{authority}/"),
            None => "/".to_string(),
        })
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityService.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=EMULATORTESTKEY12345/20260101/{REGION}/cognito-identity/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0"
            ),
        );
    if let Some(authority) = authority {
        request = request.header("host", authority);
    }
    let request = request
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("the request builds");
    let (status, text) = emulator.dispatch(request).await;
    assert_eq!(
        status, 200,
        "{operation} addressed to {authority:?} expected HTTP 200, got {status} with {text}"
    );
    serde_json::from_str(&text).unwrap_or_else(|error| {
        panic!("{operation} answered a body that is not JSON ({error}): {text}")
    })
}

/// Mint one row's token at `authority`, and answer the identity it names with the token.
pub(crate) async fn minted(
    emulator: &Emulator,
    case: &str,
    authority: Option<&str>,
    pool_id: &str,
    mint: Mint,
    user: &str,
) -> (String, String) {
    let answered = match mint {
        Mint::Developer => {
            call_at(
                emulator,
                authority,
                "GetOpenIdTokenForDeveloperIdentity",
                &json!({
                    "IdentityPoolId": pool_id,
                    "Logins": {DEVELOPER_PROVIDER: user},
                }),
            )
            .await
        }
        Mint::Federated => {
            let logins = json!({PUBLIC_PROVIDER: format!("an-access-token-for-{user}")});
            let identity_id = call_at(
                emulator,
                authority,
                "GetId",
                &json!({"IdentityPoolId": pool_id, "Logins": &logins}),
            )
            .await["IdentityId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: GetId answers an IdentityId"))
                .to_string();
            call_at(
                emulator,
                authority,
                "GetOpenIdToken",
                &json!({"IdentityId": identity_id, "Logins": logins}),
            )
            .await
        }
        Mint::Guest => {
            let identity_id = call_at(
                emulator,
                authority,
                "GetId",
                &json!({"IdentityPoolId": pool_id}),
            )
            .await["IdentityId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: GetId answers an IdentityId"))
                .to_string();
            call_at(
                emulator,
                authority,
                "GetOpenIdToken",
                &json!({"IdentityId": identity_id}),
            )
            .await
        }
    };
    let identity_id = answered["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a mint answers an IdentityId: {answered}"))
        .to_string();
    let token = answered["Token"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a mint answers a Token: {answered}"))
        .to_string();
    (identity_id, token)
}

/// A pool that admits guests, accepts the public provider's logins and names a developer
/// provider, created at this emulator's own endpoint. Answers its `IdentityPoolId`.
pub(crate) async fn minting_pool(emulator: &Emulator, name: &str) -> String {
    call_at(
        emulator,
        Some("127.0.0.1:9297"),
        "CreateIdentityPool",
        &json!({
            "IdentityPoolName": name,
            "AllowUnauthenticatedIdentities": true,
            "DeveloperProviderName": DEVELOPER_PROVIDER,
            "SupportedLoginProviders": {PUBLIC_PROVIDER: "0123456789"},
        }),
    )
    .await["IdentityPoolId"]
        .as_str()
        .expect("CreateIdentityPool answers an IdentityPoolId")
        .to_string()
}

/// Dereference `issuer` the way a holder of `token` does — fetch the discovery document under
/// it, then the key set it locates — and assert the signature of that token verifies under the
/// key its own `kid` names.
async fn assert_issuer_verifies_the_token(
    emulator: &Emulator,
    case: &str,
    issuer: &str,
    token: &str,
) {
    let (status, discovery) =
        get_document(emulator, &format!("{issuer}{DISCOVERY_PATH}"), true).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the discovery document at {issuer}{DISCOVERY_PATH}, got \
         {status} with {discovery}"
    );
    assert_eq!(
        discovery["issuer"].as_str(),
        Some(issuer),
        "case {case:?}: the document states the issuer it was fetched under, got {discovery}"
    );
    let key_set_uri = discovery["jwks_uri"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the document locates a key set: {discovery}"))
        .to_string();
    let (status, key_set) = get_document(emulator, &key_set_uri, true).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the key set at {key_set_uri}, got {status} with {key_set}"
    );
    let verified = ::service_common::jwt::verify(token, &key_set).unwrap_or_else(|defect| {
        panic!("case {case:?}: the token does not verify against the published key set: {defect}")
    });
    assert_eq!(
        verified.claims.get("iss").and_then(Value::as_str),
        Some(issuer),
        "case {case:?}: the verified claims name the issuer, got {:?}",
        verified.claims
    );
    // A copy altered after the mint does not verify under the same key: the signature the
    // issuer published its key for is over these very claims.
    let segments: Vec<&str> = token.split('.').collect();
    let tampered = format!(
        "{}.{}.{}",
        segments[0],
        ::service_common::jwt::encode_base64url(
            json!({"iss": issuer, "sub": "rewritten"}).to_string().as_bytes()
        ),
        segments[2]
    );
    assert!(
        ::service_common::jwt::verify(&tampered, &key_set).is_err(),
        "case {case:?}: a token whose claims were rewritten must not verify under the published \
         key set"
    );
}

/// RULE: a minted token announces the documented issuer of this service, whatever address the
/// mint was reached at and whichever operation minted it — and that issuer's documents, served
/// by this emulator, verify the very token.
#[tokio::test]
async fn a_minted_tokens_issuer_is_served_here_and_verifies_it() {
    let emulator = Emulator::new();
    let pool_id = minting_pool(&emulator, "issuer-agreement").await;
    // The role the sibling suite's exchanges are made for is seeded from the same trust
    // policy; here it only has to exist, because what this suite asserts is the issuer.
    let _role_arn = emulator.seed_role("issuer-agreement", Some(trust_policy(&pool_id)));

    for (index, address) in addresses().into_iter().enumerate() {
        let Address {
            case,
            authority,
            host,
        } = address;
        for mint in [Mint::Developer, Mint::Federated, Mint::Guest] {
            let case = format!("{mint:?} minted at {case}");
            let (identity_id, token) = minted(
                &emulator,
                &case,
                authority,
                &pool_id,
                mint,
                &format!("user-{index}-{mint:?}"),
            )
            .await;

            // The form and the SIGNATURE of the token are asserted by the shared reading, so
            // the claims are read out of a token that verifies against the published key.
            let (_, claims) = jws_header_and_claims(&case, &token);
            let issuer = claims["iss"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a token names its issuer: {claims}"))
                .to_string();
            assert_eq!(
                issuer, DOCUMENTED_ISSUER,
                "case {case:?}: expected the documented issuer {DOCUMENTED_ISSUER:?}, got \
                 {issuer:?}"
            );
            if let Some(host) = host.filter(|host| !DOCUMENTED_ISSUER.contains(*host)) {
                assert!(
                    !issuer.contains(host),
                    "case {case:?}: no part of the address the mint was reached at belongs in \
                     the announced issuer, got {issuer:?} for {host:?}"
                );
            }

            // What the issuer is FOR: the documents under it lead the holder to the key that
            // signed this token, and a rewritten copy does not verify under it.
            assert_issuer_verifies_the_token(&emulator, &case, &issuer, &token).await;
            // The identity the token names is read back by the sibling suite's exchange; here
            // it is asserted as the subject the verified claims carry.
            assert_eq!(
                claims["sub"].as_str(),
                Some(identity_id.as_str()),
                "case {case:?}: expected the identity {identity_id:?} as the subject, got \
                 {claims}"
            );
        }
    }
}
