// SPDX-License-Identifier: CC0-1.0

//! The `JWT` authorizer, as the `execute-api` data plane evaluates it for one invoke.
//!
//! `Method$authorizationType` gives `JWT` "for using a JWT authorizer", and the `Authorizer`
//! the method names carries the whole of what such an authorizer decides a call by — its
//! `jwtConfiguration` ([`crate::state::jwt_authorizer`]), whose members each say what a token
//! they admit looks like:
//!
//! * `issuers[].issuer` — "the OpenID Connect (OIDC) issuer URL …. It must exactly match the
//!   `iss` claim of the token" (`JwtIssuerInput$issuer`), so the trusted issuer a presented
//!   token is judged under is the one its own `iss` names, matched as the base URI it is — and,
//!   for a provider THIS EMULATOR itself serves, under any of the names that provider publishes
//!   its documents by, because such a provider answers at every address this emulator is reached
//!   at while minting its tokens under one `iss` ([`trusted_issuer`]);
//! * `defaultAlgorithms` — "the signing algorithms that the authorizer accepts, applied to
//!   every issuer" (`JwtConfigurationInput$defaultAlgorithms`), which is the `alg` the token
//!   was signed under;
//! * `issuers[].audiences` — "the audiences that the issuer can issue tokens for …. The
//!   token's `aud` claim must contain at least one of these values"
//!   (`JwtIssuerInput$audiences`);
//! * `issuers[].additionalClaims` — "the additional claim rules for this issuer", each
//!   naming a claim that must be present when `required` is set ("when `true`, the token must
//!   contain the claim", `JwtAdditionalClaim$required`) and whose accepted value, where the
//!   rule names one, the claim has to equal: "when a value is specified, the claim must match
//!   it exactly, and the match is case-sensitive. When no value is specified, the claim only
//!   has to be present" (`JwtAdditionalClaim$expectedValues`).
//!
//! Like the `COGNITO_USER_POOLS` authorizer beside it ([`super::cognito_user_pools`]) — and
//! unlike a Lambda authorizer, whose verdict is a function's return value — this one is a
//! FUNCTION OF THE TOKEN AND OF THE DECLARATION, so it is computed here in full and in the
//! order a gate can decide it: the value has to BE a signed token
//! ([`::service_common::jwt::read`], which also refuses the unsecured form nothing signed),
//! its `iss` has to name a trusted issuer, its `alg` has to be one the authorizer accepts, its
//! SIGNATURE has to check out against the key set that issuer publishes
//! ([`::service_common::jwt::verify`], the RFC 7515 §5.2 check), it has to be inside its own
//! validity window (RFC 7519 §4.1.4/§4.1.5) and to name a declared audience — and only then
//! are the issuer's own claim rules applied.
//!
//! The SIGNATURE clause is decided against the key set the trusted issuer publishes, which this
//! process resolves for the issuers it SERVES itself
//! ([`crate::state::jwt_issuer_keys::published_key_set`] reads the user pool publishing one).
//! Nothing is fetched off the host, so an issuer this emulator does not serve publishes no key
//! set this process can read — and a token claiming such an issuer is REFUSED rather than
//! admitted on its unverified claims: every claim of a token nothing checked is a value its
//! sender wrote, so admitting one would let any self-minted value through the gate. The clause
//! fails closed.
//!
//! WHICH refusal a token earns is the class the failed clause belongs to ([`Refusal`]): a value
//! that authenticated nobody is the `401` of the `UNAUTHORIZED` gateway response, a value
//! claiming a trusted issuer that the issuer never signed is the `403` of the `ACCESS_DENIED`
//! one, and a token that DID authenticate and merely fails one of the issuer's claim rules is
//! that same `403` — the split the method's own authorization makes everywhere else on this
//! plane ([`super::method_authorization`]), and the only signal a client has for "present a
//! credential" against "this credential may not make this call".
//!
//! Nothing here is written: the issuer's record is READ for the key set it publishes, and a
//! token is not consumed by being presented.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::service_common::jwt;

use crate::ops::types::JwtAdditionalClaim;
use crate::state::jwt_authorizer::{JwtConfigurationEntry, JwtIssuerEntry};

