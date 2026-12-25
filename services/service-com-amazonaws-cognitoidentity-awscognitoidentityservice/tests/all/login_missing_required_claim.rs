// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence refuses a `Logins` value that is a readable token of a class an identity
//! pool does not federate on.
//!
//! RULE: a `Logins` entry keyed by a provider whose logins are OpenID Connect identity tokens
//! — "Amazon Cognito user pool: `cognito-idp.<region>.amazonaws.com/<YOUR_USER_POOL_ID>`" and
//! an issuer the pool's `OpenIdConnectProviderARNs` name
//! (`smithy_query(query="doc",shape="GetIdInput",member="Logins")`) — is refused
//! `NotAuthorizedException` when the value presented states itself to be a token of another
//! class, and the refusal is classified by WHAT that value lacks: it names the first claim an
//! identity token is REQUIRED to carry that the presented claim set does not state ("Invalid
//! login token. Missing a required claim: <claim>"), and carries the sentence for a value that
//! is no OpenID Connect identity token at all only where nothing is missing or no claim set
//! can be read out of the value.
//!
//! The rows differ along what the rule generalises over: WHICH required claim the value lacks
//! (every claim of the catalog, not only the one a user-pool access token lacks), HOW the
//! claim is left unstated (absent, or written as JSON `null`), HOW MANY are missing at once,
//! WHICH class the value states itself to be, and WHICH operation the login is presented to.
//! The identity token of the same issuer federates throughout, so the refusals are about the
//! value's class and claims rather than about the pool's trust.
//!
//! The harness is `iam_oidc_federation`'s: this service beside IAM on ONE engine, so the pool
//! trusts an issuer IAM really registered and the presented values are built claim by claim
//! here — which is what lets a row leave out a claim a user pool's own minting always writes.

use serde_json::{json, Value};

use service_com_amazonaws_cognitoidentity_awscognitoidentityservice::state::base64_url;

use crate::iam_oidc_federation::{admitted, refused, Emulator, CLIENT_A};

/// The issuer every value below is presented under: an OpenID Connect host with a path, which
/// is the `Logins` provider-name spelling of an IAM OIDC provider's URL without its scheme.
const ISSUER: &str = "auth.claims.example/tenant-9";

/// The subject every readable value below names — the identifier of the user its issuer
/// authenticated — except where a row leaves that claim out.
const SUBJECT: &str = "2b8f0d41-0000-4000-8000-ba9876543210";

/// The claims an OpenID Connect IDENTITY TOKEN is required to carry, in the order
/// OpenID Connect Core 1.0 §2 ("ID Token") lists the members it states REQUIRED — the catalog
/// a refusal names the first missing one from, so a value lacking more than one is refused the
/// same way every time.
const REQUIRED_IDENTITY_TOKEN_CLAIMS: [&str; 5] = ["iss", "sub", "aud", "exp", "iat"];

/// The sentence a refusal of a value lacking NONE of those claims carries, spelled out here so
/// the wire-visible text is pinned by the test rather than read back out of the crate.
const NOT_AN_IDENTITY_TOKEN_MESSAGE: &str =
    "Invalid login token. Not a valid OpenId Connect identity token.";

/// The sentence a refusal of a value lacking `claim` carries: fixed text whose one variable
/// part is the name of the claim, read from the value the request presented.
fn missing_required_claim_message(claim: &str) -> String {
    format!("Invalid login token. Missing a required claim: {claim}")
}

/// A compact JWS carrying `claims`: three dot-separated base64url segments, the form a
/// presented login has. The signature segment is filled, as an issuer's token carries one;
/// nothing here verifies it, and the emulator must grant nothing on it.
fn token(claims: &Value) -> String {
    let header = json!({"alg": "RS256", "kid": "fixture-key-1", "typ": "JWT"});
    format!(
        "{}.{}.{}",
        base64_url(header.to_string().as_bytes()),
        base64_url(claims.to_string().as_bytes()),
        base64_url(b"a-signature-nothing-here-verifies")
    )
}

