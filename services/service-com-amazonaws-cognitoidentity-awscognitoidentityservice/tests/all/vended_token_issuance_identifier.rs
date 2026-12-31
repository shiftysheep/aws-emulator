// SPDX-License-Identifier: CC0-1.0

//! What makes one vended OpenID Connect token one ISSUANCE of it.
//!
//! RULE under test: **every token this service vends names the issuance it is — RFC 7519
//! §4.1.7's `jti`, "a unique identifier for the JWT [...] assigned in a manner that ensures
//! that there is a negligible probability that the same value will be accidentally assigned
//! to a different data object" — so no two issuances are one value, whichever operation
//! minted them, however close together they were asked for and whichever identity they are
//! for, while everything else the two state about that identity is the same.**
//!
//! Why it matters beyond the claim: the token is what a holder presents back to this service
//! and to `sts:AssumeRoleWithWebIdentity`, and this service records what each issuance was
//! for under the token it handed out. Two issuances that are one string are one record, so a
//! client that caches, logs or revokes by the value it was given cannot tell the issuance it
//! holds from another one, and a verifier cannot either.
//!
//! The rows differ along what the rule generalises over: the operation that mints the token
//! (`GetOpenIdToken` for a guest identity and for a federated one, and
//! `GetOpenIdTokenForDeveloperIdentity` for a user the caller's own back end authenticated),
//! how many issuances one identity is asked for, and the Region whose key signs them — and
//! the issuances of one row are asked for back to back, so the window they state is the same
//! one and the identifier is the only thing that can tell them apart.
//!
//! Nothing here waits for the clock: the rows are about one identity asked for a token
//! several times, which is as fast as the calls can be made.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use crate::developer_identity_tokens::{assert_signed_header, jws_header_and_claims};
use crate::identity_pool_flow::Emulator;

/// The claim naming the issuance (RFC 7519 §4.1.7), spelled out so the wire-visible name is
/// pinned by the test rather than read back out of the code under test.
const ISSUANCE_CLAIM: &str = "jti";

/// The developer provider the pool below declares, so a developer-authenticated mint has a
/// directory to name, and the public provider it is fronted by.
const DEVELOPER_PROVIDER: &str = "login.example.issuances";
const PUBLIC_PROVIDER: &str = "graph.facebook.com";

/// Which operation a row mints with, and what it presents.
#[derive(Clone, Copy, Debug)]
enum Mint {
    /// `GetOpenIdToken` for an identity nothing authenticated.
    Guest,
    /// `GetOpenIdToken` for an identity a public provider's login proves.
    Federated,
    /// `GetOpenIdTokenForDeveloperIdentity` for a user the caller's own back end
    /// authenticated.
    Developer,
}

/// The pool a row mints in, in `region`.
async fn pool(emulator: &Emulator, region: &str, name: &str) -> String {
    let declared: Map<String, Value> = [(PUBLIC_PROVIDER.to_string(), json!("declared-app-id"))]
        .into_iter()
        .collect();
    emulator
        .ok_in(
            region,
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": true,
                "DeveloperProviderName": DEVELOPER_PROVIDER,
                "SupportedLoginProviders": declared,
            }),
        )
        .await["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId for {name}"))
        .to_string()
}

