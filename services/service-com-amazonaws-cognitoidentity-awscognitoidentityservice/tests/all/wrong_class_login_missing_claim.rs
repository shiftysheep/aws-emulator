// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence the refusal of a `Logins` entry carries when the value presented is a
//! readable token of the WRONG CLASS — a token of the sign-in that is not the identity token
//! its provider federates users with.
//!
//! RULE: a provider whose logins are OpenID Connect identity tokens
//! (`smithy_query(query="doc",shape="GetIdInput",member="Logins")` names them) is refused
//! `NotAuthorizedException` for such a value, and WHAT the refusal says is read off the value
//! itself: the first claim an OpenID Connect ID token is REQUIRED to carry that the presented
//! claim set lacks is named in the sentence ("Invalid login token. Missing a required claim:
//! <claim>"), and only a value lacking none of them — one no claim set can be read out of
//! among them — carries the sentence for a value that is no OpenID Connect identity token at
//! all. One recorded access token lacks `aud`, because a token of that class names its app
//! client in `client_id`; the claim is read from the token the request presents rather than
//! fixed, so the rows below drive every claim of the catalog.
//!
//! The rows differ along what the rule generalises over: WHICH required claim the presented
//! value lacks (every entry of the catalog, one at a time, plus a value lacking two and the
//! claim set a real access token carries), WHICH class the value states itself to be, and
//! WHICH of the two operations that resolve or redeem a login the value is presented to —
//! `GetId`, which mints from the map, and `GetCredentialsForIdentity`, which redeems it.
//!
//! The harness is `iam_oidc_federation`'s: this service beside IAM on ONE engine, with the
//! pool's trust stated by an IAM OpenID Connect provider registration, so the presented
//! values are the fixture's own claim sets rather than tokens of a pool this emulator mints
//! and signs — which is what lets one row vary one claim at a time.

use serde_json::{json, Value};

use service_com_amazonaws_cognitoidentity_awscognitoidentityservice::state::base64_url;

use crate::iam_oidc_federation::{admitted, id_token, refused, Emulator, CLIENT_A};

/// The claims OpenID Connect Core 1.0 §2 ("ID Token") states REQUIRED of an identity token,
/// in the order that section lists them — which is the order a value lacking more than one of
/// them is named by, so the same value earns the same refusal every time.
const REQUIRED_IDENTITY_TOKEN_CLAIMS: [&str; 5] = ["iss", "sub", "aud", "exp", "iat"];

/// The issuer every login below is presented under: an OpenID Connect host with a path,
/// registered with IAM as a provider of [`CLIENT_A`]. Not an Amazon Cognito user pool, so no
/// published key set of this emulator decides the presented signature and the claim set is the
/// whole of what the refusal is read from.
const ISSUER: &str = "auth.example.com/claim-catalog";

/// The user the issuer authenticated — the `sub` of every claim set below that carries one.
const SUBJECT: &str = "1c9f6a40-0000-4000-8000-abcdef012345";

/// The wire sentence a value that is no OpenID Connect identity token at all is refused with,
/// spelled out here so the wire-visible text is pinned by the test rather than read back out
/// of the crate.
const NOT_AN_IDENTITY_TOKEN_MESSAGE: &str =
    "Invalid login token. Not a valid OpenId Connect identity token.";

/// The wire sentence a readable token of the wrong class is refused with, whose one variable
/// part is the claim the presented value lacks.
fn missing_claim_message(claim: &str) -> String {
    format!("Invalid login token. Missing a required claim: {claim}")
}

/// A compact JWS presenting `claims`: the three dot-separated segments a login carries, with
/// a filled signature segment as an issuer's token has. Nothing here verifies it, and the
/// emulator must grant nothing on it.
///
/// Takes the WHOLE claim set, since what each row varies is which claims the value states —
/// the suite's own `id_token` fixture states a complete identity token's.
fn presented_token(claims: &Value) -> String {
    let header = json!({"alg": "RS256", "kid": "fixture-key-1", "typ": "JWT"});
    format!(
        "{}.{}.{}",
        base64_url(header.to_string().as_bytes()),
        base64_url(claims.to_string().as_bytes()),
        base64_url(b"a-signature-nothing-here-verifies")
    )
}

