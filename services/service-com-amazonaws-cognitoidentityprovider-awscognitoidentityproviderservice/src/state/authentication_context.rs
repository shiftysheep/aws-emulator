// SPDX-License-Identifier: CC0-1.0

//! What AUTHENTICATED one sign-in, as the identity token it mints states it: the
//! authentication methods the sign-in performed and the authentication context class
//! those methods satisfy.
//!
//! An identity token "contains claims about the identity of the authenticated user"
//! (`AuthenticationResultType.IdToken` in this service's model), and two of those claims
//! are about the AUTHENTICATION itself rather than about the user:
//!
//! * `amr` — which methods authenticated this sign-in, as the references RFC 8176 §2
//!   registers for them ([`PASSWORD_METHOD`] and the three beside it), so a relying
//!   party reads "a password was verified" off the token rather than guessing it;
//! * `acr` — the authentication context class those methods satisfy. "Amazon Cognito
//!   defines four fixed authentication context class reference (ACR) levels that
//!   represent increasing authentication assurance. The combination of authentication
//!   factors that satisfies each level is fixed and you can't change it. With this
//!   configuration, you customize only the URI name that Amazon Cognito reports for
//!   each level in the `acr` token claim" (`CreateUserPool.AcrConfiguration`, this
//!   service's model) — so the LEVEL follows from the factors the sign-in proved and
//!   the NAME it is reported under is the pool's own ([`super::acr_levels`]).
//!
//! The levels this emulator places a sign-in at are the two the factor count settles:
//! a sign-in that proved ONE factor meets the lowest level, and one that proved a
//! SECOND factor beside it meets the next ([`Authentication::level`]). The model fixes
//! the four levels and publishes no combination for the two above those, so no sign-in
//! is reported at a level whose factors are not stated anywhere.
//!
//! Which factors a sign-in proved is read off the challenge that COMPLETED it
//! ([`Authentication::after_challenge`]), which is what each response operation hands
//! the minting, so the claim is a fact of this sign-in rather than of the pool's
//! configuration. A refresh carries the methods of the sign-in it continues, which the
//! record of the presented refresh token holds.

use super::*;

/// The authentication method reference of a PASSWORD: "password-based authentication"
/// (RFC 8176 §2).
pub const PASSWORD_METHOD: &str = "pwd";

/// The authentication method reference of a ONE-TIME PASSWORD the user reads off a
/// factor or receives out of band: "one-time password … such as email" (RFC 8176 §2).
pub const ONE_TIME_PASSWORD_METHOD: &str = "otp";

/// The authentication method reference of a code CONFIRMED BY SMS: "confirmation using
/// SMS text message to the user at a registered number" (RFC 8176 §2).
pub const SMS_METHOD: &str = "sms";

/// The authentication method reference of a proof of possession of a HARDWARE-SECURED
/// key, which is what a registered authenticator answers a WebAuthn challenge with:
/// "proof-of-Possession of a hardware-secured key" (RFC 8176 §2).
pub const HARDWARE_KEY_METHOD: &str = "hwk";

/// The authentication method reference of a proof of possession of a SOFTWARE-SECURED
/// key, which is what a remembered device answers its own challenge with: "proof-of-
/// Possession of a software-secured key" (RFC 8176 §2).
pub const SOFTWARE_KEY_METHOD: &str = "swk";

/// The ACR level a sign-in that proved ONE factor meets; see the module docs.
const SINGLE_FACTOR_LEVEL: u32 = 1;

/// The ACR level a sign-in that proved a SECOND factor beside the first meets; see the
/// module docs.
const MULTIPLE_FACTOR_LEVEL: u32 = 2;

/// What authenticated one sign-in: the methods it proved, in the order it proved them.
///
/// Empty for a generation whose factors this service states no method reference for —
/// a pool's own custom authentication challenge, whose steps are the pool function's
/// and which RFC 8176 registers no reference for — and such a sign-in's tokens state
/// neither claim rather than stating an empty one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Authentication {
    /// The method references, first factor first, each at most once.
    methods: Vec<String>,
}

impl Authentication {
    /// The authentication of a sign-in this service states no method reference for; see
    /// the type docs.
    #[must_use]
    pub fn unstated() -> Self {
        Self::default()
    }

