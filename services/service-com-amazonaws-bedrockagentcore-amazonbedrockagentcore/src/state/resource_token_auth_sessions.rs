// SPDX-License-Identifier: CC0-1.0

//! The USER AUTHORIZATION SESSION of this plane's OAuth2 resource-token flow: what a
//! `sessionUri` stands for, and who may confirm the session it names.
//!
//! That flow runs in two halves. The call that INITIATES it hands the caller an address for a
//! user to authorize at, together with the `sessionUri` naming the session that authorization
//! belongs to; `CompleteResourceTokenAuth` then CONFIRMS that session once the user has
//! authorized, so the tokens of the resource can be obtained under it. A session is therefore
//! a record of this plane's own making ([`ResourceTokenAuthSessions`]), keyed by the URI it
//! was handed out under ([`mint_resource_token_session_uri`]) and holding the workload
//! identity, the resource credential provider and the USER the authorization was started for.
//!
//! What decides a confirmation is that record, never the bytes the caller sent. A URI this
//! plane never handed out, one whose window the clock has already closed, one handed out for a
//! different user, and one whose user has not authorized it at the address the initiation
//! handed out ([`super::resource_oauth2_authorization_url`]) are each refused as ONE class,
//! with the single fixed sentence AWS words that refusal with
//! ([`INVALID_OR_EXPIRED_SESSION_MESSAGE`]): a caller holding a foreign, stale or merely
//! pending session learns nothing about the sessions this account has open, and an
//! unrecognized session is never read as a completed authorization. Nothing of the presented
//! URI is echoed back — it is the handle a pending authorization is completed with.
//!
//! The USER's authorization is therefore the gate the confirmation stands behind, and it is a
//! record of its own ([`ResourceTokenAuthSession::authorized_at`], written by
//! [`ResourceTokenAuthSessions::user_authorized`] where the user takes the decision): holding
//! a session's handle is not authorizing it, so the confirmation proves an authorization that
//! already happened instead of manufacturing one.
//!
//! That authorization also issues the session's COMPLETION CODE
//! ([`mint_resource_token_completion_code`]) for a flow that named an address to return to: the
//! code is appended to the redirect that address receives
//! ([`super::resource_token_auth_completion_redirect`]) and is published nowhere else, so
//! confirming such a session takes the code the redirect carried as well as the session's own
//! handle. A flow that named no return address has no redirect for a code to travel on, so none
//! is issued and none is asked for — which is why the member carrying it is optional on the
//! call. Either way the code a request presents has to be the one the session was issued, and a
//! code is issued for exactly one session, so it completes that session and no other.
//!
//! The registry is bounded by the window of each session and by
//! [`MAX_RESOURCE_TOKEN_AUTH_SESSIONS`], both materialised on the WRITE path, so the sessions
//! a caller can open cannot grow the process heap without end.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use ::service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

/// The fixed text AWS refuses a resource-token session it does not accept with. It carries no
/// request- or state-derived part: the session URI asked about is deliberately NOT quoted
/// back, and the sentence names no user, provider or account.
///
/// One sentence for every way a session fails to resolve, so a caller cannot tell a URI this
/// account never had issued from one issued for somebody else.
pub const INVALID_OR_EXPIRED_SESSION_MESSAGE: &str = "Invalid or expired session";

/// The prefix every `sessionUri` of this flow carries, fixed by `RequestUri`'s pattern
/// `^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$` (source: smithy_query query="shape"
/// shape="RequestUri") — the `request_uri` URN a pushed authorization request is named by.
const SESSION_URI_PREFIX: &str = "urn:ietf:params:oauth:request_uri:";

/// How long a user authorization session this plane hands out stays confirmable.
///
/// AWS publishes no lifetime for one, so this window is the EMULATOR's own: long enough for a
/// user to authorize at the address the initiation handed out, short enough that a caller can
/// observe a session run out. The window is what [`ResourceTokenAuthSessions`] resolves a
/// session until, and the clock alone ends it.
pub const RESOURCE_TOKEN_AUTH_SESSION_TTL: Duration = Duration::from_secs(600);

/// The most authorization sessions this emulator holds at once.
///
/// An EMULATOR ceiling, not an AWS quota: every initiation of the flow appends one record, so
/// without a ceiling a caller looping on it would grow the process heap without end. The
/// least recently recorded session gives way first, so the sessions a live flow has just
/// opened are the ones that stay confirmable.
pub const MAX_RESOURCE_TOKEN_AUTH_SESSIONS: usize = 10_000;

