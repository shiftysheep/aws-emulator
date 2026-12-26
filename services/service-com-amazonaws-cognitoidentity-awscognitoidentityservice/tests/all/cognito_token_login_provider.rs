// SPDX-License-Identifier: CC0-1.0

//! What a `Logins` entry carrying a token AMAZON COGNITO issued, presented under some OTHER
//! provider's name, buys.
//!
//! RULE: a token this service mints stands for an IDENTITY of the pool that minted it — it is
//! the credential the basic flow hands back, redeemed under this service's own provider name
//! ("if the token is for cognito-identity.amazonaws.com, it will be passed through to
//! Security Token Service with the appropriate role for the token",
//! `smithy_query(query="doc",shape="GetCredentialsForIdentityInput",member="Logins")`) — so
//! under ANY other provider's name it stands for no user of that provider at all and is
//! refused for what it is: HTTP 400 `NotAuthorizedException` with the fixed sentence
//! `Invalid login token. Can't pass in a Cognito token.`, and nothing vended, minted or
//! linked.
//!
//! Two names are not another provider's, and each keeps the answer its own rule states:
//! this service's own, under which such a token is exactly what belongs and the call is
//! SERVED; and the pool's own developer domain, which is no PUBLIC provider at all, so an
//! entry keyed by it is the bad input parameter it is whatever value it carries (`Please
//! provide a valid public provider`, the answer `developer_provider_login_exchange` pins). A
//! name whose logins ARE
//! identity tokens of their own issuer — an Amazon Cognito user pool's — is answered about
//! the ISSUER the token names instead, by the check that runs ahead of this one.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};

use crate::identity_pool_flow::{
    cognito_trust_policy, error_code, seeded_role_arn, Emulator,
};

/// The status every refusal of this service travels with.
const REFUSED_STATUS: u16 = 400;

/// The wire code the refusals about the LOGIN presented carry.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";

/// AWS's fixed sentence for a Cognito token presented under another provider's name, spelled
/// as a literal so the wire-visible text is pinned by the test rather than read back out of
/// the crate. It has no variable part.
const COGNITO_TOKEN_UNDER_ANOTHER_PROVIDER: &str =
    "Invalid login token. Can't pass in a Cognito token.";

/// The sentence an entry keyed by the pool's own developer domain carries: that name is no
/// PUBLIC provider at all.
const NO_PUBLIC_PROVIDER: &str = "Please provide a valid public provider";

/// The sentence an entry keyed by a provider whose logins ARE identity tokens of their own
/// issuer carries — the check that runs ahead of this one.
const MISMATCHED_ISSUER: &str = "Invalid login token. Issuer doesn't match providerName";

/// The `Logins` provider name a token THIS service minted is presented under.
const COGNITO_IDENTITY_PROVIDER: &str = "cognito-identity.amazonaws.com";

/// The pool's own developer domain.
const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// A pool naming a developer provider of its own, with the two roles a vend assumes
/// configured and seeded, so a row that is refused is known to have been refused for the
/// login it presented rather than for a pool that could vend nothing anyway.
async fn vending_pool(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": true,
                "DeveloperProviderName": DEVELOPER_PROVIDER,
            }),
        )
        .await;
    let pool_id = created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId: {created}"))
        .to_string();
    let authenticated =
        emulator.seed_role(&seeded_role_arn(name, "auth"), cognito_trust_policy(&pool_id));
    let unauthenticated = emulator.seed_role(
        &seeded_role_arn(name, "unauth"),
        cognito_trust_policy(&pool_id),
    );
    emulator
        .ok(
            "SetIdentityPoolRoles",
            &json!({
                "IdentityPoolId": &pool_id,
                "Roles": {
                    "authenticated": authenticated,
                    "unauthenticated": unauthenticated,
                },
            }),
        )
        .await;
    pool_id
}

/// Register `identifier` as a developer user of `pool_id` and answer the identity it names
/// together with the OpenID token the mint handed back.
async fn register(emulator: &Emulator, pool_id: &str, identifier: &str) -> (String, String) {
    let minted = emulator
        .ok(
            "GetOpenIdTokenForDeveloperIdentity",
            &json!({
                "IdentityPoolId": pool_id,
                "Logins": { DEVELOPER_PROVIDER: identifier },
            }),
        )
        .await;
    let identity_id = minted["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("the mint answers an IdentityId: {minted}"))
        .to_string();
    let token = minted["Token"]
        .as_str()
        .unwrap_or_else(|| panic!("the mint answers a Token: {minted}"))
        .to_string();
    (identity_id, token)
}

/// The message a refusal states, which every refusal has to carry.
fn message(body: &Value, case: &str) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a message, got {body}"))
        .to_string()
}

/// Assert that the call was refused with the exception shape `code` and the sentence `owed`,
/// and handed back no credential or token.
fn assert_refused(case: &str, status: u16, body: &Value, code: &str, owed: &str) {
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        code,
        "case {case:?}: expected {code}, got {body}"
    );
    assert_eq!(
        message(body, case),
        owed,
        "case {case:?}: expected the fixed sentence {owed:?}, got {body}"
    );
    assert!(
        body.get("Credentials").is_none() && body.get("Token").is_none(),
        "case {case:?}: a refused call hands back nothing, got {body}"
    );
}

