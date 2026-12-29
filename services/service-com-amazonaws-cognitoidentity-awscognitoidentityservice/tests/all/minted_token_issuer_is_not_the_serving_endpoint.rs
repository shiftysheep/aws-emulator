// SPDX-License-Identifier: CC0-1.0

//! WHO a minted OpenID Connect token is MATCHED BY, against WHERE the mint was reached.
//!
//! RULE: the identifier Amazon Cognito Identity's token issuer is KNOWN BY is the FEDERATED
//! PROVIDER NAME this service is documented under — fixed text, no part of which comes from the
//! address the issuing request reached the endpoint at — so it is the same value in every
//! environment: the `Provider` the Security Token Service reports for the session a minted
//! token is exchanged for (`AssumeRoleWithWebIdentityResponse$Provider`), which is also the
//! `Principal.Federated` of the role trust policy that accepts the token and the prefix of the
//! `:aud` / `:amr` condition keys that policy is written against. It is a NAME and not an
//! address, so it is not the authority a holder of the token dereferences for the signing key
//! — that is the address this emulator answers on, which the token's own `iss` claim announces.
//!
//! Why it matters: a relying party, an IAM trust policy and a client that correlates its
//! session with the provider it configured all hold that one name. A provider identifier built
//! from whatever address the mint was dialled at matches none of them, and the same federation
//! would be reported under as many names as there are endpoints the pool is reached at.
//!
//! WHERE a holder of the token dereferences the issuer that token names is the other half, and
//! it is an address of this emulator rather than this name — the sibling suite
//! `crate::minted_token_issuer_is_served_by_this_emulator` is that rule, and the fixture
//! helpers (the addresses, the mints and the call that states an address) are shared with it
//! rather than written twice.
//!
//! The rows differ along what the rule generalises over: the ADDRESS the issuing request is
//! sent to (a loopback endpoint with a port, an IPv6 literal endpoint, a name under the
//! loopback zone, this service's own regional endpoint host, and no address at all) and the
//! operation that mints the token (`GetOpenIdTokenForDeveloperIdentity`, `GetOpenIdToken` for
//! a federated login, `GetOpenIdToken` for a guest identity). Where the token is minted and
//! what authenticated the identity are the two things the reported provider could wrongly be
//! derived from; neither moves it.
//!
//! The harness is `vended_role_session`'s: this service and the Security Token Service on ONE
//! shared engine behind the same `MultiServiceRouter` the production router builds, so the
//! provider the exchange reports is resolved by the service that reports it.

use crate::developer_identity_tokens::jws_header_and_claims;
use crate::minted_token_issuer_is_served_by_this_emulator::{
    addresses, minted, minting_pool, Address, Mint, DOCUMENTED_ISSUER, SESSION_NAME,
};
use crate::redeemed_token_methods::assume_role_with_web_identity;
use crate::vended_role_session::{element, trust_policy, Emulator};

/// RULE: the provider a minted token's exchange reports is this service's documented name,
/// whatever address the mint was reached at and whichever operation minted it — it is not read
/// off the issuer that very token announces, which is the address of this emulator the mint was
/// reached at, and the exchange reports the federation THIS token stands for.
#[tokio::test]
async fn the_provider_a_minted_token_is_matched_by_is_never_the_serving_address() {
    // The name every consumer matches a token of this service by: the documented issuer
    // without its URL scheme, which is the form a trust policy and a condition key spell it in.
    let documented_provider = DOCUMENTED_ISSUER.trim_start_matches("https://").to_string();
    let emulator = Emulator::new();
    let pool_id = minting_pool(&emulator, "provider-agreement").await;
    // The role every exchange below is made for: its trust policy admits the Cognito Identity
    // principal for this one pool, which is the document written against that provider name.
    let role_arn = emulator.seed_role("provider-agreement", Some(trust_policy(&pool_id)));

    for (index, address) in addresses().into_iter().enumerate() {
        let Address {
            case,
            authority,
            host,
            issuer: announced_by_this_address,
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

            let (status, body) =
                assume_role_with_web_identity(&emulator, &role_arn, SESSION_NAME, &token).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the role admits this pool's users, so the exchange must be \
                 served, got {status} with {body}"
            );
            let provider = element(&body, "Provider");
            assert_eq!(
                provider, documented_provider,
                "case {case:?}: expected the documented federated-provider name, got \
                 {provider:?}"
            );
            // The provider the exchange reports is this service's NAME, and the issuer the
            // token announces is the ADDRESS its holder dereferences: the reported name is the
            // documented one even where the two differ, so nothing read it off the token.
            let (_, claims) = jws_header_and_claims(&case, &token);
            let announced = claims["iss"].as_str().unwrap_or_default();
            assert_eq!(
                announced, announced_by_this_address,
                "case {case:?}: expected the token to announce the issuer \
                 {announced_by_this_address:?} it is dereferenced at, got {announced:?}"
            );
            if let Some(host) = host.filter(|host| !documented_provider.contains(*host)) {
                assert!(
                    !provider.contains(host),
                    "case {case:?}: no part of the address the mint was reached at belongs in \
                     the reported provider, got {provider:?} for {host:?}"
                );
            }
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