/// What a `JWT` authorizer made of the token the request presented.
#[derive(Debug)]
pub(super) enum Decision {
    /// The token meets every clause of the declaration: the call is authorized, and these are
    /// the claims the integration sees, each under the `$context` member path a mapping
    /// template reads it by.
    Authorized(BTreeMap<String, String>),
    /// The token is not one this authorizer admits: the CLASS of refusal the request earns,
    /// and the reason — which is logged, never answered, because what the caller is told about
    /// a token it presented is the refusal's own sentence and nothing about the token.
    Refused(Refusal, String),
}

/// Which refusal a token this authorizer does not admit earns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    /// Nothing the authorizer could accept was presented: a value that is not a signed token,
    /// an issuer it does not trust, an algorithm it does not accept, a window that cannot be
    /// read or has not begun, or an audience the issuer does not issue tokens for. The request
    /// authenticated nobody.
    Unauthorized,
    /// The presented token is one the issuer signed whose own `exp` has passed: a credential
    /// that was one, and is not one now, whose holder's remedy is to obtain another.
    Expired,
    /// The presented value claims a TRUSTED issuer and its signature was not checked out against
    /// that issuer's published key set: either it does not verify — a value presenting itself as
    /// a credential the issuer never signed — or that key set is one this process cannot read,
    /// so nothing verified the token at all. Either way the value authenticated nobody and no
    /// authorization was evaluated for it.
    /// The same class the user-pool authorizer places such a value in
    /// ([`super::cognito_user_pools::Refusal::Unverified`]), this being a reading of the token.
    Unverified,
    /// The token authenticated, and one of the issuer's additional claim rules is not met: a
    /// claim the rule requires that the token does not carry, or one whose value is not the
    /// accepted one. The caller is identified and this call is not one its token allows.
    ClaimRuleUnmet,
}

/// What `configuration` makes of `presented` at `now`, reading the key set a trusted issuer
/// this process serves publishes from `engine`.
///
/// LOCK ORDER: this takes the user-pool service's state lock and nothing else, as
/// [`super::cognito_user_pools::evaluate`] does.
pub(super) fn evaluate<Eng: Send + Sync + 'static>(
    engine: &Eng,
    configuration: &JwtConfigurationEntry,
    presented: &str,
    now: SystemTime,
) -> Decision {
    // A presentation prefix is not part of the token: a bearer token travelling in
    // `Authorization` carries the RFC 6750 scheme in front of it, which the shared reader
    // strips in whatever case the scheme was written.
    let token = jwt::without_bearer_scheme(presented.trim());
    let read = match jwt::read(token) {
        Ok(read) => read,
        Err(defect) => {
            return refused(
                Refusal::Unauthorized,
                format!("the presented value is not a token: {defect}"),
            )
        }
    };
    let Some(claimed) = read.claim_str(jwt::ISSUER_CLAIM) else {
        return refused(
            Refusal::Unauthorized,
            "the presented token names no issuer".to_string(),
        );
    };
    let Some(trusted) = trusted_issuer(engine, configuration, claimed) else {
        return refused(
            Refusal::Unauthorized,
            "the presented token's issuer is none this authorizer trusts".to_string(),
        );
    };
    // "The signing algorithms that the authorizer accepts, applied to every issuer": a token
    // signed under any other algorithm is one this authorizer verifies no signature of.
    if !configuration
        .default_algorithms
        .iter()
        .any(|algorithm| algorithm == &read.algorithm)
    {
        return refused(
            Refusal::Unauthorized,
            "the presented token is signed under an algorithm this authorizer does not accept"
                .to_string(),
        );
    }
    // The signature over the token's own encoded bytes, against the key its header names in the
    // set the trusted issuer publishes. Every claim below is read only off a token the issuer
    // really signed, so an issuer whose key set this process cannot read refuses the token here
    // rather than leaving the clause undecided (see the module header).
    let Some(key_set) = crate::state::jwt_issuer_keys::published_key_set(engine, &trusted.issuer)
    else {
        return refused(
            Refusal::Unverified,
            "the trusted issuer publishes no key set this process can read, so nothing verified \
             the presented token"
                .to_string(),
        );
    };
    if let Err(defect) = jwt::verify(token, &key_set) {
        return refused(
            Refusal::Unverified,
            format!("the presented token is not one its issuer signed: {defect}"),
        );
    }
    // Its own validity window, through the shared reading of RFC 7519 §4.1.4/§4.1.5.
    if let Some(defect) = read.outside_window(now) {
        return refused(
            window_refusal(defect),
            format!("the presented token is outside its window: {defect}"),
        );
    }
    // "The token's `aud` claim must contain at least one of these values" — read through the
    // shared reading of both audience spellings ([`jwt::CompactJws::audiences`]), so an access
    // token naming its client where an identity token writes `aud` is matched the same way.
    let audiences = read.audiences();
    if !trusted
        .audiences
        .iter()
        .any(|audience| audiences.contains(&audience.as_str()))
    {
        return refused(
            Refusal::Unauthorized,
            "the presented token names none of the audiences this issuer issues tokens for"
                .to_string(),
        );
    }
    if let Some(unmet) = unmet_claim_rule(&trusted.additional_claims, &read) {
        return refused(Refusal::ClaimRuleUnmet, unmet);
    }
    Decision::Authorized(super::method_authorization::published_claims(&read))
}