/// Ask `mint` for ONE token of the identity `row` is about, in `region`, and answer the
/// identity it was vended for with the token itself.
async fn issuance(
    emulator: &Emulator,
    case: &str,
    region: &str,
    pool_id: &str,
    mint: Mint,
    identity_id: Option<&str>,
) -> (String, String) {
    let answered = match mint {
        Mint::Guest | Mint::Federated => {
            let logins: Option<Value> = matches!(mint, Mint::Federated)
                .then(|| json!({ PUBLIC_PROVIDER: format!("an-access-token-in-{region}") }));
            // The identity the row is about: the one an earlier issuance was vended for, or a
            // fresh one for the first.
            let identity_id = match identity_id {
                Some(held) => held.to_string(),
                None => {
                    let mut request = json!({ "IdentityPoolId": pool_id });
                    if let Some(logins) = &logins {
                        request["Logins"] = logins.clone();
                    }
                    emulator.ok_in(region, "GetId", &request).await["IdentityId"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: GetId answers an IdentityId"))
                        .to_string()
                }
            };
            let mut request = json!({ "IdentityId": identity_id });
            if let Some(logins) = logins {
                request["Logins"] = logins;
            }
            emulator.ok_in(region, "GetOpenIdToken", &request).await
        }
        Mint::Developer => {
            emulator
                .ok_in(
                    region,
                    "GetOpenIdTokenForDeveloperIdentity",
                    &json!({
                        "IdentityPoolId": pool_id,
                        "Logins": { DEVELOPER_PROVIDER: format!("backend-user-in-{region}") },
                    }),
                )
                .await
        }
    };
    let identity_id = answered["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an IdentityId is answered: {answered}"))
        .to_string();
    let token = answered["Token"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a Token is answered: {answered}"))
        .to_string();
    (identity_id, token)
}

/// Whether `value` is laid out as the identifier of one issuance is: 32 hexadecimal digits in
/// RFC 4122's 8-4-4-4-12 groups, the form the `jti` of a recorded Amazon Cognito Identity
/// token carries.
fn names_one_issuance(value: &str) -> bool {
    let groups: Vec<usize> = value.split('-').map(str::len).collect();
    groups == vec![8, 4, 4, 4, 12]
        && value
            .chars()
            .all(|letter| letter == '-' || letter.is_ascii_hexdigit())
}

/// RULE: every issuance of a token names itself, so asking one identity for several tokens
/// answers several values — each with its own `jti` and with everything else it states about
/// that identity unchanged.
#[tokio::test]
async fn every_issuance_of_a_vended_token_names_itself() {
    let emulator = Emulator::new();

    // (the Region the pool is created in, how the row mints, how many issuances it asks for)
    let rows = [
        ("us-east-1", Mint::Guest, 2),
        ("us-east-1", Mint::Federated, 3),
        ("eu-west-2", Mint::Developer, 3),
        ("ap-northeast-1", Mint::Developer, 2),
    ];

    // Every identifier and every token this suite has been handed, so a value repeated across
    // rows — another identity, another pool, another Region — is caught too.
    let mut identifiers: BTreeSet<String> = BTreeSet::new();
    let mut tokens: BTreeSet<String> = BTreeSet::new();

    for (index, (region, mint, issuances)) in rows.into_iter().enumerate() {
        let case = format!("{issuances} issuances of {mint:?} in {region}");
        let pool_id = pool(&emulator, region, &format!("issuances-{index}")).await;

        let mut vended_for: Option<String> = None;
        let mut stated: Option<Value> = None;
        for ordinal in 0..issuances {
            let (identity_id, token) = issuance(
                &emulator,
                &case,
                region,
                &pool_id,
                mint,
                vended_for.as_deref(),
            )
            .await;
            // Every issuance of a row is for ONE identity: the guest and federated rows name
            // the identity the first was vended for, and the developer rows present the same
            // developer user identifier, which resolves to the identity it is registered in.
            if let Some(first) = &vended_for {
                assert_eq!(
                    &identity_id, first,
                    "case {case:?} issuance {ordinal}: expected the same identity, got \
                     {identity_id:?} after {first:?}"
                );
            }
            vended_for = Some(identity_id.clone());

            // Read out of a token that is SIGNED, so the claims are the ones this issuer
            // asserted rather than anything a caller could have written.
            let (header, claims) = jws_header_and_claims(&case, &token);
            assert_signed_header(&case, &header);

            let identifier = claims[ISSUANCE_CLAIM]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?} issuance {ordinal}: expected the issuance to name \
                         itself, got {claims}"
                    )
                })
                .to_string();
            assert!(
                names_one_issuance(&identifier),
                "case {case:?} issuance {ordinal}: expected an identifier of one issuance, got \
                 {identifier:?}"
            );
            assert!(
                identifiers.insert(identifier.clone()),
                "case {case:?} issuance {ordinal}: identifier {identifier:?} named another \
                 issuance already"
            );
            assert!(
                tokens.insert(token.clone()),
                "case {case:?} issuance {ordinal}: token {token:?} was vended already"
            );

            // And the issuance states the same thing about the identity as the one before it:
            // the identifier is what tells them apart, nothing else.
            let about = json!({
                "iss": claims["iss"],
                "aud": claims["aud"],
                "sub": claims["sub"],
                "amr": claims["amr"],
            });
            assert_eq!(
                about["sub"],
                json!(identity_id),
                "case {case:?} issuance {ordinal}: expected the identity as subject, got {claims}"
            );
            assert_eq!(
                about["aud"],
                json!(pool_id),
                "case {case:?} issuance {ordinal}: expected the pool as audience, got {claims}"
            );
            if let Some(before) = &stated {
                assert_eq!(
                    &about, before,
                    "case {case:?} issuance {ordinal}: expected the same statement about the \
                     identity, got {about} after {before}"
                );
            }
            stated = Some(about);
        }
    }
}