    /// The authentication that proved `methods`, in that order, each kept once: a
    /// factor presented twice in one sign-in is one method of authentication.
    #[must_use]
    pub fn by(methods: &[&str]) -> Self {
        let mut kept: Vec<String> = Vec::with_capacity(methods.len());
        for method in methods {
            if !kept.iter().any(|held| held == method) {
                kept.push((*method).to_string());
            }
        }
        Self { methods: kept }
    }

    /// The authentication of a sign-in that verified the user's PASSWORD and nothing
    /// beside it, which is every password flow this API completes in one call.
    #[must_use]
    pub fn by_password() -> Self {
        Self::by(&[PASSWORD_METHOD])
    }

    /// The authentication as the stored methods of a sign-in record it
    /// ([`TokenRecord::authentication`]), which is what a refresh continues.
    #[must_use]
    pub fn of_recorded(methods: &[String]) -> Self {
        Self::by(
            &methods
                .iter()
                .map(String::as_str)
                .collect::<Vec<&str>>(),
        )
    }

    /// The authentication of a sign-in the challenge `challenge_name` completed: the
    /// factor that challenge proves, and the password before it for the challenge names
    /// that are a SECOND factor of a password sign-in.
    ///
    /// `SMS_MFA` and `SOFTWARE_TOKEN_MFA` are the multi-factor challenges a pool asks
    /// after the first factor was verified ([`UserPool::second_factor`], which asks them
    /// only of a sign-in whose password already verified), and the setup challenge
    /// stands in the same place; so does the device's own proof, which "bypass[es]
    /// multi-factor authentication with a remembered device" (`AuthParameters` in this
    /// service's model) in that same position. Every other challenge is answered by one
    /// factor and nothing before it — including `EMAIL_OTP`, which this API asks "as a
    /// first factor and every MFA factor alike".
    #[must_use]
    pub fn after_challenge(challenge_name: &str) -> Self {
        match challenge_name {
            // The first factor of a password sign-in, whichever way the password was
            // presented, and the challenge that both completes such a sign-in and sets
            // the password the user chose.
            PASSWORD_VERIFIER_CHALLENGE | PASSWORD_CHALLENGE | PASSWORD_SRP_CHALLENGE
            | NEW_PASSWORD_REQUIRED_CHALLENGE => Self::by(&[PASSWORD_METHOD]),
            // A second factor read off a registered authenticator, and the setup that
            // registers one while the challenge stands.
            SOFTWARE_TOKEN_MFA_CHALLENGE | MFA_SETUP_CHALLENGE => {
                Self::by(&[PASSWORD_METHOD, ONE_TIME_PASSWORD_METHOD])
            }
            // A second factor delivered as a text message to the registered number.
            SMS_MFA_CHALLENGE => Self::by(&[PASSWORD_METHOD, SMS_METHOD]),
            // The remembered device's own proof of possession, in the place of the
            // user's second factor.
            DEVICE_PASSWORD_VERIFIER_CHALLENGE => {
                Self::by(&[PASSWORD_METHOD, SOFTWARE_KEY_METHOD])
            }
            // The passwordless factors a sign-in presents on its own.
            EMAIL_OTP_CHALLENGE => Self::by(&[ONE_TIME_PASSWORD_METHOD]),
            SMS_OTP_CHALLENGE => Self::by(&[SMS_METHOD]),
            WEB_AUTHN_CHALLENGE => Self::by(&[HARDWARE_KEY_METHOD]),
            // A pool's own challenge, whose steps are its function's; see the type docs.
            _ => Self::unstated(),
        }
    }

    /// The method references this sign-in proved, for the `amr` claim and the record of
    /// its tokens.
    #[must_use]
    pub fn methods(&self) -> &[String] {
        &self.methods
    }

    /// The ACR level this sign-in meets, or `None` for one whose methods this service
    /// states none of; see the module docs.
    #[must_use]
    pub fn level(&self) -> Option<u32> {
        match self.methods.len() {
            0 => None,
            1 => Some(SINGLE_FACTOR_LEVEL),
            _ => Some(MULTIPLE_FACTOR_LEVEL),
        }
    }