/// How many bytes of the system's randomness one completion code carries.
///
/// The code is a SECRET for its session — anything holding it can complete that session — so it
/// is drawn from the operating system's generator rather than composed out of values a caller
/// already holds, and 32 bytes is far past what a caller could search. Rendered unpadded
/// base64url it is 43 characters, inside `CompletionCode`'s `@length(..128)`, and that
/// alphabet is exactly the `^[A-Za-z0-9_-]+$` the shape publishes (source: smithy_query
/// query="operation" operation="CompleteResourceTokenAuth").
const COMPLETION_CODE_BYTES: usize = 32;

/// One user authorization session this plane handed out: what the authorization was started
/// for, the user it was started for, the window it is confirmable in, the completion code its
/// authorization issued, and whether it has been confirmed.
#[derive(Clone, PartialEq, Eq)]
pub struct ResourceTokenAuthSession {
    /// The `workloadName` of the workload identity the flow was initiated from.
    pub workload_name: String,
    /// The resource credential provider the flow obtains tokens of.
    pub resource_credential_provider_name: String,
    /// The user the authorization was started for: the `userId` the initiating call named, or
    /// the subject of the user token it presented. A `userIdentifier` resolving to any other
    /// user does not complete this session.
    pub user_id: String,
    /// The address the flow asked to be RETURNED to once its user has authorized it, and `None`
    /// for a flow that named none. It is the redirect the session's completion code travels on,
    /// so it is also what decides whether one is issued at all.
    pub resource_oauth2_return_url: Option<String>,
    /// When the session was handed out.
    pub issued_at: SystemTime,
    /// When the session stops being confirmable.
    pub expires_at: SystemTime,
    /// When the USER authorized this flow at the address the initiation handed out, and `None`
    /// while nobody has — which is what makes the session merely pending, and so not
    /// confirmable.
    pub authorized_at: Option<SystemTime>,
    /// The single-use code this session's authorization issued, and `None` while nobody has
    /// authorized it and for a session whose flow named no address to return to.
    ///
    /// A SECRET of this session: it is published on the redirect alone, and confirming the
    /// session takes it back unchanged.
    pub completion_code: Option<String>,
    /// When the user authorization was confirmed, and `None` while the session has not been
    /// confirmed.
    pub confirmed_at: Option<SystemTime>,
    /// The engine-wide sequence the record was written with, which orders the records the
    /// ceiling evicts.
    pub seq: u64,
}

/// Reports every field of the session but the completion code, which is reported only as held
/// or not: the code is the one value of a session anything holding it can complete the session
/// with, so a derived rendering would put it into whatever formatted the record, a log line
/// included.
impl ::std::fmt::Debug for ResourceTokenAuthSession {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ResourceTokenAuthSession")
            .field("workload_name", &self.workload_name)
            .field(
                "resource_credential_provider_name",
                &self.resource_credential_provider_name,
            )
            .field("user_id", &self.user_id)
            .field("resource_oauth2_return_url", &self.resource_oauth2_return_url)
            .field("issued_at", &self.issued_at)
            .field("expires_at", &self.expires_at)
            .field("authorized_at", &self.authorized_at)
            .field("completion_code_issued", &self.completion_code.is_some())
            .field("confirmed_at", &self.confirmed_at)
            .field("seq", &self.seq)
            .finish()
    }
}

/// Every user authorization session this plane handed out and has not pruned, keyed by the
/// `sessionUri` it was handed out under.
#[derive(Default)]
pub struct ResourceTokenAuthSessions {
    sessions: HashMap<String, ResourceTokenAuthSession>,
}

/// Reports how many sessions are held and nothing else. The KEY of this registry is the URI a
/// pending authorization is completed with — a handle that stands for one — so a derived
/// rendering would put every open session's handle into whatever formatted it, a log line
/// included. The sessions stay readable through [`ResourceTokenAuthSessions::issued`] by a
/// caller that already holds the URI.
impl ::std::fmt::Debug for ResourceTokenAuthSessions {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ResourceTokenAuthSessions")
            .field("sessions", &self.sessions.len())
            .finish_non_exhaustive()
    }
}