/// RULE: a token this service minted, presented under a provider name that is not this
/// service's own, is refused for being a Cognito token — whichever provider name it is
/// presented under, whichever operation reads the map, and whatever else that map carries.
#[tokio::test]
async fn a_cognito_token_under_another_provider_name_is_refused() {
    let emulator = Emulator::new();
    let pool_id = vending_pool(&emulator, "cognito-token-under-provider").await;
    let (identity_id, own_token) = register(&emulator, &pool_id, "backend-user-1").await;

    // The provider names the rows present the token under: a public provider, an OpenID
    // Connect issuer the pool does not declare, and a name of no published form at all.
    let provider_names = [
        "graph.facebook.com",
        "accounts.google.com",
        "login.example.com/oidc",
        "a",
    ];

    for provider_name in provider_names {
        // (case, operation, the rest of the request beside its `Logins`)
        let rows: Vec<(String, &str, Value)> = vec![
            (
                format!("the credential exchange, under {provider_name:?}"),
                "GetCredentialsForIdentity",
                json!({ "IdentityId": &identity_id }),
            ),
            (
                format!("the basic-flow mint, under {provider_name:?}"),
                "GetOpenIdToken",
                json!({ "IdentityId": &identity_id }),
            ),
            (
                format!("the mint that names a pool, under {provider_name:?}"),
                "GetId",
                json!({ "IdentityPoolId": &pool_id }),
            ),
        ];
        for (case, operation, rest) in rows {
            let mut request: Map<String, Value> = rest
                .as_object()
                .expect("the row's request is an object")
                .clone();
            request.insert(
                "Logins".to_string(),
                json!({ provider_name: &own_token }),
            );
            let (status, body) = emulator.call(operation, &Value::Object(request)).await;
            assert_refused(
                &case,
                status,
                &body,
                NOT_AUTHORIZED,
                COGNITO_TOKEN_UNDER_ANOTHER_PROVIDER,
            );
        }

        // The same token beside the entry under this service's own name: the map carries one
        // entry that belongs and one that does not, and the one that does not decides.
        let (status, body) = emulator
            .call(
                "GetCredentialsForIdentity",
                &json!({
                    "IdentityId": &identity_id,
                    "Logins": {
                        provider_name: &own_token,
                        COGNITO_IDENTITY_PROVIDER: &own_token,
                    },
                }),
            )
            .await;
        assert_refused(
            &format!("beside this service's own entry, under {provider_name:?}"),
            status,
            &body,
            NOT_AUTHORIZED,
            COGNITO_TOKEN_UNDER_ANOTHER_PROVIDER,
        );
    }

    // Nothing a refused call would have linked is linked: the identity still holds only the
    // developer login its own mint wrote.
    let described = emulator
        .ok("DescribeIdentity", &json!({ "IdentityId": &identity_id }))
        .await;
    let linked: Vec<&str> = described["Logins"]
        .as_array()
        .map(|logins| logins.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert_eq!(
        linked,
        vec![DEVELOPER_PROVIDER],
        "case \"after every refusal\": a refused call links no provider, got {described}"
    );
}

/// RULE, the other side: the SAME token under this service's OWN provider name is exactly
/// what belongs there, so the exchange is served — which is what makes every row above a
/// refusal of the NAME the token was presented under rather than of the token, the identity or
/// the pool. And under the pool's own developer domain the name is no PUBLIC provider at all,
/// so that entry keeps its own sentence.
#[tokio::test]
async fn the_same_token_under_this_services_own_name_is_served() {
    let emulator = Emulator::new();
    let pool_id = vending_pool(&emulator, "cognito-token-own-name").await;
    let (identity_id, own_token) = register(&emulator, &pool_id, "backend-user-1").await;

    let served = emulator
        .ok(
            "GetCredentialsForIdentity",
            &json!({
                "IdentityId": &identity_id,
                "Logins": { COGNITO_IDENTITY_PROVIDER: &own_token },
            }),
        )
        .await;
    assert!(
        served["Credentials"]["AccessKeyId"].is_string(),
        "case \"under this service's own name\": the exchange is served, got {served}"
    );

    // The pool's own developer domain is not another provider's name either: that name is no
    // PUBLIC provider at all, so an entry keyed by it is the bad input parameter it is
    // whatever value it carries, and keeps the sentence that rule states.
    let (status, body) = emulator
        .call(
            "GetCredentialsForIdentity",
            &json!({
                "IdentityId": &identity_id,
                "Logins": { DEVELOPER_PROVIDER: &own_token },
            }),
        )
        .await;
    assert_refused(
        "under the pool's own developer domain",
        status,
        &body,
        "InvalidParameterException",
        NO_PUBLIC_PROVIDER,
    );

    // Nor is a name whose logins ARE identity tokens of their own issuer — an Amazon Cognito
    // user pool's: such an entry is answered about the ISSUER the token names, the check that
    // runs ahead of this one.
    let (status, body) = emulator
        .call(
            "GetCredentialsForIdentity",
            &json!({
                "IdentityId": &identity_id,
                "Logins": {
                    "cognito-idp.us-east-1.amazonaws.com/us-east-1_abcdefghi": &own_token,
                },
            }),
        )
        .await;
    assert_refused(
        "under a user pool's provider name",
        status,
        &body,
        NOT_AUTHORIZED,
        MISMATCHED_ISSUER,
    );
}
