// SPDX-License-Identifier: CC0-1.0

//! WHICH of AWS's two refusal sentences the credential exchange answers an unmatched
//! `Logins` map with.
//!
//! RULE: `GetCredentialsForIdentity` is authorized by "at least one valid login for this
//! identity or identity pool", and a map carrying none is refused the modelled
//! `NotAuthorizedException` with that very sentence — `Logins don't match. Please include at
//! least one valid login for this identity or identity pool.` The NARROWER sentence `Invalid
//! login token. Not a Cognito token.` is reserved for a value this service can say is no
//! Cognito token where a token HAS to be: an entry under this service's own provider name
//! (`cognito-identity.amazonaws.com`, the name a token it minted
//! is handed back under, `smithy_query(query="doc",shape="GetCredentialsForIdentityInput")`)
//! that no issuance of the addressed pool resolves. An entry under the pool's OWN
//! `DeveloperProviderName` — "the 'domain' by which Cognito will refer to your users"
//! (`smithy_query(query="doc",shape="CreateIdentityPoolInput",member="DeveloperProviderName")`)
//! — is neither: that name is no PUBLIC provider, so the entry is the bad input parameter it
//! is, `InvalidParameterException` with `Please provide a valid public provider`. A `Logins`
//! entry keyed by any OTHER name names a provider this service cannot place at all: its value
//! is a credential only the issuer could check, so nothing says it is not a token — only that
//! it is no login of the identity the call names nor of a provider the pool declares, which is
//! the logins mismatch.
//!
//! The rows span what the rule generalises over: the provider NAME the entry is keyed by (a
//! one-character name and a 128-character one, the modelled bounds of `IdentityProviderName`
//! from `smithy_query(query="shape",shape="LoginsMap")`; a dotted domain; a bare back-end
//! name; a published public provider the pool does not declare), the VALUE it carries (an
//! opaque credential, a single character and a 50 000-character one, the modelled bounds of
//! `IdentityProviderToken`) and the SIZE of the map (one entry, and the ten
//! `LoginsMap @length 0..10` admits).
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds, with the roles a vend assumes seeded
//! into the IAM store of that same engine.

use serde_json::{json, Map, Value};

use crate::identity_pool_flow::{cognito_trust_policy, error_code, seeded_role_arn, Emulator};

/// The operation the rule is asserted at.
const OPERATION: &str = "GetCredentialsForIdentity";

/// The status every refusal of this service travels with.
const REFUSED_STATUS: u16 = 400;

/// The wire code the refusals about the LOGINS presented carry.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";

/// AWS's two fixed sentences, spelled as literals so the wire-visible text is pinned by the
/// test rather than read back out of the crate. Neither has a variable part.
const UNMATCHED_LOGINS: &str = "Logins don't match. Please include at least one valid login \
                                for this identity or identity pool.";
const NOT_A_COGNITO_TOKEN: &str = "Invalid login token. Not a Cognito token.";
/// And the sentence a map naming the pool's own developer domain where a PUBLIC provider's
/// login has to be is refused with, pinned for the same reason.
const NO_PUBLIC_PROVIDER: &str = "Please provide a valid public provider";

/// The pool's own developer domain, the one name the exchange can place as a back end's.
const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// The `Logins` provider name a token THIS service minted is presented under.
const COGNITO_IDENTITY_PROVIDER: &str = "cognito-identity.amazonaws.com";

/// The modelled bounds of a `Logins` key and of its value
/// (`smithy_query(query="shape",shape="LoginsMap")`).
const MIN_PROVIDER_NAME_LEN: usize = 1;
const MAX_PROVIDER_NAME_LEN: usize = 128;
const MIN_PROVIDER_TOKEN_LEN: usize = 1;
const MAX_PROVIDER_TOKEN_LEN: usize = 50_000;

/// The most entries a `Logins` map may carry (`LoginsMap @length 0..10`).
const MAX_LOGINS_ENTRIES: usize = 10;

