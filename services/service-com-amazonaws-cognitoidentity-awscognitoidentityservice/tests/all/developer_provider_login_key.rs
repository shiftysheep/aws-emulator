// SPDX-License-Identifier: CC0-1.0

//! What a `Logins` KEY naming the identity pool's own developer provider is, at every operation
//! whose `Logins` are an identity PROVIDER's.
//!
//! RULE: the pool's `DeveloperProviderName` is "the 'domain' by which Cognito will refer to your
//! users … a placeholder that allows your backend and the Cognito service to communicate about
//! the developer provider"
//! (`smithy_query(query="doc",shape="CreateIdentityPoolInput",member="DeveloperProviderName")`),
//! whose users the account's own back end authenticates and presents through the DEVELOPER
//! surface. The operations whose `Logins` map names providers instead — the identity resolution,
//! the basic flow's mint and the credential exchange, whose published provider names are the
//! public ones (`smithy_query(query="doc",shape="GetIdInput",member="Logins")`) — therefore name
//! NO public provider in an entry keyed by that name, and each refuses such a request 400
//! `InvalidParameterException` with the fixed sentence `Please provide a valid public provider`,
//! whatever the entry carries and whatever else the map holds. A name the pool's configuration
//! does not hold at all is not that refusal: nothing places it as the back end's, so it is
//! simply no login of the identity named nor of a provider the pool declares.
//!
//! The rows differ along what the rule generalises over: the OPERATION the map is presented to,
//! the VALUE under the developer key (a developer user identifier the pool has registered, one
//! it has registered against nothing, a token this service minted for the identity that
//! identifier stands for, a single character), the SHAPE of the map (that entry alone, beside a
//! public-provider login, beside the identity's own minted token) and the spelling of the pool's
//! own developer provider name.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};

use crate::developer_identity_tokens::token_request;
use crate::identity_pool_flow::{error_code, Emulator};

/// The operation that registers one of the back end's users, which is the surface a developer
/// login belongs to.
const MINT: &str = "GetOpenIdTokenForDeveloperIdentity";

/// The `Logins` provider name a token THIS service minted is presented under.
const COGNITO_IDENTITY_PROVIDER: &str = "cognito-identity.amazonaws.com";

/// A public provider the pools below are fronted by, and the opaque value one of its logins
/// carries.
const PUBLIC_PROVIDER: &str = "graph.facebook.com";
const PUBLIC_LOGIN: &str = "an-oauth-access-token";

/// AWS's fixed sentence for a `Logins` entry that names no public provider, spelled as a literal
/// so the wire-visible text is pinned by the test rather than read back out of the crate. It has
/// no variable part: it names neither the key the request carried nor the pool's own.
const NO_PUBLIC_PROVIDER: &str = "Please provide a valid public provider";

/// The exception shape that refusal is stated in, and the status every refusal of this service
/// travels with.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const REFUSED_STATUS: u16 = 400;

/// The developer provider spellings the table runs over, inside the modelled bounds of
/// `DeveloperProviderName` (`length 1..128, pattern ^[\w._-]+$`,
/// `smithy_query(query="shape",shape="DeveloperProviderName")`).
fn developer_provider_spellings() -> Vec<(&'static str, String)> {
    vec![
        ("the modelled minimum length", "d".to_string()),
        ("a dotted domain", "login.example.backend".to_string()),
        ("underscores and dashes", "my_dev-provider_1".to_string()),
        (
            "the modelled maximum length",
            format!("{}.app", "d".repeat(124)),
        ),
    ]
}

/// A pool naming `developer_provider` and fronted by the public provider the rows present a
/// login of, with unauthenticated identities admitted so a guest identity can be minted in it.
async fn keyed_pool(emulator: &Emulator, name: &str, developer_provider: &str) -> String {
    let created = emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": true,
                "DeveloperProviderName": developer_provider,
                "SupportedLoginProviders": {PUBLIC_PROVIDER: "0123456789"},
            }),
        )
        .await;
    created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId: {created}"))
        .to_string()
}

/// Assert that the call was refused as the parameter defect it is and handed nothing back.
fn assert_refused_as_a_parameter(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} with {body}"
    );
    let answered = error_code(body);
    assert!(
        answered.ends_with(INVALID_PARAMETER),
        "case {case:?}: expected {INVALID_PARAMETER}, got {answered:?} in {body}"
    );
    assert_eq!(
        body["message"].as_str().unwrap_or_default(),
        NO_PUBLIC_PROVIDER,
        "case {case:?}: expected the fixed sentence {NO_PUBLIC_PROVIDER:?}, got {body}"
    );
    assert!(
        body.get("Credentials").is_none()
            && body.get("Token").is_none()
            && body.get("IdentityId").is_none(),
        "case {case:?}: a refused call hands back nothing, got {body}"
    );
}

