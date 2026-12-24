// SPDX-License-Identifier: CC0-1.0

//! What the TAIL of a `RegisterClient` secret is, and what the claims ahead of it carry.
//!
//! RULE: a registration's `clientSecret` is vended in the compact serialization of a JWS
//! (RFC 7515 §7.1), so its LAST segment is the base64url of the authenticator the protected
//! header names — the whole digest width of that MAC, untruncated — and the segment between
//! the two is the base64url of the claims the authenticator covers: the registration the
//! credential was issued for, the window the same response reports for it, and an
//! identifier of the credential itself, so two credentials issued for one registration are
//! two different values. None of the metadata the registration request carried reaches
//! either segment.
//!
//! `HS384` is HMAC with SHA-384 (RFC 7518 §3.2), whose digest is 384 bits, which is what
//! fixes the width asserted below; the claim names are the registered ones of RFC 7519
//! §4.1 (`sub`, `iat`, `exp`, `jti`), and the two instants are compared against the
//! `clientIdIssuedAt` and `clientSecretExpiresAt` the same 200 reports rather than against
//! any clock this suite reads. `ClientSecret` is a bare `@sensitive` string with no
//! `@length` and no `@pattern` (`smithy_query(query="shape",shape="ClientSecret")`), so the
//! model states no width to pin beyond the one the MAC has.
//!
//! The suite beside this one (`registration_secret_recorded_header.rs`) asserts the FIRST
//! segment — the protected header, read off the model file, and the place it sits in — and
//! `registration_credential_form.rs` asserts the forms of the two members over a table of
//! Regions. Everything else about the pair — that each secret is drawn for one registration
//! only, that no part of it authenticates on its own, and that the reported pair goes on
//! authenticating the registration it was issued for — belongs to those sibling suites and
//! is not restated here.
//!
//! Every case drives the service through the router the production emulator serves, using
//! the harness the device-flow suite beside this file builds.

use std::collections::{BTreeSet, HashSet};

use serde_json::{json, Value};

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use service_common::jwt::decode_base64url;
use ssooidc::state::{client_secret_claims, client_secret_segments};

use crate::device_authorization_flow::{text, Emulator, REGION};

/// How many bytes the authenticator of a client secret is: the digest width of the MAC the
/// protected header names. `HS384` is "HMAC using SHA-384" (RFC 7518 §3.2) and SHA-384's
/// digest is 384 bits, so a MAC carried whole is this many bytes.
const AUTHENTICATOR_BYTES: usize = 384 / 8;

/// The claims a client secret carries, and the only ones it may carry: the registration it
/// was issued for (`sub`), the window the registration response reports for it (`iat` and
/// `exp`) and the identifier of the credential itself (`jti`) — the registered claim names
/// of RFC 7519 §4.1. Written out as the SET to compare against.
const CLAIM_MEMBERS: [&str; 4] = ["sub", "iat", "exp", "jti"];

/// The registration metadata the table spans: what the rule generalises over is the
/// metadata a registration carries, and none of it may reach the claims or the
/// authenticator — the required members alone, a grant list with scopes, a name far longer
/// than any of them, and a name outside ASCII (`ClientName` is a plain string the model
/// puts no length or pattern constraint on).
fn registrations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "only the required members",
            json!({"clientName": "aws-cli", "clientType": "public"}),
        ),
        (
            "a grant list and scopes",
            json!({
                "clientName": "device-and-refresh",
                "clientType": "public",
                "grantTypes": [ssooidc::state::GRANT_TYPE_DEVICE_CODE],
                "scopes": ["sso:account:access"],
            }),
        ),
        (
            "a name longer than any other row's",
            json!({"clientName": "n".repeat(400), "clientType": "public"}),
        ),
        (
            "a name outside ASCII",
            json!({"clientName": "клиент-アプリ-ø", "clientType": "public"}),
        ),
    ]
}

/// RULE (above): every registration is answered with a credential whose last segment is the
/// whole-width authenticator of the MAC its header names, whatever metadata the request
/// carried.
#[tokio::test]
async fn every_registration_secret_ends_in_the_whole_width_authenticator() {
    let emulator = Emulator::new();

    for (case, body) in registrations() {
        let (status, response) = emulator.post("/client/register", REGION, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {response}"
        );
        let client_secret = text(&response, "clientSecret");
        let [_, _, authenticator] = client_secret_segments(&client_secret).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the clientSecret is not the compact serialization of a JWS: \
                 {client_secret:?}"
            )
        });

        assert!(
            client_secret.ends_with(authenticator),
            "case {case:?}: the authenticator is not the last segment of {client_secret:?}"
        );
        let decoded = decode_base64url(authenticator).unwrap_or_else(|| {
            panic!("case {case:?}: the authenticator {authenticator:?} is no base64url")
        });
        assert_eq!(
            decoded.len(),
            AUTHENTICATOR_BYTES,
            "case {case:?}: expected the MAC carried whole, got {} bytes in {authenticator:?}",
            decoded.len()
        );
        assert!(
            ::serde_json::from_slice::<Value>(&decoded).is_err(),
            "case {case:?}: the last segment states something rather than authenticating: \
             {authenticator:?}"
        );
    }
}

/// RULE (above): the claims between the header and the authenticator name the registration
/// and the window the same response reports for it, carry an identifier of their own
/// credential, and carry nothing of the metadata the request named.
#[tokio::test]
async fn every_registration_secret_carries_the_claims_of_its_own_registration() {
    let emulator = Emulator::new();
    let mut identifiers: HashSet<String> = HashSet::new();

    for (case, body) in registrations() {
        let (status, response) = emulator.post("/client/register", REGION, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {response}"
        );
        let client_id = text(&response, "clientId");
        let client_secret = text(&response, "clientSecret");

        // The claims are read with the service's own reader of the form, so this suite
        // keeps no second locator of the segment they sit in.
        let claims = client_secret_claims(&client_secret).unwrap_or_else(|| {
            panic!("case {case:?}: the clientSecret carries no claims: {client_secret:?}")
        });
        let members: BTreeSet<&str> = claims
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: the claims are no object: {claims}"))
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            members,
            CLAIM_MEMBERS.into_iter().collect::<BTreeSet<&str>>(),
            "case {case:?}: expected claims of exactly {CLAIM_MEMBERS:?}, got {claims}"
        );

        assert_eq!(
            claims["sub"].as_str(),
            Some(client_id.as_str()),
            "case {case:?}: the claims name another registration than the one answered: {claims}"
        );
        for (claim, reported) in [("iat", "clientIdIssuedAt"), ("exp", "clientSecretExpiresAt")] {
            assert_eq!(
                claims[claim].as_i64(),
                response[reported].as_i64(),
                "case {case:?}: the {claim} claim is not the {reported} the same response \
                 reports: {claims} against {response}"
            );
        }
        let identifier = claims["jti"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the jti claim is no string: {claims}"))
            .to_string();
        assert!(
            identifiers.insert(identifier.clone()),
            "case {case:?}: another credential was already issued the identifier \
             {identifier:?}"
        );

        // Nothing of the registration's metadata travels in the credential: the name a row
        // registered under is the one thing every row varies, and no part of the value
        // spells it.
        let client_name = body["clientName"].as_str().unwrap_or_default();
        assert!(
            !client_name.is_empty(),
            "case {case:?}: the row registered no name, so the case asserts nothing"
        );
        assert!(
            !claims.to_string().contains(client_name),
            "case {case:?}: the claims carry the registration's own name: {claims}"
        );
    }
}
