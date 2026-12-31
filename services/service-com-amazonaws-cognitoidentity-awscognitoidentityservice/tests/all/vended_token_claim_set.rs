// SPDX-License-Identifier: CC0-1.0

//! The CLAIM SET of the OpenID Connect token this service vends, over the same
//! `MultiServiceRouter` the production router builds.
//!
//! RULE: a vended token is the issuer's signed STATEMENT about ONE ISSUANCE for one
//! identity, so the claims it carries are exactly the ones this issuer asserts and no
//! others: `iss` (the service's own issuer), `aud` (the identity pool), `sub` (the identity),
//! `amr` (what authenticated it), the validity window `iat`/`exp`, the issuance's own
//! identifier `jti` (RFC 7519 §4.1.7) and — for an issue that carries principal tags — the
//! tags claim those tags travel in. Nothing is added beside them. Two consequences, both
//! asserted below:
//!
//! * the claim NAMES of a vended token are that set exactly, whichever operation minted it,
//!   whatever the request named beside the identity (a longer `Logins` map, a `TokenDuration`)
//!   and whichever Region's key signed it — with the tags claim present exactly for an issue
//!   that asked for `PrincipalTags`; and
//! * two issuances for one identity are two tokens, each naming itself: asking twice answers
//!   a different value whether or not the window the two state has moved.
//!
//! Why it matters: every consumer of such a token reads its claim set — a role trust policy's
//! conditions over the published claims, a verifier checking `iss`/`aud`/`exp`, a client that
//! keys a cache on what the token says — so a member this issuer does not assert is a member
//! no consumer can be told to expect.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the one router, with every
//! call made in the Region the row names (the credential scope's Region, which is the Region a
//! pool's id is minted in).

use serde_json::{json, Map, Value};

use crate::developer_identity_tokens::{assert_signed_header, jws_header_and_claims};
use crate::identity_pool_flow::Emulator;

/// The claim names a token this service vends carries, and the only ones: the registered
/// claims of RFC 7519 §4.1 this issuer asserts (`iss`, `aud`, `sub`, `exp`, `iat`, `jti`)
/// beside the `amr` authentication-methods reference. Spelled out here, sorted, so the
/// wire-visible set is pinned by the test rather than read back out of the code under test.
const CLAIM_NAMES: &[&str] = &["amr", "aud", "exp", "iat", "iss", "jti"];

/// The claim the PRINCIPAL TAGS of an issue travel in, which a token minted for a call that
/// asked for none does not carry at all. The AWS-namespaced name, spelled out for the same
/// reason.
const TAGS_CLAIM: &str = "https://aws.amazon.com/tags";

/// The subject claim, kept out of [`CLAIM_NAMES`] only so a row can assert it names the
/// identity the call was answered for.
const SUBJECT_CLAIM: &str = "sub";

/// The issuer of an Amazon Cognito Identity OIDC token, spelled out so the wire-visible value
/// is pinned by the test.
const ISSUER: &str = "https://cognito-identity.amazonaws.com";

/// The developer provider every pool below declares, so a developer-authenticated mint has a
/// directory to name, and the public providers those pools are fronted by.
const DEVELOPER_PROVIDER: &str = "login.example.backend";
const PUBLIC_PROVIDER: &str = "graph.facebook.com";
const SECOND_PUBLIC_PROVIDER: &str = "accounts.google.com";

/// What `TokenDuration`'s own documentation gives a developer-identity token that does not
/// name one: "If you don't provide an expiration time, the token is valid for 15 minutes."
const DEFAULT_TOKEN_SECONDS: i64 = 900;

/// The window `GetOpenIdToken` mints under, from that operation's own documentation: "The
/// OpenID token is valid for 10 minutes." It models no `TokenDuration`, so every token it
/// mints carries this one.
const GET_OPEN_ID_TOKEN_SECONDS: i64 = 600;

/// Which operation a row mints its token with, and what it presents.
#[derive(Clone, Copy, Debug)]
enum Mint {
    /// `GetOpenIdToken` for a guest identity, which presents no login at all.
    Guest,
    /// `GetOpenIdToken` for an identity reached through federated logins; the value is how
    /// many of the pool's public providers the call presents.
    Federated(usize),
    /// `GetOpenIdTokenForDeveloperIdentity` for a user the caller's own back end
    /// authenticated, with the `TokenDuration` the row asks for (`None` sends none) and
    /// whether it names `PrincipalTags`.
    Developer {
        token_duration: Option<i64>,
        principal_tags: bool,
    },
}