/// The claim set of a token of class `token_use` carrying every required claim: the complete
/// set a row then takes one claim out of.
fn claims_of_class(token_use: &str) -> Value {
    let issued_at = ::std::time::SystemTime::now()
        .duration_since(::std::time::SystemTime::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default();
    json!({
        "iss": format!("https://{ISSUER}"),
        "sub": SUBJECT,
        "aud": CLIENT_A,
        "iat": issued_at,
        "exp": issued_at + 3600,
        "token_use": token_use,
    })
}

/// The same claim set with each of `dropped` taken out.
fn without(claims: &Value, dropped: &[&str]) -> Value {
    let mut claims = claims.clone();
    if let Some(members) = claims.as_object_mut() {
        for claim in dropped {
            members.remove(*claim);
        }
    }
    claims
}

/// A pool trusting [`ISSUER`] through an IAM OpenID Connect provider registration, with one
/// guest identity of its own to present a login to the credential exchange for.
async fn federating_pool(emulator: &Emulator, name: &str) -> (String, String) {
    let provider_arn = emulator.oidc_provider(ISSUER, &[CLIENT_A]).await;
    let pool_id = emulator
        .pool(name, json!({"OpenIdConnectProviderARNs": [&provider_arn]}))
        .await;
    let identity_id = emulator
        .ok("GetId", &json!({"IdentityPoolId": &pool_id}))
        .await["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("GetId answers an IdentityId for pool {pool_id}"))
        .to_string();
    (pool_id, identity_id)
}

/// RULE: a readable token of another class is refused for the required claim it lacks, and
/// the refusal names THAT claim — whichever of the catalog it is, at `GetId` and at
/// `GetCredentialsForIdentity` alike.
#[tokio::test]
async fn a_wrong_class_login_is_refused_for_the_required_claim_it_lacks() {
    let emulator = Emulator::new();
    let (pool_id, identity_id) = federating_pool(&emulator, "missing-claim").await;
    let access = claims_of_class("access");

    // (case, the claim set presented, the claim the refusal names)
    let mut rows: Vec<(String, Value, String)> = REQUIRED_IDENTITY_TOKEN_CLAIMS
        .into_iter()
        .map(|claim| {
            (
                format!("an access-class token carrying no {claim}"),
                without(&access, &[claim]),
                claim.to_string(),
            )
        })
        .collect();
    rows.push((
        // The claim set a real access token of a user pool carries: its app client is named
        // in `client_id`, which is no `aud`.
        "an access token's own claim set".to_string(),
        {
            let mut claims = without(&access, &["aud"]);
            if let Some(members) = claims.as_object_mut() {
                members.insert("client_id".to_string(), json!(CLIENT_A));
            }
            claims
        },
        "aud".to_string(),
    ));
    rows.push((
        // Two claims missing at once: the catalog's order decides which is named.
        "an access-class token carrying neither aud nor exp".to_string(),
        without(&access, &["aud", "exp"]),
        "aud".to_string(),
    ));
    rows.push((
        // Another class of the same sign-in, so the rule is about the class rather than about
        // one name for it.
        "a refresh-class token carrying no sub".to_string(),
        without(&claims_of_class("refresh"), &["sub"]),
        "sub".to_string(),
    ));
    rows.push((
        // A claim written as JSON `null` states no value, so it is absent.
        "an access-class token whose iat is null".to_string(),
        {
            let mut claims = access.clone();
            if let Some(members) = claims.as_object_mut() {
                members.insert("iat".to_string(), Value::Null);
            }
            claims
        },
        "iat".to_string(),
    ));

    for (case, claims, claim) in rows {
        let logins = json!({ ISSUER: presented_token(&claims) });
        refused(
            &emulator,
            &case,
            &pool_id,
            &identity_id,
            &logins,
            &missing_claim_message(&claim),
        )
        .await;
    }
}

/// RULE, at its two edges: a value of another class that lacks NO required claim is refused
/// with the sentence for a value that is no identity token — as is a value no claim set can be
/// read out of — while the identity token of that very issuer federates and vends.
#[tokio::test]
async fn only_a_value_lacking_no_required_claim_keeps_the_generic_refusal() {
    let emulator = Emulator::new();
    let (pool_id, identity_id) = federating_pool(&emulator, "generic-refusal").await;

    // (case, the value presented)
    let rows: Vec<(&str, String)> = vec![
        (
            "an access-class token carrying every required claim",
            presented_token(&claims_of_class("access")),
        ),
        (
            "a refresh-class token carrying every required claim",
            presented_token(&claims_of_class("refresh")),
        ),
        (
            "a value no claim set can be read out of",
            "an-opaque-provider-token".to_string(),
        ),
    ];

    for (case, presented) in rows {
        refused(
            &emulator,
            case,
            &pool_id,
            &identity_id,
            &json!({ ISSUER: presented }),
            NOT_AN_IDENTITY_TOKEN_MESSAGE,
        )
        .await;
    }

    // The served half: the identity token of the same issuer, for the same app client, is the
    // one class the federation admits.
    admitted(
        &emulator,
        "the issuer's identity token",
        &pool_id,
        &json!({ ISSUER: id_token(ISSUER, json!(CLIENT_A)) }),
    )
    .await;
}