impl ResourceTokenAuthSessions {
    /// Record that this plane handed `session_uri` out for `session`.
    ///
    /// Prunes first: a session the clock has already closed is dropped, which is owed at this
    /// instant whether or not anybody asked for one, and at the ceiling the least recently
    /// recorded session gives way, with the key breaking a tie so eviction is deterministic.
    pub fn record(
        &mut self,
        session_uri: String,
        session: ResourceTokenAuthSession,
        now: SystemTime,
    ) {
        self.prune(now);
        while self.sessions.len() >= MAX_RESOURCE_TOKEN_AUTH_SESSIONS {
            match super::least_recently_written(&self.sessions, |held| held.seq) {
                Some(key) => {
                    self.sessions.remove(&key);
                }
                None => break,
            }
        }
        self.sessions.insert(session_uri, session);
    }

    /// The session `session_uri` stands for, when this plane handed it out and its window has
    /// not closed at `now`. `None` for a URI this plane never handed out, and for a session
    /// the clock has run out on.
    ///
    /// A READ: nothing is written here, so two callers asking about one session are answered
    /// alike.
    #[must_use]
    pub fn issued(
        &self,
        session_uri: &str,
        now: SystemTime,
    ) -> Option<&ResourceTokenAuthSession> {
        self.sessions
            .get(session_uri)
            .filter(|held| now < held.expires_at)
    }

    /// Record that the USER of the session `session_uri` names authorized this flow at `now`.
    ///
    /// `Some` is the session as it stands after the authorization — a session already
    /// authorized keeps the instant of the first, because a user cannot authorize one session
    /// twice. `None` for a URI no live session of this plane stands behind, which the surface
    /// the user took the decision at answers without naming any session at all.
    ///
    /// The authorization is also what ISSUES the session's completion code, for a session whose
    /// flow named an address to return to: the code travels on that redirect and nowhere else,
    /// so a flow that named no address is issued none. It is issued ONCE, with the first
    /// authorization, so a user who opens the decision again is sent back the same code rather
    /// than a second one — and a code belongs to the one session it was issued for.
    ///
    /// A WRITE, and the only one that makes a session confirmable: it is taken where the USER
    /// decides, never on the call that asks whether they did.
    ///
    /// Prunes first, for the reason [`Self::record`] does.
    pub fn user_authorized(
        &mut self,
        session_uri: &str,
        now: SystemTime,
    ) -> Option<ResourceTokenAuthSession> {
        self.prune(now);
        let held = self.sessions.get_mut(session_uri)?;
        held.authorized_at = Some(held.authorized_at.unwrap_or(now));
        if held.completion_code.is_none() && held.resource_oauth2_return_url.is_some() {
            held.completion_code = mint_resource_token_completion_code();
        }
        Some(held.clone())
    }

    /// Confirm the user authorization of the session `session_uri` names, on behalf of
    /// `user_id`.
    ///
    /// `completion_code` is the code the request PRESENTED, which has to be the one this
    /// session's authorization issued: the same value for a session that was issued one, and
    /// none at all for a session that was issued none.
    ///
    /// `Some` is the session as it stands after the confirmation — confirming the session is
    /// what the operation DOES, so the instant is written, and a session confirmed a second
    /// time keeps the instant of the first. `None` is the gate refusing the call: a URI this
    /// plane never handed out, a session whose window the clock has closed, one handed out for
    /// another user, one whose user has NOT authorized it ([`Self::user_authorized`]), and one
    /// asked for with a completion code that is not the one it issued — which a handler answers
    /// with [`INVALID_OR_EXPIRED_SESSION_MESSAGE`].
    ///
    /// Everything is checked before anything is written, so a confirmation of a pending session,
    /// or one carrying a code that session never issued, leaves it exactly as pending as it was:
    /// the caller's holding the handle is not the user's consent.
    ///
    /// Prunes first, for the reason [`Self::record`] does.
    pub fn confirm(
        &mut self,
        session_uri: &str,
        user_id: &str,
        completion_code: Option<&str>,
        now: SystemTime,
    ) -> Option<ResourceTokenAuthSession> {
        self.prune(now);
        let held = self.sessions.get_mut(session_uri)?;
        if held.user_id != user_id
            || held.authorized_at.is_none()
            || !is_the_issued_completion_code(held.completion_code.as_deref(), completion_code)
        {
            return None;
        }
        held.confirmed_at = Some(held.confirmed_at.unwrap_or(now));
        Some(held.clone())
    }