/// Create the pool a row mints in, in `region`, and answer its `IdentityPoolId`.
async fn pool(emulator: &Emulator, region: &str, name: &str) -> String {
    let declared: Map<String, Value> = [PUBLIC_PROVIDER, SECOND_PUBLIC_PROVIDER]
        .iter()
        .map(|provider| ((*provider).to_string(), json!("declared-app-id")))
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

/// Mint one token in `region` as `mint` says, and answer it with the identity it names.
async fn minted(
    emulator: &Emulator,
    case: &str,
    region: &str,
    pool_id: &str,
    mint: Mint,
) -> (String, String) {
    let answered = match mint {
        Mint::Guest => {
            let identity_id = emulator
                .ok_in(region, "GetId", &json!({"IdentityPoolId": pool_id}))
                .await["IdentityId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: GetId answers an IdentityId"))
                .to_string();
            emulator
                .ok_in(region, "GetOpenIdToken", &json!({"IdentityId": identity_id}))
                .await
        }
        Mint::Federated(providers) => {
            let logins: Map<String, Value> = [PUBLIC_PROVIDER, SECOND_PUBLIC_PROVIDER]
                .iter()
                .take(providers)
                .map(|provider| {
                    (
                        (*provider).to_string(),
                        json!(format!("an-access-token-for-{provider}-in-{region}")),
                    )
                })
                .collect();
            let logins = Value::Object(logins);
            let identity_id = emulator
                .ok_in(
                    region,
                    "GetId",
                    &json!({"IdentityPoolId": pool_id, "Logins": &logins}),
                )
                .await["IdentityId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: GetId answers an IdentityId"))
                .to_string();
            emulator
                .ok_in(
                    region,
                    "GetOpenIdToken",
                    &json!({"IdentityId": identity_id, "Logins": logins}),
                )
                .await
        }
        Mint::Developer {
            token_duration,
            principal_tags,
        } => {
            let mut request = json!({
                "IdentityPoolId": pool_id,
                "Logins": {DEVELOPER_PROVIDER: format!("backend-user-in-{region}")},
            });
            if let Some(token_duration) = token_duration {
                request["TokenDuration"] = json!(token_duration);
            }
            if principal_tags {
                request["PrincipalTags"] = json!({"tenant": "blue"});
            }
            emulator
                .ok_in(region, "GetOpenIdTokenForDeveloperIdentity", &request)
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

/// The claim names `claims` carries, sorted.
fn claim_names(case: &str, claims: &Value) -> Vec<String> {
    let members = claims
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: a claim set is a JSON object, got {claims}"));
    let mut names: Vec<String> = members.keys().cloned().collect();
    names.sort();
    names
}

/// RULE: every vended token states the issuer's claims about one identity and one issuance of
/// it, and NO other member — no claim echoing what the request named beside the identity.
///
/// The rows differ along what the rule generalises over: the operation that mints the token,
/// how many logins the call presents, the `TokenDuration` asked for (absent, and each
/// published bound of the modelled `range 1..86400`), whether `PrincipalTags` are named, and
/// the Region whose key signs it.
#[tokio::test]
async fn a_vended_token_states_the_issuers_claims_and_no_other_member() {
    let emulator = Emulator::new();

    // (the Region the pool is created in, how the row mints)
    let rows = [
        ("us-east-1", Mint::Guest),
        ("us-east-1", Mint::Federated(1)),
        ("eu-west-2", Mint::Federated(2)),
        (
            "eu-west-2",
            Mint::Developer {
                token_duration: None,
                principal_tags: false,
            },
        ),
        (
            "ap-northeast-1",
            Mint::Developer {
                // The lowest value `TokenDuration` admits (`range 1..86400`).
                token_duration: Some(1),
                principal_tags: false,
            },
        ),
        (
            "ap-northeast-1",
            Mint::Developer {
                // And the highest.
                token_duration: Some(86_400),
                principal_tags: true,
            },
        ),
    ];

    let mut registered_names: Vec<String> = CLAIM_NAMES
        .iter()
        .map(|name| (*name).to_string())
        .chain([SUBJECT_CLAIM.to_string()])
        .collect();
    registered_names.sort();

    for (index, (region, mint)) in rows.into_iter().enumerate() {
        let case = format!("{mint:?} in {region}");
        let pool_id = pool(&emulator, region, &format!("claim-set-{index}")).await;
        let (identity_id, token) = minted(&emulator, &case, region, &pool_id, mint).await;

        // The form and the SIGNATURE of the token are asserted by the shared reading, so a
        // claim set is only read out of a token that verifies against the published key.
        let (header, claims) = jws_header_and_claims(&case, &token);
        assert_signed_header(&case, &header);

        // The tags claim is carried by exactly the issue that asked for principal tags, and by
        // no other.
        let mut expected_names = registered_names.clone();
        if matches!(
            mint,
            Mint::Developer {
                principal_tags: true,
                ..
            }
        ) {
            expected_names.push(TAGS_CLAIM.to_string());
            expected_names.sort();
        }
        assert_eq!(
            claim_names(&case, &claims),
            expected_names,
            "case {case:?}: expected exactly the issuer's claims, got {claims}"
        );
        assert_eq!(
            claims["iss"],
            json!(ISSUER),
            "case {case:?}: expected issuer {ISSUER}, got {claims}"
        );
        assert_eq!(
            claims["aud"],
            json!(pool_id),
            "case {case:?}: expected the pool as audience, got {claims}"
        );
        assert_eq!(
            claims[SUBJECT_CLAIM],
            json!(identity_id),
            "case {case:?}: expected the identity as subject, got {claims}"
        );
        assert!(
            claims["amr"]
                .as_array()
                .is_some_and(|methods| !methods.is_empty()),
            "case {case:?}: expected the authentication methods, got {claims}"
        );
        let issued_at = claims["iat"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: iat is a number, got {claims}"));
        let expires_at = claims["exp"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: exp is a number, got {claims}"));
        let expected_window = match mint {
            Mint::Developer { token_duration, .. } => {
                token_duration.unwrap_or(DEFAULT_TOKEN_SECONDS)
            }
            Mint::Guest | Mint::Federated(_) => GET_OPEN_ID_TOKEN_SECONDS,
        };
        assert_eq!(
            expires_at - issued_at,
            expected_window,
            "case {case:?}: expected the documented window of the operation that minted it, \
             got {claims}"
        );
    }
}

/// RULE: an issuance NAMES ITSELF, so asking twice for one identity answers two different
/// tokens — whether or not the window the two state has moved — while everything else they
/// state about that identity is the same.
///
/// The rows differ along the operation that mints the token and the Region it is minted in,
/// the two things a second issuance of one identity can vary by.
#[tokio::test]
async fn two_issuances_of_one_identity_are_two_tokens_each_naming_itself() {
    let emulator = Emulator::new();

    for (index, (region, mint)) in [
        ("us-east-1", Mint::Guest),
        ("us-west-2", Mint::Federated(1)),
        (
            "us-west-2",
            Mint::Developer {
                token_duration: None,
                principal_tags: false,
            },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let case = format!("two issuances for {mint:?} in {region}");
        let pool_id = pool(&emulator, region, &format!("re-issue-{index}")).await;
        let (identity_id, first) = minted(&emulator, &case, region, &pool_id, mint).await;

        // The SECOND issuance is asked for the identity the first was answered for: a guest
        // mint resolves it by the id it was answered, and the other two by the very logins
        // the first presented, so both rows state the same claims about one identity.
        let again = match mint {
            Mint::Guest => {
                emulator
                    .ok_in(region, "GetOpenIdToken", &json!({"IdentityId": identity_id}))
                    .await
            }
            _ => {
                let (resolved, token) = minted(&emulator, &case, region, &pool_id, mint).await;
                assert_eq!(
                    resolved, identity_id,
                    "case {case:?}: expected the same identity to be resolved, got \
                     {resolved:?} after {identity_id:?}"
                );
                json!({"IdentityId": resolved, "Token": token})
            }
        };
        let second = again["Token"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a Token is answered: {again}"))
            .to_string();

        let (_, first_claims) = jws_header_and_claims(&case, &first);
        let (_, second_claims) = jws_header_and_claims(&case, &second);
        assert_ne!(
            first, second,
            "case {case:?}: expected two issuances to be two tokens, got {first:?} twice"
        );
        assert_ne!(
            first_claims["jti"], second_claims["jti"],
            "case {case:?}: expected each issuance to name itself, got {second_claims} after \
             {first_claims}"
        );
        assert_eq!(
            (
                &second_claims["iss"],
                &second_claims["aud"],
                &second_claims[SUBJECT_CLAIM],
                &second_claims["amr"]
            ),
            (
                &first_claims["iss"],
                &first_claims["aud"],
                &first_claims[SUBJECT_CLAIM],
                &first_claims["amr"]
            ),
            "case {case:?}: expected a re-issue to state the same identity, got {second_claims} \
             after {first_claims}"
        );
        assert_eq!(
            claim_names(&case, &second_claims),
            claim_names(&case, &first_claims),
            "case {case:?}: expected a re-issue to state the same claims, got {second_claims} \
             after {first_claims}"
        );
    }
}
