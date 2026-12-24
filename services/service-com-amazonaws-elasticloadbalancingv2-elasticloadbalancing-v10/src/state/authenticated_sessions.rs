// SPDX-License-Identifier: CC0-1.0

//! The AUTHENTICATION SESSION a load balancer seals for a user one of its authenticate
//! actions has just signed in, and the key it signs the claims it hands a target with.
//!
//! "The name of the cookie used to maintain session information" (`SessionCookieName`) names
//! the cookie a client carries such a session by, and the load balancer is the only thing
//! that can produce one: it seals the session when the IdP's authorization answer comes back
//! to its own callback and the code exchange completes
//! ([`crate::service::user_authentication`]). So the cookie's VALUE is an id of this store —
//! a value drawn from the system's randomness, carrying nothing of the session — and a
//! cookie naming no live session of the addressed load balancer is a session nothing here
//! sealed, whoever wrote it.
//!
//! What one session holds is what the load balancer tells the target about the user on every
//! request it lets through: the access token the IdP issued, the subject it identifies the
//! user by, and the user's claims as a signed JWT. The claims are signed ONCE, where the
//! session is sealed, so serving a request the session admits reads this store and signs
//! nothing.
//!
//! The store is BOUNDED and swept against the clock, like every other store a caller can
//! grow: a session the clock has ended admits nobody whether or not anything has swept it,
//! and the ones ending soonest are evicted at the ceiling.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

/// How long an authentication session lasts when the action states no timeout of its own:
/// "the maximum duration of the authentication session, in seconds. The default is 604800
/// seconds (7 days)" (`AuthenticateCognitoActionConfig$SessionTimeout` and the identical
/// OIDC member).
pub const DEFAULT_AUTHENTICATION_SESSION_TIMEOUT: Duration = Duration::from_secs(604_800);

/// The most live authentication sessions this store holds; the ones ending soonest are
/// evicted past it. One is sealed per completed sign-in, so repeating a sign-in cannot grow
/// this store without limit.
const MAX_AUTHENTICATED_SESSIONS: usize = 10_000;

/// How many bytes of randomness a session id carries — enough that holding one says nothing
/// about any other, and that no client can guess one.
const SESSION_ID_BYTES: usize = 32;

/// The algorithm a load balancer signs the claims it hands a target with: "the user claims
/// are signed with ES256" is how Elastic Load Balancing describes the `x-amzn-oidc-data`
/// JWT, so the key is generated for that algorithm and the token's header names it.
pub const CLAIMS_SIGNING_ALGORITHM: &str = ::service_common::jws_signing::ES256;

/// One session a load balancer sealed for an authenticated user.
#[derive(Clone)]
pub struct AuthenticatedSession {
    /// The load balancer that sealed it: a session belongs to the load balancer whose
    /// action authenticated the user, so another load balancer of this emulator admits
    /// nobody on it.
    pub load_balancer_arn: String,
    /// The app client of the identity provider the user was authenticated for, so a rule
    /// repointed at another client admits nobody on the sessions the superseded one minted.
    pub client_id: String,
    /// The subject the provider identifies the user by, which the load balancer hands the
    /// target as the user's identity.
    pub subject: String,
    /// The access token the provider issued for that user, which the load balancer hands
    /// the target so it can read the provider's own user-info endpoint.
    pub access_token: String,
    /// The user's claims as the JWT the load balancer signed over them, handed to the
    /// target on every request this session admits.
    pub claims_jws: String,
    /// When the clock ends the session.
    pub expires_at: SystemTime,
}

/// Renders who the session is for and nothing it is held BY: the access token and the signed
/// claims are credentials, so they are not logged, traced or rendered.
impl std::fmt::Debug for AuthenticatedSession {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AuthenticatedSession")
            .field("load_balancer_arn", &self.load_balancer_arn)
            .field("client_id", &self.client_id)
            .field("subject", &self.subject)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// Every live authentication session of this emulator's load balancers, and the key they
/// sign the claims they hand their targets with.
#[derive(Default)]
pub struct AuthenticatedSessions {
    /// The sessions by the opaque id the client's cookie carries.
    sessions: HashMap<String, AuthenticatedSession>,
    /// The key this emulator's load balancers sign user claims with, minted by the first
    /// authentication that needs one and held for as long as the store lives — a verifier
    /// reads the `kid` of a token off its header and finds one key, so the key cannot be
    /// per request.
    claims_signing_key: Option<::service_common::jws_signing::SigningKey>,
}

/// Renders HOW MANY sessions are held and nothing that identifies one: a session id is the
/// credential a client carries it by, so no rendering of this store names one.
impl std::fmt::Debug for AuthenticatedSessions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AuthenticatedSessions")
            .field("sessions", &self.sessions.len())
            .field("claims_signing_key", &self.claims_signing_key)
            .finish()
    }
}

impl AuthenticatedSessions {
    /// Seal `session` as of `now` and answer the opaque id the client carries it by.
    ///
    /// The sessions the CLOCK has ended are swept first — each was over at `now` whether or
    /// not anybody called, and no live session of another user is touched — and the ones
    /// ending soonest are evicted at [`MAX_AUTHENTICATED_SESSIONS`], so repeated sign-ins
    /// cannot grow this store.
    pub fn seal(&mut self, now: SystemTime, session: AuthenticatedSession) -> String {
        self.sessions.retain(|_, held| held.expires_at > now);
        while self.sessions.len() >= MAX_AUTHENTICATED_SESSIONS {
            let Some(soonest) = self
                .sessions
                .iter()
                .min_by_key(|(_, held)| held.expires_at)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.sessions.remove(&soonest);
        }
        let id = ::hex::encode(::rand::random::<[u8; SESSION_ID_BYTES]>());
        self.sessions.insert(id.clone(), session);
        id
    }