    /// How many sessions the registry holds, closed ones included until the next write prunes
    /// them.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    /// Whether the registry holds no session at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Drop what the clock has already made unconfirmable.
    fn prune(&mut self, now: SystemTime) {
        self.sessions.retain(|_, held| now < held.expires_at);
    }
}

/// Whether the completion code `presented` by a request is the one `issued` for the session:
/// the same value for a session that was issued one, and none at all for a session that was
/// issued none. A code for a session that has none, a session whose code was not presented, and
/// any other value are each no.
///
/// The two codes are compared in CONSTANT time, because a comparison that stops at the first
/// byte that differs tells a caller how much of a secret it guessed right.
fn is_the_issued_completion_code(issued: Option<&str>, presented: Option<&str>) -> bool {
    match (issued, presented) {
        (None, None) => true,
        (Some(issued), Some(presented)) => ::aws_lc_rs::constant_time::verify_slices_are_equal(
            issued.as_bytes(),
            presented.as_bytes(),
        )
        .is_ok(),
        _ => false,
    }
}

/// Mint the single-use completion code of one user authorization session: bytes drawn from the
/// system's own generator, rendered as the unpadded base64url this tree renders an opaque value
/// in ([`::service_common::jwt::encode_base64url`]) — an alphabet that is exactly
/// `CompletionCode`'s `^[A-Za-z0-9_-]+$`, at a length inside its `@length(..128)`.
///
/// Nothing of the session is readable off it: a code derived from the session's handle, its
/// instant or the sequence would be one anybody holding those could compute, and holding the
/// code is what lets a caller complete the session.
///
/// `None` when the system generator could not be drawn from, in which case no code is issued —
/// a session is never given a value nothing random stands behind.
#[must_use]
pub fn mint_resource_token_completion_code() -> Option<String> {
    let mut bytes = [0u8; COMPLETION_CODE_BYTES];
    ::aws_lc_rs::rand::fill(&mut bytes).ok()?;
    Some(::service_common::jwt::encode_base64url(&bytes))
}

/// Mint the `sessionUri` a user authorization session is handed out under: the prefix
/// `RequestUri`'s pattern fixes, then the instant the session was handed out in epoch
/// milliseconds and the engine-wide sequence, both in lowercase hex — characters the pattern's
/// `[a-zA-Z0-9-._~]` admits — so two sessions handed out inside one millisecond are still two
/// sessions.
#[must_use]
pub fn mint_resource_token_session_uri(issued_at: SystemTime, seq: u64) -> String {
    let millis = issued_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since_epoch| since_epoch.as_millis());
    format!("{SESSION_URI_PREFIX}{millis:016x}{seq:016x}")
}

/// The resource a call about this account's resource-token sessions addresses: the account's
/// default TOKEN VAULT, which is the resource of this account the OAuth2 credential providers
/// and the authorization sessions over them belong to.
///
/// Built from the REQUEST alone — the region it was signed for — because the request carries
/// no name of its own for one, so the authorization decision taken on it discloses nothing
/// about what this account holds.
#[must_use]
pub fn token_vault_resource(region: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!(
            "{TOKEN_VAULT_ARN_TYPE}/{}",
            control_plane::state::DEFAULT_TOKEN_VAULT_ID
        ),
    )
}