/// The seconds since the epoch the fixture windows are built around.
fn now_seconds() -> u64 {
    ::std::time::SystemTime::now()
        .duration_since(::std::time::SystemTime::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

/// A claim set carrying every required claim, stating itself to be a token of `class`: the
/// claim set each row below leaves one or more claims out of. The window is wide open, so no
/// row is decided by the clock.
fn claims_of_class(class: &str) -> Value {
    let issued_at = now_seconds();
    json!({
        "iss": format!("https://{ISSUER}"),
        "sub": SUBJECT,
        "aud": CLIENT_A,
        "exp": issued_at + 3600,
        "iat": issued_at,
        "token_use": class,
    })
}

/// `claims` with `claim` taken out.
fn without(claims: &Value, claim: &str) -> Value {
    let mut claims = claims.clone();
    if let Some(members) = claims.as_object_mut() {
        members.remove(claim);
    }
    claims
}

/// The `Logins` map one value is presented in, keyed by the issuer the pool trusts.
fn logins(value: &str) -> Value {
    json!({ISSUER: value})
}

/// A pool trusting [`ISSUER`] through an IAM OIDC provider accepting [`CLIENT_A`], and an
/// identity of it federated by that issuer's IDENTITY token — the served leg every refusal
/// below is measured against, and the identity the credential exchange is addressed to.
async fn trusting_pool(emulator: &Emulator, name: &str) -> (String, String) {
    let provider_arn = emulator.oidc_provider(ISSUER, &[CLIENT_A]).await;
    let pool_id = emulator
        .pool(name, json!({"OpenIdConnectProviderARNs": [&provider_arn]}))
        .await;
    let identity_id = admitted(
        emulator,
        "the issuer's identity token",
        &pool_id,
        &logins(&token(&claims_of_class("id"))),
    )
    .await;
    (pool_id, identity_id)
}

/// RULE: the refusal of a login that is a readable token of another class names the first
/// required claim that value lacks, whichever claim it is and however it is left unstated —
/// and falls back to the not-an-identity-token sentence only where nothing is missing or
/// nothing can be read.
#[tokio::test]
async fn the_refusal_names_the_required_claim_the_presented_value_lacks() {
    let emulator = Emulator::new();
    let (pool_id, identity_id) = trusting_pool(&emulator, "missing-claim").await;

    // (case, the value presented, the sentence the refusal carries)
    let mut rows: Vec<(String, String, String)> = REQUIRED_IDENTITY_TOKEN_CLAIMS
        .into_iter()
        .map(|claim| {
            (
                format!("an access token carrying no {claim}"),
                token(&without(&claims_of_class("access"), claim)),
                missing_required_claim_message(claim),
            )
        })
        .collect();
    rows.extend([
        (
            // A claim written as JSON `null` states no value, so it is as absent as one left
            // out — this is the shape a user-pool access token has, naming its app client in
            // `client_id` rather than in `aud`.
            "an access token whose aud is null, naming its client in client_id".to_string(),
            {
                let mut claims = without(&claims_of_class("access"), "aud");
                if let Some(members) = claims.as_object_mut() {
                    members.insert("aud".to_string(), Value::Null);
                    members.insert("client_id".to_string(), json!(CLIENT_A));
                }
                token(&claims)
            },
            missing_required_claim_message("aud"),
        ),
        (
            // Two missing at once: the catalog's order decides which is named, so the refusal
            // is the same every time.
            "an access token missing more than one required claim".to_string(),
            token(&without(
                &without(&claims_of_class("access"), "iss"),
                "sub",
            )),
            missing_required_claim_message("iss"),
        ),
        (
            // Lacking none of them, so what makes it no identity token is only the class it
            // states, and the refusal says just that.
            "an access token carrying every required claim".to_string(),
            token(&claims_of_class("access")),
            NOT_AN_IDENTITY_TOKEN_MESSAGE.to_string(),
        ),
        (
            // No claim set can be read out of it, so no claim can be named as missing.
            "a value that is no JSON Web Token at all".to_string(),
            "an-opaque-credential".to_string(),
            NOT_AN_IDENTITY_TOKEN_MESSAGE.to_string(),
        ),
    ]);

    for (case, value, message) in rows {
        refused(
            &emulator,
            &case,
            &pool_id,
            &identity_id,
            &logins(&value),
            &message,
        )
        .await;
    }

    // The identity token of the same issuer still federates after every refusal: nothing the
    // refusals touched, and the pool's trust is not what refused them.
    let served = admitted(
        &emulator,
        "the issuer's identity token after the refusals",
        &pool_id,
        &logins(&token(&claims_of_class("id"))),
    )
    .await;
    assert_eq!(
        served, identity_id,
        "the issuer's identity token must keep resolving to one identity, expected \
         {identity_id:?}, got {served:?}"
    );
}

/// RULE: the class a value states is read off the value, so EVERY class other than the
/// identity one is refused by the claim it lacks — the rule is about which class federates,
/// not about one provider's name for its other tokens.
#[tokio::test]
async fn every_class_other_than_the_identity_one_is_refused_by_the_claim_it_lacks() {
    let emulator = Emulator::new();
    let (pool_id, identity_id) = trusting_pool(&emulator, "missing-claim-classes").await;

    // (case, the class the value states) — the two further classes one sign-in of a user pool
    // hands back beside its ID token ("your user's access token", the refresh token:
    // `smithy_query(query="shape",shape="AuthenticationResultType")`, the Amazon Cognito user
    // pools model), and a class no model of this family names at all.
    let rows: [(&str, &str); 3] = [
        ("an access token", "access"),
        ("a refresh token", "refresh"),
        ("a class nothing models", "a-class-nothing-models"),
    ];

    for (case, class) in rows {
        let value = token(&without(&claims_of_class(class), "aud"));
        refused(
            &emulator,
            case,
            &pool_id,
            &identity_id,
            &logins(&value),
            &missing_required_claim_message("aud"),
        )
        .await;
    }

    // And the identity the issuer's identity token federated kept its login throughout.
    let described = emulator
        .ok("DescribeIdentity", &json!({"IdentityId": &identity_id}))
        .await;
    let linked: Vec<&str> = described["Logins"]
        .as_array()
        .unwrap_or_else(|| panic!("DescribeIdentity answers a Logins list: {described}"))
        .iter()
        .map(|login| login.as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        linked,
        vec![ISSUER],
        "the identity must keep the login its identity token federated it by, got {linked:?}"
    );
}