/// A refusal of `class`, for the log line the data plane writes before answering.
fn refused(class: Refusal, reason: String) -> Decision {
    Decision::Refused(class, reason)
}

/// The declared issuer whose `issuer` the token's `iss` names, or `None` when the token names
/// none of them.
///
/// "It must exactly match the `iss` claim of the token": the comparison is of the two URLs as
/// written, with only the trailing slash that names the same base URI (RFC 3986 §6.2.3) and the
/// surrounding whitespace of a presented claim set aside. Nothing else about either is
/// normalised, because the declaration is the very string the issuer's own discovery document
/// has to name itself by.
///
/// A declaration names an identity PROVIDER, though, and not a string — and a provider THIS
/// EMULATOR serves answers at every address this emulator is reached at, so one provider has
/// more than one name: the form AWS documents, which a relying party composes from the Region
/// and the provider's id; the emulator address a client dialled it at; and the one `iss` it
/// mints its tokens under, which is the discovery root a verifier reads its key set from. Each
/// names ONE provider, and only the service that owns it can say so, so that is where the
/// question is asked ([`same_served_provider`]) rather than from a second reading of an issuer
/// URL written here. A provider this emulator serves nothing for has no other name to learn,
/// and the clause stays the comparison of the one value the declaration holds.
fn trusted_issuer<'c, Eng: Send + Sync + 'static>(
    engine: &Eng,
    configuration: &'c JwtConfigurationEntry,
    claimed: &str,
) -> Option<&'c JwtIssuerEntry> {
    let presented = claimed.trim().trim_end_matches('/');
    configuration.issuers.iter().find(|issuer| {
        issuer.issuer.trim_end_matches('/') == presented
            || same_served_provider(engine, claimed, &issuer.issuer)
    })
}

/// Whether `claimed` and `declared` are two names of ONE identity provider this emulator itself
/// serves.
///
/// The providers it serves are the user pools of the emulated user-pool service, and only a
/// pool can say which spellings of its issuer name it: it answers for the `iss` it mints under,
/// for the provider name AWS's documentation gives it and for an address of this emulator it is
/// reached at. The question is asked of that service, in this same engine, exactly as the
/// declaration's key set is read from it
/// ([`crate::state::jwt_issuer_keys::published_key_set`]).
///
/// Nothing is written: the pool is READ for the issuers it publishes.
///
/// LOCK ORDER: this takes the user-pool service's state lock and nothing else, the order the
/// rest of this evaluation takes.
fn same_served_provider<Eng: Send + Sync + 'static>(
    engine: &Eng,
    claimed: &str,
    declared: &str,
) -> bool {
    ::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::
        same_pool_issuer(engine, claimed, declared)
}

/// The refusal a token outside its own validity window earns.
///
/// A token whose `exp` has PASSED is the one failure of this rule a holder can tell from the
/// refusal, so that class carries the sentence this endpoint words an expired token with
/// ([`super::EXPIRED_IDENTITY_TOKEN`]); the other two readings — a token naming no `exp` at
/// all, and one whose window has not begun — are values that authenticate nobody at this
/// instant. The same reading the user-pool authorizer applies
/// ([`super::cognito_user_pools`]), because it is a reading of the TOKEN and not of the
/// authorizer that holds it.
fn window_refusal(defect: jwt::WindowDefect) -> Refusal {
    match defect {
        jwt::WindowDefect::Expired => Refusal::Expired,
        jwt::WindowDefect::NoExpiry | jwt::WindowDefect::NotYetValid => Refusal::Unauthorized,
    }
}