/// The ARN resource type of a token vault, as the plane that owns one spells it
/// (`arn:…:bedrock-agentcore:…:token-vault/<vaultId>/…`).
const TOKEN_VAULT_ARN_TYPE: &str = "token-vault";

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant every case is decided at.
    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    /// A pending session for `user`, valid from `issued_at` for [`RESOURCE_TOKEN_AUTH_SESSION_TTL`],
    /// whose flow named no address to return to — so its authorization issues no completion code.
    fn pending(user: &str, issued_at: SystemTime, seq: u64) -> ResourceTokenAuthSession {
        returning_to(None, user, issued_at, seq)
    }

    /// [`pending`] for a session whose flow named `return_url` as the address to return to,
    /// which is the redirect its completion code travels on.
    fn returning_to(
        return_url: Option<&str>,
        user: &str,
        issued_at: SystemTime,
        seq: u64,
    ) -> ResourceTokenAuthSession {
        ResourceTokenAuthSession {
            workload_name: "demo.agent".to_string(),
            resource_credential_provider_name: "partner-api".to_string(),
            user_id: user.to_string(),
            resource_oauth2_return_url: return_url.map(str::to_string),
            issued_at,
            expires_at: issued_at + RESOURCE_TOKEN_AUTH_SESSION_TTL,
            authorized_at: None,
            completion_code: None,
            confirmed_at: None,
            seq,
        }
    }

    /// A registry holding one session for `user`, handed out at `issued_at` and authorized by
    /// that user at the address the initiation handed out — the state a confirmation is
    /// decided from.
    fn with_authorized_session(
        user: &str,
        issued_at: SystemTime,
        seq: u64,
    ) -> (ResourceTokenAuthSessions, String) {
        let (mut registry, uri) = with_session(user, issued_at, seq);
        registry.user_authorized(&uri, issued_at);
        (registry, uri)
    }

    /// A registry holding one pending session for `user`, handed out at `issued_at`.
    fn with_session(
        user: &str,
        issued_at: SystemTime,
        seq: u64,
    ) -> (ResourceTokenAuthSessions, String) {
        let mut registry = ResourceTokenAuthSessions::default();
        let uri = mint_resource_token_session_uri(issued_at, seq);
        registry.record(uri.clone(), pending(user, issued_at, seq), issued_at);
        (registry, uri)
    }

    /// RULE: only a session this plane handed out, still inside its own window, handed out for
    /// the very user the confirmation acts for AND authorized by that user is confirmable;
    /// every other session URI resolves to nothing at all.
    #[test]
    fn only_a_live_authorized_session_of_this_plane_for_the_same_user_confirms() {
        let now = now();
        let issued_at = now - Duration::from_secs(60);
        let (mut registry, live) = with_authorized_session("user-1", issued_at, 1);
        let closed_at = now - RESOURCE_TOKEN_AUTH_SESSION_TTL;
        let closed = mint_resource_token_session_uri(closed_at, 2);
        registry.record(closed.clone(), pending("user-1", closed_at, 2), closed_at);
        // A session of the same user the clock has not closed, which the user has not
        // authorized at all.
        let unconsented = mint_resource_token_session_uri(issued_at, 3);
        registry.record(
            unconsented.clone(),
            pending("user-1", issued_at, 3),
            issued_at,
        );

        let confirmed = registry.confirm(&live, "user-1", None, now);
        assert!(
            confirmed.is_some_and(|session| session.confirmed_at == Some(now)
                && session.user_id == "user-1"),
            "case \"a live authorized session of its own user\": expected the session confirmed \
             at this instant"
        );

        let cases: Vec<(&str, String, &str)> = vec![
            ("its window closed at this very instant", closed, "user-1"),
            (
                "a URI this plane never handed out",
                mint_resource_token_session_uri(issued_at, 99),
                "user-1",
            ),
            ("handed out for another user", live.clone(), "user-2"),
            (
                "a user id that differs only in case",
                live.clone(),
                "USER-1",
            ),
            (
                "a value that is no session URI at all",
                "not-a-session".to_string(),
                "user-1",
            ),
            ("an empty value", String::new(), "user-1"),
            (
                "a live session of its own user the user has not authorized",
                unconsented.clone(),
                "user-1",
            ),
        ];

        for (case, session_uri, user) in cases {
            let read = registry.confirm(&session_uri, user, None, now);
            assert!(
                read.is_none(),
                "case {case:?}: expected no session to confirm, got {read:?}"
            );
        }

        // A refused confirmation binds nothing: the session the user has not authorized is
        // exactly as pending as it was, so the refusal manufactured no consent.
        let held = registry.issued(&unconsented, now).cloned();
        assert!(
            held.is_some_and(|session| session.authorized_at.is_none()
                && session.confirmed_at.is_none()),
            "case \"a refused confirmation\": expected the pending session untouched"
        );
        // And it becomes confirmable once — and only once — the user authorizes it.
        registry.user_authorized(&unconsented, now);
        assert!(
            registry.confirm(&unconsented, "user-1", None, now).is_some(),
            "case \"authorized by its user\": expected the session to confirm"
        );

        // The clock alone ends a session: the live one stops confirming once `now` passes the
        // instant it was handed out until, with no call made in between.
        let past = issued_at + RESOURCE_TOKEN_AUTH_SESSION_TTL;
        let read = registry.confirm(&live, "user-1", None, past);
        assert!(
            read.is_none(),
            "case \"past its own window\": expected no session to confirm, got {read:?}"
        );
    }

    /// RULE: the user's authorization is recorded where the USER decides, once, and only for a
    /// live session of this plane.
    #[test]
    fn a_user_authorization_is_recorded_once_and_only_for_a_live_session() {
        let now = now();
        let issued_at = now - Duration::from_secs(30);
        let (mut registry, uri) = with_session("user-1", issued_at, 1);
        assert_eq!(
            registry.issued(&uri, now).and_then(|held| held.authorized_at),
            None,
            "case \"handed out\": expected a session nobody has authorized"
        );

        let first = registry.user_authorized(&uri, now);
        assert_eq!(
            first.and_then(|session| session.authorized_at),
            Some(now),
            "case \"the user authorizes it\": expected the instant it was authorized at"
        );
        let later = now + Duration::from_secs(5);
        assert_eq!(
            registry
                .user_authorized(&uri, later)
                .and_then(|session| session.authorized_at),
            Some(now),
            "case \"authorized again\": expected the instant of the first authorization to stand"
        );

        let closed_at = now - RESOURCE_TOKEN_AUTH_SESSION_TTL - Duration::from_secs(1);
        let closed = mint_resource_token_session_uri(closed_at, 2);
        registry.record(closed.clone(), pending("user-1", closed_at, 2), closed_at);
        for (case, session_uri) in [
            ("a session whose window the clock has closed", closed),
            (
                "a URI this plane never handed out",
                mint_resource_token_session_uri(issued_at, 77),
            ),
            ("a value that is no session URI at all", "nothing".to_string()),
        ] {
            let read = registry.user_authorized(&session_uri, now);
            assert!(
                read.is_none(),
                "case {case:?}: expected no session to authorize, got {read:?}"
            );
        }
    }

    /// RULE: confirming a session is what records the confirmation, and confirming one twice
    /// states the same confirmation rather than a second one; a READ of a session changes
    /// nothing a later caller sees.
    #[test]
    fn a_confirmation_is_recorded_once_and_a_read_changes_nothing() {
        let now = now();
        let issued_at = now - Duration::from_secs(5);
        let (mut registry, uri) = with_authorized_session("user-1", issued_at, 1);

        let pending_before = registry.issued(&uri, now).cloned();
        assert!(
            pending_before.is_some_and(|session| session.confirmed_at.is_none()),
            "case \"before the confirmation\": expected a pending session"
        );
        let read_again = registry.issued(&uri, now).cloned();
        assert_eq!(
            read_again.and_then(|session| session.confirmed_at),
            None,
            "case \"read twice\": expected reading a session to confirm nothing"
        );

        let first = registry.confirm(&uri, "user-1", None, now);
        let later = now + Duration::from_secs(30);
        let second = registry.confirm(&uri, "user-1", None, later);
        assert_eq!(
            first.map(|session| session.confirmed_at),
            Some(Some(now)),
            "case \"the first confirmation\": expected the instant it was confirmed at"
        );
        assert_eq!(
            second.map(|session| session.confirmed_at),
            Some(Some(now)),
            "case \"confirmed again\": expected the instant of the first confirmation to stand"
        );
        let held = registry.issued(&uri, later).cloned();
        assert_eq!(
            held.and_then(|session| session.confirmed_at),
            Some(now),
            "case \"read after the confirmation\": expected the recorded confirmation"
        );
    }

    /// RULE: a session whose flow named an address to return to is issued one completion code
    /// when its user authorizes it, and confirming that session takes exactly that code; a
    /// session whose flow named no address is issued none and is confirmed with none.
    ///
    /// The rows span what a request can present against what the session was issued: the code
    /// itself, no code at all, another session's code, and three values that are nearly the
    /// code — one character changed, the code cut short, and the code with one appended.
    #[test]
    fn a_session_confirms_only_with_the_completion_code_its_authorization_issued() {
        let now = now();
        let issued_at = now - Duration::from_secs(30);
        let return_url = "https://app.example/return";
        let mut registry = ResourceTokenAuthSessions::default();
        let with_redirect = mint_resource_token_session_uri(issued_at, 1);
        registry.record(
            with_redirect.clone(),
            returning_to(Some(return_url), "user-1", issued_at, 1),
            issued_at,
        );
        let beside_it = mint_resource_token_session_uri(issued_at, 2);
        registry.record(
            beside_it.clone(),
            returning_to(Some(return_url), "user-1", issued_at, 2),
            issued_at,
        );
        let no_redirect = mint_resource_token_session_uri(issued_at, 3);
        registry.record(
            no_redirect.clone(),
            pending("user-1", issued_at, 3),
            issued_at,
        );

        // Nobody has authorized anything yet, so no code has been issued at all.
        assert!(
            registry
                .issued(&with_redirect, now)
                .is_some_and(|held| held.completion_code.is_none()),
            "case \"handed out\": expected a session whose authorization has issued no code"
        );

        let code = registry
            .user_authorized(&with_redirect, now)
            .and_then(|session| session.completion_code)
            .expect("the authorization of a session with a redirect issues a code");
        let other = registry
            .user_authorized(&beside_it, now)
            .and_then(|session| session.completion_code)
            .expect("each session with a redirect is issued its own code");
        assert_ne!(
            code, other,
            "case \"two sessions\": expected each session its own code"
        );
        assert_eq!(
            registry
                .user_authorized(&with_redirect, now + Duration::from_secs(5))
                .and_then(|session| session.completion_code),
            Some(code.clone()),
            "case \"authorized again\": expected the code of the first authorization to stand"
        );
        assert_eq!(
            registry
                .user_authorized(&no_redirect, now)
                .and_then(|session| session.completion_code),
            None,
            "case \"a flow that named no address to return to\": expected no code to be issued"
        );

        let changed = {
            let mut rest = code.clone();
            let last = rest.pop().unwrap_or('a');
            format!("{rest}{}", if last == 'a' { 'b' } else { 'a' })
        };
        let cut_short = code[..code.len() - 1].to_string();
        let cases: Vec<(&str, Option<String>, bool)> = vec![
            ("the code its authorization issued", Some(code.clone()), true),
            ("no code at all", None, false),
            ("the code issued for another session", Some(other), false),
            ("one character of the code changed", Some(changed), false),
            ("the code cut short", Some(cut_short), false),
            ("the code with a character appended", Some(format!("{code}a")), false),
            ("an empty code", Some(String::new()), false),
        ];

        for (case, presented, confirmable) in cases {
            let read = registry.confirm(&with_redirect, "user-1", presented.as_deref(), now);
            assert_eq!(
                read.is_some(),
                confirmable,
                "case {case:?}: expected confirmable == {confirmable}, got {read:?}"
            );
        }
        // Every refusal above wrote nothing: the one confirmation that stands is the one the
        // session's own code took, at the instant it was taken.
        assert_eq!(
            registry
                .issued(&with_redirect, now)
                .and_then(|held| held.confirmed_at),
            Some(now),
            "case \"after the rows\": expected only the confirmation the issued code took"
        );
        // And the session that was issued no code is confirmed with none, while a code it was
        // never issued confirms nothing.
        assert!(
            registry
                .confirm(&no_redirect, "user-1", Some(&code), now)
                .is_none(),
            "case \"a code for a session issued none\": expected nothing to confirm"
        );
        assert!(
            registry.confirm(&no_redirect, "user-1", None, now).is_some(),
            "case \"a session issued no code\": expected it to confirm with none"
        );
    }

    /// RULE: a minted completion code is inside the shape the model fixes for one, and two
    /// mints are two codes.
    #[test]
    fn a_minted_completion_code_is_inside_the_modelled_shape() {
        // The pattern and length `CompletionCode` publishes (source: smithy_query
        // query="operation" operation="CompleteResourceTokenAuth"), run against the minted
        // value rather than restated by hand.
        let modelled = ::regex::Regex::new("^[A-Za-z0-9_-]+$")
            .expect("the modelled pattern compiles");
        let mut minted = Vec::new();
        for case in ["the first mint", "the second", "the third", "the fourth"] {
            let code = mint_resource_token_completion_code()
                .expect("the system generator mints a completion code");
            assert!(
                modelled.is_match(&code) && code.len() <= 128,
                "case {case:?}: expected a code inside the modelled shape, got {} characters",
                code.len()
            );
            minted.push(code);
        }
        let distinct: ::std::collections::BTreeSet<&String> = minted.iter().collect();
        assert_eq!(
            distinct.len(),
            minted.len(),
            "expected one code per mint, got {} distinct of {}",
            distinct.len(),
            minted.len()
        );
    }

    /// RULE: a minted session URI is inside the shape the model fixes for one, and two mints
    /// are two sessions.
    #[test]
    fn a_minted_session_uri_is_inside_the_modelled_shape() {
        // The pattern `RequestUri` publishes (source: smithy_query query="shape"
        // shape="RequestUri"), run against the minted value rather than restated by hand.
        let modelled = ::regex::Regex::new("^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$")
            .expect("the modelled pattern compiles");
        let issued_at = now();
        let mut minted = Vec::new();
        for (case, at, seq) in [
            ("the first of a millisecond", issued_at, 1_u64),
            ("the second of a millisecond", issued_at, 2),
            (
                "a later millisecond",
                issued_at + Duration::from_millis(1),
                3,
            ),
            ("the epoch itself", SystemTime::UNIX_EPOCH, 0),
            ("a far sequence", issued_at, u64::MAX),
        ] {
            let uri = mint_resource_token_session_uri(at, seq);
            assert!(
                modelled.is_match(&uri) && uri.len() <= 1_024,
                "case {case:?}: expected a URI inside the modelled shape, got {uri:?}"
            );
            minted.push(uri);
        }
        let distinct: ::std::collections::BTreeSet<&String> = minted.iter().collect();
        assert_eq!(
            distinct.len(),
            minted.len(),
            "expected one URI per mint, got {} distinct of {}",
            distinct.len(),
            minted.len()
        );
    }

    /// RULE: both bounds of the registry are materialised on the WRITE path — a later write
    /// drops what the clock has closed, and at the ceiling the least recently recorded session
    /// gives way while the rest stay confirmable.
    #[test]
    fn a_write_prunes_what_closed_and_holds_the_ceiling() {
        let now = now();
        let closed_at = now - RESOURCE_TOKEN_AUTH_SESSION_TTL - Duration::from_secs(1);
        let mut registry = ResourceTokenAuthSessions::default();
        let closed = mint_resource_token_session_uri(closed_at, 1);
        registry.record(closed.clone(), pending("user-1", closed_at, 1), closed_at);
        assert_eq!(
            registry.len(),
            1,
            "case \"nothing due yet\": expected the session written inside its own window to be \
             held"
        );

        let live = mint_resource_token_session_uri(now, 2);
        registry.record(live.clone(), pending("user-1", now, 2), now);
        assert_eq!(
            registry.len(),
            1,
            "case \"a later write\": expected the closed session to be pruned by it"
        );
        assert!(
            registry.issued(&live, now).is_some() && registry.issued(&closed, now).is_none(),
            "case \"a later write\": expected only the live session to resolve"
        );

        for index in 0..MAX_RESOURCE_TOKEN_AUTH_SESSIONS {
            let seq = u64::try_from(index).unwrap_or(0) + 3;
            registry.record(
                mint_resource_token_session_uri(now, seq),
                pending("user-1", now, seq),
                now,
            );
        }
        assert_eq!(
            registry.len(),
            MAX_RESOURCE_TOKEN_AUTH_SESSIONS,
            "case \"at the ceiling\": expected the registry never to grow past it"
        );
        assert!(
            registry.issued(&live, now).is_none(),
            "case \"at the ceiling\": expected the least recently recorded session to give way"
        );
    }

    /// RULE: the resource a call about this account's sessions is authorized on is the
    /// account's default token vault in the region the request was signed for.
    #[test]
    fn the_addressed_resource_is_the_accounts_token_vault() {
        for (case, region) in [("a us region", "us-east-1"), ("another region", "eu-west-1")] {
            let addressed = token_vault_resource(region);
            assert_eq!(
                addressed,
                ::engine::emulator_arn(
                    super::super::ARN_SERVICE,
                    region,
                    &format!(
                        "token-vault/{}",
                        control_plane::state::DEFAULT_TOKEN_VAULT_ID
                    )
                ),
                "case {case:?}: expected the token vault's own ARN, got {addressed:?}"
            );
            assert!(
                addressed.contains(&format!(":{region}:")),
                "case {case:?}: expected the region the request was signed for, got \
                 {addressed:?}"
            );
        }
    }
}