/// RULE: every operation whose `Logins` are a provider's refuses an entry keyed by the pool's
/// own developer provider as the bad input parameter it is.
#[tokio::test]
async fn a_developer_provider_key_names_no_public_provider_at_any_operation() {
    let emulator = Emulator::new();

    for (spelling, developer_provider) in developer_provider_spellings() {
        let pool_id = keyed_pool(
            &emulator,
            &format!("developer-key-{}", developer_provider.len()),
            &developer_provider,
        )
        .await;
        // One of the back end's users registered through the surface that takes it, so a row
        // can present the identifier the pool HAS registered and the token its mint handed back.
        let registered_user = "the-registered-backend-user";
        let minted = emulator
            .ok(
                MINT,
                &token_request(
                    &pool_id,
                    &[(developer_provider.as_str(), registered_user)],
                    None,
                    None,
                ),
            )
            .await;
        let identity_id = minted["IdentityId"]
            .as_str()
            .unwrap_or_else(|| panic!("the mint answers an IdentityId: {minted}"))
            .to_string();
        let own_token = minted["Token"]
            .as_str()
            .unwrap_or_else(|| panic!("the mint answers a Token: {minted}"))
            .to_string();

        // (case, the value under the developer key)
        let values: Vec<(&str, &str)> = vec![
            ("the identifier the pool has registered", registered_user),
            ("an identifier the pool has registered against nothing", "never-registered-user"),
            ("a single-character identifier", "u"),
            (
                "the token this service minted for that identity",
                own_token.as_str(),
            ),
        ];

        for (value_case, value) in &values {
            // ...each presented alone, beside a public-provider login, and beside the identity's
            // own minted token, so the KEY decides whatever else the map holds.
            for (shape, extra) in [
                ("alone", Map::new()),
                ("beside a public-provider login", {
                    let mut extra = Map::new();
                    extra.insert(PUBLIC_PROVIDER.to_string(), json!(PUBLIC_LOGIN));
                    extra
                }),
                ("beside the identity's own minted token", {
                    let mut extra = Map::new();
                    extra.insert(COGNITO_IDENTITY_PROVIDER.to_string(), json!(&own_token));
                    extra
                }),
            ] {
                let mut logins = extra.clone();
                logins.insert(developer_provider.clone(), json!(value));
                let logins = Value::Object(logins);
                // (the operation, the rest of its request beside the `Logins` map)
                let operations: Vec<(&str, Value)> = vec![
                    ("GetId", json!({"IdentityPoolId": &pool_id})),
                    ("GetOpenIdToken", json!({"IdentityId": &identity_id})),
                    (
                        "GetCredentialsForIdentity",
                        json!({"IdentityId": &identity_id}),
                    ),
                ];
                for (operation, rest) in operations {
                    let mut request: Map<String, Value> = rest
                        .as_object()
                        .expect("the row's request is an object")
                        .clone();
                    request.insert("Logins".to_string(), logins.clone());
                    let case =
                        format!("{operation}, {spelling}, {value_case}, {shape}");
                    let (status, body) =
                        emulator.call(operation, &Value::Object(request)).await;
                    assert_refused_as_a_parameter(&case, status, &body);
                }
            }
        }

        // The control: the developer login is served by the surface it belongs to, and the
        // identity's own minted token still buys the exchange under THIS service's provider
        // name — so every row above was refused for the KEY it was presented under.
        let served = emulator
            .ok(
                MINT,
                &token_request(
                    &pool_id,
                    &[(developer_provider.as_str(), registered_user)],
                    None,
                    None,
                ),
            )
            .await;
        assert_eq!(
            served["IdentityId"],
            json!(identity_id),
            "case {spelling:?}: the developer surface still registers that user, got {served}"
        );
        let token = served["Token"]
            .as_str()
            .expect("the mint answers a Token")
            .to_string();
        let (status, body) = emulator
            .call(
                "GetCredentialsForIdentity",
                &json!({
                    "IdentityId": &identity_id,
                    "Logins": {COGNITO_IDENTITY_PROVIDER: &token},
                }),
            )
            .await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {spelling:?}: this pool configures no role, so the exchange reaches that \
             configuration instead, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidIdentityPoolConfigurationException"),
            "case {spelling:?}: a login that stands up reaches the pool's own role \
             configuration, got {body}"
        );
    }
}

/// RULE, the boundary: a `Logins` key the pool's configuration does not hold at all is NOT this
/// refusal — nothing places it as the back end's — so it keeps the logins-mismatch answer every
/// login-authorized call of this service states.
#[tokio::test]
async fn a_key_the_pool_does_not_hold_keeps_the_logins_mismatch() {
    let emulator = Emulator::new();
    let developer_provider = "login.example.boundary";
    let pool_id = keyed_pool(&emulator, "developer-key-boundary", developer_provider).await;
    let guest = emulator.identity(&pool_id, None).await;

    // (case, the key the map is made under)
    let rows: Vec<(&str, &str)> = vec![
        ("a domain the pool was never created with", "login.example.other"),
        ("a bare back-end name", "my_backend"),
        (
            "the developer provider of another pool",
            "login.example.somebody-elses",
        ),
    ];

    for (case, key) in &rows {
        let (status, body) = emulator
            .call(
                "GetCredentialsForIdentity",
                &json!({
                    "IdentityId": &guest,
                    "Logins": {*key: "a-value-of-some-back-ends-own"},
                }),
            )
            .await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("NotAuthorizedException"),
            "case {case:?}: a key this service cannot place keeps the logins mismatch, got {body}"
        );
        assert_ne!(
            body["message"].as_str().unwrap_or_default(),
            NO_PUBLIC_PROVIDER,
            "case {case:?}: only the pool's OWN developer provider is that refusal, got {body}"
        );
    }
}