/// Why the token does not meet one of the issuer's additional claim rules, or `None` when it
/// meets every one of them — including when the issuer declares none.
///
/// The rules are read in the order they were declared, so one state answers with the same rule
/// whichever request asked. Each is its own member's sentence:
///
/// * a rule whose `required` is set is unmet by a token carrying no such claim at all ("when
///   `true`, the token must contain the claim"); one that is not required is met by such a
///   token, since the rule only constrains a claim the token does carry;
/// * a rule naming an accepted value is met only by a claim EQUAL to it — "the claim must match
///   it exactly, and the match is case-sensitive" — and the claim's `format` names the form
///   that value takes, whose one modelled value is a single string (`JwtClaimFormat`), so a
///   claim carrying anything but a string equals no accepted value;
/// * a rule naming no accepted value is met by the claim's PRESENCE, whatever it carries
///   ("when no value is specified, the claim only has to be present").
fn unmet_claim_rule(rules: &[JwtAdditionalClaim], token: &jwt::CompactJws) -> Option<String> {
    for rule in rules {
        let Some(claimed) = token.claims.get(&rule.claim_name) else {
            if rule.required {
                return Some(format!(
                    "the presented token carries no {} claim, which this issuer requires",
                    rule.claim_name
                ));
            }
            continue;
        };
        let Some(accepted) = rule
            .expected_values
            .as_ref()
            .filter(|accepted| !accepted.is_empty())
        else {
            continue;
        };
        let matched = claimed
            .as_str()
            .is_some_and(|value| accepted.iter().any(|expected| expected == value));
        if !matched {
            return Some(format!(
                "the presented token's {} claim is not a value this issuer accepts",
                rule.claim_name
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    //! The rules this module owns, over a token built here. What a deployed stage SERVES for a
    //! `JWT`-authorized method is pinned end to end in
    //! `tests/all/stage_jwt_authorizer_serves_a_conforming_token.rs`.

    use super::*;

    use ::serde_json::{json, Value};

    /// A compact JWS over `claims`, signed under `algorithm` (no function under test here
    /// checks the signature: the key set of an issuer this process does not serve resolves
    /// nowhere, which is the clause the module header leaves undecided).
    fn token(algorithm: &str, claims: Value) -> jwt::CompactJws {
        let encoded = format!(
            "{}.{}.c2lnbmF0dXJl",
            jwt::encode_base64url(json!({ "alg": algorithm, "kid": "k" }).to_string().as_bytes()),
            jwt::encode_base64url(claims.to_string().as_bytes())
        );
        jwt::read(&encoded).expect("the test builds a well-formed compact JWS")
    }

    /// A claim rule over `claim_name`, as a declaration carries one.
    fn rule(claim_name: &str, required: bool, expected_values: Option<&[&str]>) -> JwtAdditionalClaim {
        JwtAdditionalClaim {
            claim_name: claim_name.to_string(),
            // The one value `JwtClaimFormat` accepts.
            format: "SINGLE_STRING".to_string(),
            required,
            expected_values: expected_values
                .map(|values| values.iter().map(|value| (*value).to_string()).collect()),
        }
    }

    /// RULE: a trusted issuer is the declared one whose URL the token's `iss` names, compared
    /// as the base URI it is.
    ///
    /// None of these issuers is a provider this emulator serves, so none of them has a second
    /// name to learn and the clause is the comparison of the two values; that a declaration
    /// naming a provider this emulator DOES serve admits every name of it is pinned end to end
    /// in `tests/all/stage_jwt_authorizer_trusts_a_served_issuer_by_either_name.rs`.
    #[test]
    fn the_trusted_issuer_is_the_one_the_token_names() {
        let engine = ::engine::InMemoryEngine::new();
        let configuration = JwtConfigurationEntry {
            issuers: vec![
                JwtIssuerEntry {
                    issuer: "https://one.example.com/tenant".to_string(),
                    audiences: vec!["api".to_string()],
                    additional_claims: Vec::new(),
                },
                JwtIssuerEntry {
                    issuer: "https://two.example.com".to_string(),
                    audiences: vec!["web".to_string()],
                    additional_claims: Vec::new(),
                },
            ],
            default_algorithms: vec!["RS256".to_string()],
        };
        // Rows differ along which declared issuer the claim names, how it is spelled and
        // whether it names one at all.
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the first declared issuer",
                "https://one.example.com/tenant",
                Some("https://one.example.com/tenant"),
            ),
            (
                "the second declared issuer",
                "https://two.example.com",
                Some("https://two.example.com"),
            ),
            (
                "the same base URI with a trailing slash",
                "https://two.example.com/",
                Some("https://two.example.com"),
            ),
            (
                "the claim with surrounding whitespace",
                "  https://two.example.com  ",
                Some("https://two.example.com"),
            ),
            (
                "a longer path under a declared issuer",
                "https://one.example.com/tenant/other",
                None,
            ),
            ("another host", "https://three.example.com", None),
            (
                "the same host at another scheme",
                "http://two.example.com",
                None,
            ),
            ("no URL at all", "two.example.com", None),
        ];
        for (case, claimed, expected) in rows {
            let found = trusted_issuer(&engine, &configuration, claimed);
            let reported = found.map(|issuer| issuer.issuer.as_str());
            assert_eq!(
                reported, *expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: a required claim must be present, an accepted value must be matched exactly, and
    /// a rule naming no value is met by the claim's presence alone.
    #[test]
    fn a_claim_rule_is_met_by_presence_or_by_an_exact_value() {
        // Rows differ along what the rule declares (required or not, a value or none) and
        // along what the token carries for it (the value, another value, another case, a
        // non-string, nothing).
        let rows: &[(&str, JwtAdditionalClaim, Value, bool)] = &[
            (
                "a required claim the token carries with the accepted value",
                rule("token_use", true, Some(&["id"])),
                json!({ "token_use": "id" }),
                true,
            ),
            (
                "a required claim the token carries with another value",
                rule("token_use", true, Some(&["access"])),
                json!({ "token_use": "id" }),
                false,
            ),
            (
                "a value differing only in case, which is not an exact match",
                rule("token_use", true, Some(&["ID"])),
                json!({ "token_use": "id" }),
                false,
            ),
            (
                "a required claim the token does not carry",
                rule("tenant", true, Some(&["acme"])),
                json!({ "token_use": "id" }),
                false,
            ),
            (
                "an optional claim the token does not carry",
                rule("tenant", false, Some(&["acme"])),
                json!({ "token_use": "id" }),
                true,
            ),
            (
                "an optional claim the token carries with another value",
                rule("tenant", false, Some(&["acme"])),
                json!({ "tenant": "other" }),
                false,
            ),
            (
                "a rule naming no accepted value, met by presence",
                rule("tenant", true, None),
                json!({ "tenant": "whatever" }),
                true,
            ),
            (
                "a rule naming an empty list of accepted values, met by presence",
                rule("tenant", true, Some(&[])),
                json!({ "tenant": "whatever" }),
                true,
            ),
            (
                "a claim carrying a number where a single string is accepted",
                rule("tenant", true, Some(&["7"])),
                json!({ "tenant": 7 }),
                false,
            ),
            (
                "a claim carrying a list where a single string is accepted",
                rule("tenant", true, Some(&["acme"])),
                json!({ "tenant": ["acme"] }),
                false,
            ),
        ];
        for (case, rule, claims, met) in rows {
            let unmet = unmet_claim_rule(::std::slice::from_ref(rule), &token("RS256", claims.clone()));
            assert_eq!(
                unmet.is_none(),
                *met,
                "case {case:?}: expected met={met}, got {unmet:?}"
            );
        }
        // And an issuer declaring no rule at all has nothing a token could fail.
        let unmet = unmet_claim_rule(&[], &token("RS256", json!({ "sub": "u" })));
        assert!(
            unmet.is_none(),
            "case \"no rule at all\": there is nothing to meet, got {unmet:?}"
        );
    }

    /// RULE: only an elapsed `exp` is the expired-token class; every other reading of the
    /// window presents no credential.
    #[test]
    fn only_an_elapsed_expiry_is_refused_as_an_expired_token() {
        let rows: &[(&str, jwt::WindowDefect, Refusal)] = &[
            (
                "an expiry that has passed",
                jwt::WindowDefect::Expired,
                Refusal::Expired,
            ),
            (
                "no expiry at all",
                jwt::WindowDefect::NoExpiry,
                Refusal::Unauthorized,
            ),
            (
                "a window that has not begun",
                jwt::WindowDefect::NotYetValid,
                Refusal::Unauthorized,
            ),
        ];
        for (case, defect, expected) in rows {
            let actual = window_refusal(*defect);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the clauses a presented token is judged by are applied in order, and the refusal it
    /// earns is the class of the clause that failed — an issuer the authorizer does not trust and
    /// an algorithm it does not accept authenticated nobody, and a token claiming a trusted issuer
    /// whose key set this process cannot read is refused rather than admitted on claims nothing
    /// verified.
    ///
    /// Every clause BEYOND the signature is pinned where a token can really be verified: against
    /// an issuer this emulator serves, in
    /// `tests/all/stage_jwt_authorizer_serves_a_conforming_token.rs`. Here no issuer publishes a
    /// key set at all, which is what makes the fail-closed clause observable.
    #[test]
    fn the_clauses_are_applied_in_order_and_an_unverifiable_token_is_refused() {
        let engine = ::engine::InMemoryEngine::new();
        let now = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_700_000_000);
        let configuration = |algorithms: &[&str]| JwtConfigurationEntry {
            issuers: vec![JwtIssuerEntry {
                // An issuer this emulator serves no key set for: nothing here can verify a token
                // claiming it, which the rows below are about.
                issuer: "https://issuer.example.com/tenant".to_string(),
                audiences: vec!["api".to_string(), "cli".to_string()],
                additional_claims: vec![rule("token_use", true, Some(&["id"]))],
            }],
            default_algorithms: algorithms
                .iter()
                .map(|algorithm| (*algorithm).to_string())
                .collect(),
        };
        let conforming = json!({
            "iss": "https://issuer.example.com/tenant",
            "aud": "api",
            "exp": 1_700_000_600_i64,
            "token_use": "id",
            "sub": "user-1",
        });
        let mut other_issuer = conforming.clone();
        other_issuer["iss"] = json!("https://elsewhere.example.com");
        let mut no_issuer = conforming.clone();
        if let Some(members) = no_issuer.as_object_mut() {
            members.remove("iss");
        }
        let mut expired = conforming.clone();
        expired["exp"] = json!(1_699_999_000_i64);
        // One row: the case, the accepted algorithms, the algorithm the token is signed under,
        // its claims, and the refusal it earns.
        type Row<'c> = (
            &'static str,
            &'static [&'static str],
            &'static str,
            &'c Value,
            Refusal,
        );
        let rows: &[Row<'_>] = &[
            (
                "a token of a trusted issuer whose key set this process cannot read",
                &["RS256"],
                "RS256",
                &conforming,
                Refusal::Unverified,
            ),
            (
                "the same token where the authorizer accepts two algorithms",
                &["ES256", "RS256"],
                "RS256",
                &conforming,
                Refusal::Unverified,
            ),
            (
                "the same token whose own exp has passed, which the signature clause precedes",
                &["RS256"],
                "RS256",
                &expired,
                Refusal::Unverified,
            ),
            (
                "an issuer the authorizer does not trust",
                &["RS256"],
                "RS256",
                &other_issuer,
                Refusal::Unauthorized,
            ),
            (
                "a token naming no issuer at all",
                &["RS256"],
                "RS256",
                &no_issuer,
                Refusal::Unauthorized,
            ),
            (
                "an algorithm the authorizer does not accept",
                &["ES256"],
                "RS256",
                &conforming,
                Refusal::Unauthorized,
            ),
        ];
        for (case, algorithms, algorithm, claims, expected) in rows {
            let header = jwt::encode_base64url(
                json!({ "alg": algorithm, "kid": "k" }).to_string().as_bytes(),
            );
            let presented = format!(
                "Bearer {header}.{}.c2lnbmF0dXJl",
                jwt::encode_base64url(claims.to_string().as_bytes())
            );
            let decided = evaluate(&engine, &configuration(algorithms), &presented, now);
            let class = match &decided {
                Decision::Authorized(_) => None,
                Decision::Refused(class, _) => Some(*class),
            };
            assert_eq!(
                class,
                Some(*expected),
                "case {case:?}: expected {expected:?}, got {decided:?}"
            );
        }
        // A value that is not a token at all presents no credential, whatever it says.
        let decided = evaluate(&engine, &configuration(&["RS256"]), "Bearer not-a-token", now);
        assert!(
            matches!(decided, Decision::Refused(Refusal::Unauthorized, _)),
            "case \"a value that is not a token\": got {decided:?}"
        );
    }
}