    /// The claims this authentication puts in an IDENTITY token, each under the name
    /// OpenID Connect gives it (OIDC Core 1.0 §2 defines `acr` and `amr` as ID token
    /// claims).
    ///
    /// Each is one VALUE, which is what a consumer of a user pool's token reads them as:
    /// `amr` states the method references this sign-in proved, in the order it proved
    /// them and space-delimited where it proved several — the delimiter every
    /// multi-valued string claim of a pool's token uses ("a list of space-delimited,
    /// case-sensitive strings", RFC 6749 §3.3, which is how the access token's own
    /// `scope` carries a list) — and `acr` states the single name the pool reports for
    /// the level those factors meet. A sign-in whose methods this service states none of
    /// puts neither claim in the token.
    #[must_use]
    pub fn id_token_claims(
        &self,
        acr_configuration: &HashMap<String, AcrLevelConfigType>,
    ) -> Vec<(String, ::serde_json::Value)> {
        let Some(level) = self.level() else {
            return Vec::new();
        };
        vec![
            (
                "amr".to_string(),
                ::serde_json::Value::String(self.methods.join(" ")),
            ),
            (
                "acr".to_string(),
                ::serde_json::Value::String(reported_acr_value(acr_configuration, level)),
            ),
        ]
    }

    /// The claims this authentication puts in an ACCESS token.
    ///
    /// "Amazon Cognito reports the name of the level that a user meets in the `acr`
    /// token claim" (`AcrConfigurationType` in this service's model) — the claim of the
    /// TOKENS a sign-in mints, not of one of them — so the level a sign-in met is
    /// stated by its access token as well as by its identity token, which is what lets a
    /// relying party authorizing on an access token tell one assurance level from
    /// another. The methods themselves stay the identity token's: `amr` is an identity
    /// token claim (OIDC Core 1.0 §2), while the level is what the pool REPORTS.
    ///
    /// A sign-in whose methods this service states none of meets no level, so its access
    /// token states no claim rather than an empty one, exactly as its identity token
    /// does.
    #[must_use]
    pub fn access_token_claims(
        &self,
        acr_configuration: &HashMap<String, AcrLevelConfigType>,
    ) -> Vec<(String, ::serde_json::Value)> {
        let Some(level) = self.level() else {
            return Vec::new();
        };
        vec![(
            "acr".to_string(),
            ::serde_json::Value::String(reported_acr_value(acr_configuration, level)),
        )]
    }
}

