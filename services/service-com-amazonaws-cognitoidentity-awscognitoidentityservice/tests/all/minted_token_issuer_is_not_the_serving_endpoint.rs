// SPDX-License-Identifier: CC0-1.0

//! WHO a minted OpenID Connect token says issued it, against WHERE the mint was reached.
//!
//! RULE: the `iss` claim of every token an identity pool mints is the FEDERATED PROVIDER NAME
//! Amazon Cognito Identity is known by, as a bare issuer URL — fixed text, no part of which
//! comes from the address the issuing request reached the endpoint at — so it is the same
//! value in every environment and the token agrees with the `Provider` the Security Token
//! Service reports for the session that very token is exchanged for
//! (`AssumeRoleWithWebIdentityResponse$Provider`, which carries that name without its URL
//! scheme).
//!
//! Why it matters: a relying party verifies a Cognito token by matching its issuer against
//! that one provider name and then dereferencing the issuer to discover signing keys, and the
//! same name is the `Principal.Federated` of the role trust policy that accepts the token and
//! the prefix of the `:aud` / `:amr` condition keys that policy is written against. An issuer
//! built from whatever address the mint was dialled at matches none of them, and a client that
//! correlates the token it holds with the provider the exchange reported would see two
//! different issuers for one federation.
//!
//! The rows differ along what the rule generalises over: the ADDRESS the issuing request is
//! sent to (a loopback endpoint with a port, an IPv6 literal endpoint, a name under the
//! loopback zone, this service's own regional endpoint host, and no address at all) and the
//! operation that mints the token (`GetOpenIdTokenForDeveloperIdentity`, `GetOpenIdToken` for
//! a federated login, `GetOpenIdToken` for a guest identity). Where the token is minted and
//! what authenticated the identity are the two things the claim could wrongly be derived from;
//! neither moves it.
//!
//! The harness is `vended_role_session`'s: this service and the Security Token Service on ONE
//! shared engine behind the same `MultiServiceRouter` the production router builds, so the
//! provider the exchange reports is resolved by the service that reports it.

use serde_json::{json, Value};

use crate::developer_identity_tokens::jws_header_and_claims;
use crate::redeemed_token_methods::assume_role_with_web_identity;
use crate::vended_role_session::{element, trust_policy, Emulator};

/// The Region every call below is signed for, and so the Region the pool's id is minted in.
const REGION: &str = "us-east-1";

/// The issuer of an Amazon Cognito Identity OIDC token
/// (`crate::state::OIDC_TOKEN_ISSUER`), spelled out here as a literal so the wire-visible
/// value is pinned by the test rather than read back out of the code under test.
const DOCUMENTED_ISSUER: &str = "https://cognito-identity.amazonaws.com";

/// The pool's own `DeveloperProviderName`, which a developer-authenticated login is keyed by.
const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// A public login provider the fixture pool is fronted by.
const PUBLIC_PROVIDER: &str = "graph.facebook.com";

/// The session name every exchange below asks for.
const SESSION_NAME: &str = "issuer-agreement";

/// Which operation a row mints with, and what it presents.
#[derive(Clone, Copy, Debug)]
enum Mint {
    /// `GetOpenIdTokenForDeveloperIdentity` for a user the caller's own back end
    /// authenticated.
    Developer,
    /// `GetOpenIdToken` for an identity reached through a public provider's login.
    Federated,
    /// `GetOpenIdToken` for a guest identity, which presents no login at all.
    Guest,
}

/// One address a row's mint is reached at: the case, the authority the request states
/// (`None` for a request that addresses no host of its own), and the bare host of that
/// authority, which the claim must carry no trace of.
struct Address {
    case: &'static str,
    authority: Option<&'static str>,
    host: Option<&'static str>,
}

/// The addresses the mints below are reached at: the loopback forms a client on this machine
/// dials this process at, the service's own regional endpoint host, and no address at all.
fn addresses() -> Vec<Address> {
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
async fn call_at(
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
async fn minted(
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

/// RULE: the issuer a minted token names is the fixed provider name, whatever address the mint
/// was reached at and whichever operation minted it — and the exchange of that token reports
/// the very same provider.
#[tokio::test]
async fn a_minted_tokens_issuer_is_the_provider_name_and_never_the_serving_address() {
    let emulator = Emulator::new();
    let pool_id = call_at(
        &emulator,
        Some("127.0.0.1:9297"),
        "CreateIdentityPool",
        &json!({
            "IdentityPoolName": "issuer-agreement",
            "AllowUnauthenticatedIdentities": true,
            "DeveloperProviderName": DEVELOPER_PROVIDER,
            "SupportedLoginProviders": {PUBLIC_PROVIDER: "0123456789"},
        }),
    )
    .await["IdentityPoolId"]
        .as_str()
        .expect("CreateIdentityPool answers an IdentityPoolId")
        .to_string();
    // The role every exchange below is made for: its trust policy admits the Cognito Identity
    // principal for this one pool, which is the document written against the provider name the
    // token's issuer carries.
    let role_arn = emulator.seed_role("issuer-agreement", Some(trust_policy(&pool_id)));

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
                "case {case:?}: expected the provider name as a bare issuer URL, got \
                 {issuer:?}"
            );
            if let Some(host) = host {
                assert!(
                    !issuer.contains(host),
                    "case {case:?}: no part of the address the mint was reached at belongs in \
                     the claim, got {issuer:?} for {host:?}"
                );
            }

            // The other half of the agreement: the provider the exchange of THIS token
            // reports, which is that issuer without its URL scheme.
            let (status, body) =
                assume_role_with_web_identity(&emulator, &role_arn, SESSION_NAME, &token).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the role admits this pool's users, so the exchange must be \
                 served, got {status} with {body}"
            );
            let provider = element(&body, "Provider");
            assert_eq!(
                format!("https://{provider}"),
                issuer,
                "case {case:?}: expected the exchange to report the token's own issuer, got \
                 {provider:?} against {issuer:?}"
            );
            // The same exchange reports the federation the token stands for, so the provider
            // it agrees with is the one of THIS token and not of some other issuance.
            for (member, expected) in [
                ("Audience", pool_id.clone()),
                ("SubjectFromWebIdentityToken", identity_id.clone()),
            ] {
                let reported = element(&body, member);
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected {member} {expected:?}, got {reported:?}"
                );
            }
        }
    }
}