/// A pool that names a developer provider of its own and no federated provider at all, with
/// the two roles a vend assumes configured and seeded. Answers its `IdentityPoolId`.
///
/// The roles are what makes a SERVED vend possible, so a refused row is known to have been
/// refused for the login it presented rather than for a pool that could vend nothing anyway.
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

/// The exchange itself: `GetCredentialsForIdentity` for `identity_id`, presenting `logins`.
async fn exchange(emulator: &Emulator, identity_id: &str, logins: &Value) -> (u16, Value) {
    let mut request = Map::new();
    request.insert("IdentityId".to_string(), json!(identity_id));
    request.insert("Logins".to_string(), logins.clone());
    emulator.call(OPERATION, &Value::Object(request)).await
}

/// Assert that the exchange was refused with the exception shape `code` and the fixed sentence
/// `owed`, and vended nothing.
fn assert_refused(case: &str, status: u16, body: &Value, code: &str, owed: &str) {
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS} for a refused exchange, got {status} \
         with {body}"
    );
    let answered = error_code(body);
    assert!(
        answered.ends_with(code),
        "case {case:?}: expected {code}, got {answered:?} in {body}"
    );
    let actual = body["message"].as_str().unwrap_or_default();
    assert_eq!(
        actual, owed,
        "case {case:?}: expected the fixed sentence {owed:?}, got {actual:?} in {body}"
    );
    assert!(
        body.get("Credentials").is_none(),
        "case {case:?}: a refused exchange vends nothing, got {body}"
    );
}

/// RULE: a map keyed by a provider name the pool's configuration does not hold is refused the
/// logins mismatch, whatever the name and whatever the value — while the two entries this
/// service CAN place as carrying no token keep the narrower sentence.
#[tokio::test]
async fn an_unplaceable_login_is_refused_the_logins_mismatch() {
    let emulator = Emulator::new();
    let pool_id = vending_pool(&emulator, "unmatched-login-classes").await;
    // A guest identity, so every row reaches the decision about the LOGINS it presents
    // rather than the one about an identity a login has been linked to.
    let guest = emulator.identity(&pool_id, None).await;
    // A value under this service's own provider name that no issuance of this pool resolves:
    // the reserved sentence's own row.
    let unminted = "a-value-this-pool-never-minted";

    let long_name = "n".repeat(MAX_PROVIDER_NAME_LEN);
    let short_name = "n".repeat(MIN_PROVIDER_NAME_LEN);
    let long_token = "t".repeat(MAX_PROVIDER_TOKEN_LEN);
    let short_token = "t".repeat(MIN_PROVIDER_TOKEN_LEN);
    let full_map: Map<String, Value> = (0..MAX_LOGINS_ENTRIES)
        .map(|entry| (format!("login.example.tenant{entry}"), json!("an-opaque-credential")))
        .collect();

    // (case, the logins presented, the exception shape owed, the sentence owed)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "a dotted domain the pool does not declare",
            json!({"login.example.tenant": "an-opaque-credential"}),
            NOT_AUTHORIZED,
            UNMATCHED_LOGINS,
        ),
        (
            "a bare back-end name",
            json!({"my_backend": "an-opaque-credential"}),
            NOT_AUTHORIZED,
            UNMATCHED_LOGINS,
        ),
        (
            "a provider name at the modelled minimum length",
            json!({&short_name: "an-opaque-credential"}),
            NOT_AUTHORIZED,
            UNMATCHED_LOGINS,
        ),
        (
            "a provider name at the modelled maximum length",
            json!({&long_name: "an-opaque-credential"}),
            NOT_AUTHORIZED,
            UNMATCHED_LOGINS,
        ),
        (
            "a published public provider the pool does not declare",
            json!({"graph.facebook.com": "an-oauth-access-token"}),
            NOT_AUTHORIZED,
            UNMATCHED_LOGINS,
        ),
        (
            "a token value at the modelled minimum length",
            json!({"login.example.tenant": &short_token}),
            NOT_AUTHORIZED,
            UNMATCHED_LOGINS,
        ),
        (
            "a token value at the modelled maximum length",
            json!({"login.example.tenant": &long_token}),
            NOT_AUTHORIZED,
            UNMATCHED_LOGINS,
        ),
        (
            "the ten entries the map admits, none of them placeable",
            Value::Object(full_map),
            NOT_AUTHORIZED,
            UNMATCHED_LOGINS,
        ),
        (
            "an unplaceable domain beside a published public provider",
            json!({
                "login.example.tenant": "an-opaque-credential",
                "accounts.google.com": "a-google-credential",
            }),
            NOT_AUTHORIZED,
            UNMATCHED_LOGINS,
        ),
        // The reserved sentence, which the rows above must not be answered with.
        (
            "a value under this service's own provider name that this pool never minted",
            json!({COGNITO_IDENTITY_PROVIDER: unminted}),
            NOT_AUTHORIZED,
            NOT_A_COGNITO_TOKEN,
        ),
        // And the pool's own developer domain, which names no PUBLIC provider at all: the bad
        // input parameter it is, not a decision about the logins presented.
        (
            "a developer user identifier under the pool's own developer domain",
            json!({DEVELOPER_PROVIDER: "backend-user-1"}),
            "InvalidParameterException",
            NO_PUBLIC_PROVIDER,
        ),
    ];

    for (case, logins, code, owed) in &rows {
        let (status, body) = exchange(&emulator, &guest, logins).await;
        assert_refused(case, status, &body, code, owed);
    }

    // The control: the guest exchange itself — the one that presents no login at all — is
    // served by this very pool for this very identity, so every row above was refused for
    // the logins it presented and not for the identity, the pool or its roles.
    let vended = emulator
        .ok(OPERATION, &json!({"IdentityId": &guest}))
        .await;
    assert!(
        vended["Credentials"]["AccessKeyId"].is_string(),
        "the guest exchange is served, got {vended}"
    );
}