/// The name `acr_configuration` reports ACR level `level` under: the pool's own name for
/// it, and the service default for a level the pool holds no name of — which no stored
/// pool has, since every pool is stored with all four levels named
/// ([`effective_acr_configuration`]).
#[must_use]
pub fn reported_acr_value(
    acr_configuration: &HashMap<String, AcrLevelConfigType>,
    level: u32,
) -> String {
    acr_configuration
        .get(&acr_level_key(level))
        .map(|configured| configured.acr_value.clone())
        .unwrap_or_else(|| default_acr_value(level))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the methods a sign-in proved are the ones the challenge that completed it
    /// proves, and the factor count settles the level they meet.
    #[test]
    fn the_challenge_that_completed_a_sign_in_states_its_methods_and_its_level() {
        // Rows are every challenge name a sign-in of this API completes on, plus one no
        // reference is stated for; each names the methods it proves and the level they
        // meet.
        let rows: &[(&str, &str, &[&str], Option<u32>)] = &[
            (
                "a password verified by SRP",
                PASSWORD_VERIFIER_CHALLENGE,
                &[PASSWORD_METHOD],
                Some(1),
            ),
            (
                "a password presented to the choice flow",
                PASSWORD_CHALLENGE,
                &[PASSWORD_METHOD],
                Some(1),
            ),
            (
                "a password the user had to choose",
                NEW_PASSWORD_REQUIRED_CHALLENGE,
                &[PASSWORD_METHOD],
                Some(1),
            ),
            (
                "a code read off an authenticator",
                SOFTWARE_TOKEN_MFA_CHALLENGE,
                &[PASSWORD_METHOD, ONE_TIME_PASSWORD_METHOD],
                Some(2),
            ),
            (
                "a code texted to the registered number",
                SMS_MFA_CHALLENGE,
                &[PASSWORD_METHOD, SMS_METHOD],
                Some(2),
            ),
            (
                "a factor registered while the setup challenge stood",
                MFA_SETUP_CHALLENGE,
                &[PASSWORD_METHOD, ONE_TIME_PASSWORD_METHOD],
                Some(2),
            ),
            (
                "a remembered device's own proof",
                DEVICE_PASSWORD_VERIFIER_CHALLENGE,
                &[PASSWORD_METHOD, SOFTWARE_KEY_METHOD],
                Some(2),
            ),
            (
                "a one-time password sent to an address",
                EMAIL_OTP_CHALLENGE,
                &[ONE_TIME_PASSWORD_METHOD],
                Some(1),
            ),
            (
                "a one-time password texted as a first factor",
                SMS_OTP_CHALLENGE,
                &[SMS_METHOD],
                Some(1),
            ),
            (
                "a registered authenticator presented on its own",
                WEB_AUTHN_CHALLENGE,
                &[HARDWARE_KEY_METHOD],
                Some(1),
            ),
            ("a pool's own challenge", CUSTOM_CHALLENGE, &[], None),
        ];
        for (case, challenge, expected, level) in rows {
            let authentication = Authentication::after_challenge(challenge);
            let methods: Vec<&str> = authentication
                .methods()
                .iter()
                .map(String::as_str)
                .collect();
            assert_eq!(
                methods.as_slice(),
                *expected,
                "case {case:?}: expected {expected:?}, got {methods:?}"
            );
            let got = authentication.level();
            assert_eq!(
                got, *level,
                "case {case:?}: expected level {level:?}, got {got:?}"
            );
        }
    }

    /// RULE: the identity token's claims are the methods it proved, space-delimited, and
    /// the pool's own name for the level they meet, and a sign-in with no stated method
    /// carries neither.
    #[test]
    fn the_id_token_claims_state_the_methods_and_the_pools_name_for_the_level() {
        let pool_named = HashMap::from([(
            acr_level_key(2),
            AcrLevelConfigType {
                acr_value: "urn:example:acr:two".to_string(),
            },
        )]);
        // Rows differ along the factor count and along whether the pool renamed the
        // level the sign-in meets.
        struct Case {
            /// What makes this row its own case.
            case: &'static str,
            /// The authentication the sign-in performed.
            authentication: Authentication,
            /// The two claims the identity token must then carry, or `None` where it
            /// carries neither.
            stated: Option<(&'static str, &'static str)>,
        }
        let rows: Vec<Case> = vec![
            Case {
                case: "one factor, the level named by the service",
                authentication: Authentication::by_password(),
                stated: Some(("pwd", "urn:cognito:loa:1")),
            },
            Case {
                case: "two factors, the level the pool renamed",
                authentication: Authentication::by(&[PASSWORD_METHOD, ONE_TIME_PASSWORD_METHOD]),
                stated: Some(("pwd otp", "urn:example:acr:two")),
            },
            Case {
                case: "no method stated at all",
                authentication: Authentication::unstated(),
                stated: None,
            },
        ];
        for row in &rows {
            let case = row.case;
            let claims = row.authentication.id_token_claims(&pool_named);
            let stated: Option<(String, String)> = {
                let amr = claims
                    .iter()
                    .find(|(name, _value)| name == "amr")
                    .and_then(|(_name, value)| value.as_str().map(str::to_string));
                let acr = claims
                    .iter()
                    .find(|(name, _value)| name == "acr")
                    .and_then(|(_name, value)| value.as_str().map(str::to_string));
                amr.zip(acr)
            };
            let expected = row
                .stated
                .map(|(amr, acr)| (amr.to_string(), acr.to_string()));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a method presented twice in one sign-in is one method of authentication.
    #[test]
    fn a_method_proved_twice_is_stated_once() {
        let authentication =
            Authentication::by(&[PASSWORD_METHOD, ONE_TIME_PASSWORD_METHOD, PASSWORD_METHOD]);
        let methods: Vec<&str> = authentication
            .methods()
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(
            methods.as_slice(),
            &[PASSWORD_METHOD, ONE_TIME_PASSWORD_METHOD],
            "case a method proved twice: expected it stated once, got {methods:?}"
        );
    }
}