    /// The live session `id` names of the load balancer `load_balancer_arn` as of `now`, or
    /// `None` when this store holds none under that id, holds one of another load balancer,
    /// or holds one the clock has ended.
    ///
    /// A pure READ: an ended session is computed as gone rather than swept, so a request
    /// that presents one changes nothing a later request sees.
    #[must_use]
    pub fn presented(
        &self,
        id: &str,
        load_balancer_arn: &str,
        now: SystemTime,
    ) -> Option<&AuthenticatedSession> {
        self.sessions.get(id).filter(|held| {
            held.load_balancer_arn == load_balancer_arn && held.expires_at > now
        })
    }

    /// The key this emulator's load balancers sign user claims with, minted on the first
    /// authentication that needs one, or `None` where no key could be generated at all — in
    /// which case the load balancer hands the target no signed claims rather than a token
    /// nothing signed.
    pub fn claims_signing_key(
        &mut self,
    ) -> Option<&::service_common::jws_signing::SigningKey> {
        if self.claims_signing_key.is_none() {
            self.claims_signing_key =
                ::service_common::jws_signing::SigningKey::generate(CLAIMS_SIGNING_ALGORITHM);
        }
        self.claims_signing_key.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One session of `load_balancer_arn` ending at `expires_at`.
    fn session(load_balancer_arn: &str, expires_at: SystemTime) -> AuthenticatedSession {
        AuthenticatedSession {
            load_balancer_arn: load_balancer_arn.to_string(),
            client_id: "4example".to_string(),
            subject: "11111111-2222-3333-4444-555555555555".to_string(),
            access_token: "an-access-token".to_string(),
            claims_jws: "a.signed.jwt".to_string(),
            expires_at,
        }
    }

    /// RULE: a session admits only the id it was sealed under, only on the load balancer
    /// that sealed it, and only while the clock has not ended it.
    #[test]
    fn a_sealed_session_is_presented_by_its_own_id_on_its_own_load_balancer() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut sessions = AuthenticatedSessions::default();
        let sealed = sessions.seal(now, session("arn:this", now + Duration::from_secs(60)));
        // (case, the id presented, the load balancer it is presented to, whether it admits)
        let rows: &[(&str, &str, &str, bool)] = &[
            ("the sealed id", sealed.as_str(), "arn:this", true),
            ("another id", "0123456789abcdef", "arn:this", false),
            ("another load balancer", sealed.as_str(), "arn:other", false),
            ("the empty id", "", "arn:this", false),
        ];
        for (case, id, load_balancer, expected) in rows {
            let admitted = sessions.presented(id, load_balancer, now).is_some();
            assert_eq!(
                admitted, *expected,
                "case {case:?}: expected {expected}, got {admitted}"
            );
        }
        // And the clock ends it: the same id admits nobody once its expiry has passed.
        let after = now + Duration::from_secs(61);
        assert!(
            sessions.presented(&sealed, "arn:this", after).is_none(),
            "case {:?}: a session the clock has ended must admit nobody",
            "an ended session"
        );
    }

    /// RULE: the store holds every live session at once — sealing one ends none of the others
    /// — two sessions never share an id, and the key the claims are signed with is one key for
    /// the whole store.
    #[test]
    fn each_session_gets_its_own_id_and_none_ends_another() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        // The rows differ along what the rule generalises over: how the sessions' own spans
        // compare — the second ending after the first, before it, and at the same instant,
        // which is what one load balancer's actions sharing one `SessionTimeout` produces.
        let rows: &[(&str, u64, u64)] = &[
            ("the second ending later", 60, 120),
            ("the second ending sooner", 120, 60),
            ("both ending at the same instant", 604_800, 604_800),
        ];
        for (case, first_span, second_span) in rows {
            let mut sessions = AuthenticatedSessions::default();
            let first = sessions.seal(
                now,
                session("arn:this", now + Duration::from_secs(*first_span)),
            );
            let second = sessions.seal(
                now,
                session("arn:this", now + Duration::from_secs(*second_span)),
            );
            assert_ne!(
                first, second,
                "case {case:?}: each session must carry its own id, got {first:?} twice"
            );
            for (named, id) in [("the first", &first), ("the second", &second)] {
                assert!(
                    sessions.presented(id, "arn:this", now).is_some(),
                    "case {case:?}: {named} session must still be held, and is not"
                );
            }
        }

        let mut sessions = AuthenticatedSessions::default();
        let kid = sessions
            .claims_signing_key()
            .map(|key| (key.algorithm(), key.kid().to_string()))
            .expect("case the signing key: a key is generated for ES256");
        assert_eq!(
            kid.0, CLAIMS_SIGNING_ALGORITHM,
            "case the signing key: expected {CLAIMS_SIGNING_ALGORITHM}, got {:?}",
            kid.0
        );
        let again = sessions
            .claims_signing_key()
            .map(|key| key.kid().to_string())
            .expect("case the signing key: the same key is held");
        assert_eq!(
            again, kid.1,
            "case the signing key: one store signs under one key, got {again:?} then {:?}",
            kid.1
        );
    }
}