/// RULE, the other side of the same selection: an identity a login HAS been linked to is
/// reached through a login of it, and a map presenting some other value is the same logins
/// mismatch — the identity's state does not move the refusal onto the narrower sentence.
#[tokio::test]
async fn a_federated_identity_presented_another_login_is_the_same_mismatch() {
    let emulator = Emulator::new();
    let pool_id = emulator
        .pool_with_roles_declaring(
            "unmatched-login-federated",
            true,
            &["graph.facebook.com"],
        )
        .await;
    let federated = emulator
        .identity(
            &pool_id,
            Some(json!({"graph.facebook.com": "the-user-s-own-access-token"})),
        )
        .await;

    // (case, the logins presented) — each a value that is no login of this identity, keyed
    // by a name the pool does not declare or by the declared provider with another user's
    // credential.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a domain the pool does not declare",
            json!({"login.example.tenant": "an-opaque-credential"}),
        ),
        (
            "the declared provider carrying another user's credential",
            json!({"graph.facebook.com": "another-user-s-access-token"}),
        ),
        (
            "a bare back-end name beside the declared provider's other user",
            json!({
                "my_backend": "backend-user-1",
                "graph.facebook.com": "another-user-s-access-token",
            }),
        ),
    ];

    for (case, logins) in &rows {
        let (status, body) = exchange(&emulator, &federated, logins).await;
        assert_refused(case, status, &body, NOT_AUTHORIZED, UNMATCHED_LOGINS);
    }

    // The control: the identity's OWN login still buys the credential, so the rows above were
    // refused for the logins they presented.
    let (status, body) = exchange(
        &emulator,
        &federated,
        &json!({"graph.facebook.com": "the-user-s-own-access-token"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the identity's own login is exchanged, got {status} with {body}"
    );
    assert!(
        body["Credentials"]["AccessKeyId"].is_string(),
        "a served exchange carries Credentials.AccessKeyId, got {body}"
    );
}
