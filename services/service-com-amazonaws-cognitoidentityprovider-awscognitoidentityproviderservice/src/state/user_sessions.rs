// SPDX-License-Identifier: CC0-1.0

//! The ACTIVE sessions one user holds, as a session listing reports them.
//!
//! A session is what a SIGN-IN established rather than a record some call writes
//! beside the tokens: every token of one sign-in carries that sign-in's own
//! lineage ([`TokenRecord::origin`], the `origin_jti` claim) and every refresh of
//! it mints into the same lineage, so a lineage IS one token session and the
//! stored tokens are what say whether it is still active — "only active sessions
//! are returned; revoked and expired sessions aren't included"
//! (`AdminListUserSessions` in this service's model). A pool's hosted sign-in
//! pages establish a browser session of their own ([`HostedSession`]), which is
//! the SSO session reported beside the token ones, since a listing returns "both
//! token sessions and SSO sessions" (the same sentence).
//!
//! Both session listings of this API read the sessions from here, so neither can
//! report a session, or an attribute of one, that the other does not.

use super::*;

/// `SessionTypeType`'s value for the session of the TOKENS one sign-in issued:
/// one of the modelled [`crate::ops::types::SESSION_TYPE_TYPE_VALUES`].
pub const TOKEN_SESSION_TYPE: &str = "TOKEN";

/// `SessionTypeType`'s value for the browser session a hosted sign-in
/// established, the other modelled value.
pub const SSO_SESSION_TYPE: &str = "SSO";

/// The prefix a TOKEN session's id carries: `SessionIdType`'s pattern is
/// `^(tkn|sso)[a-z0-9]{25}$` (this service's model), so the kind of session an id
/// names is readable from its first three characters.
const TOKEN_SESSION_ID_PREFIX: &str = "tkn";

/// The prefix an SSO session's id carries, the other alternative of that pattern.
const SSO_SESSION_ID_PREFIX: &str = "sso";

/// How many characters follow that prefix, from the same pattern.
const SESSION_ID_BODY_LENGTH: usize = 25;

/// The most sessions one page of a session listing serves: "Amazon Cognito
/// returns all of a user's sessions in a single page of up to 125 sessions"
/// (`AdminListUserSessions` in this service's model), which is also
/// `SessionsListType`'s modelled maximum length.
pub const MAX_SESSIONS_PER_PAGE: usize = 125;

/// The message a session listing is refused with on a pool that does not track
/// its users' sessions.
///
/// Server-side session tracking is what a pool holds these sessions under
/// ("Set this value to ENABLED to turn on server-side session tracking",
/// `SetUserPoolSessionConfiguration.UserSessionTracking`), so a pool with it off
/// serves no listing of them at all and reports the configuration that is
/// missing rather than an empty list. The sentence names neither the pool nor
/// the caller.
pub const SESSION_TRACKING_NOT_ENABLED_MESSAGE: &str =
    "Session Tracking is not enabled for this pool";

/// The message a revocation naming a session the user holds none of is refused with.
///
/// A revocation names ONE session of one user ("Revokes a specific user session",
/// `AdminRevokeUserSession` in this service's model), so an id that resolves to no
/// active session of that user — one already revoked, one the clock ended, one nothing
/// ever opened, or one belonging to ANOTHER user — reports the session that cannot be
/// found and names neither the id nor the user.
pub const SESSION_NOT_FOUND_MESSAGE: &str = "Session not found.";

/// The message the self-service revocation refuses its OWN session with: "You can't
/// revoke the session that the calling access token belongs to" (`RevokeUserSession` in
/// this service's model), which is a different answer from a session that cannot be
/// found. Fixed text in full, naming neither the caller nor the session.
pub const CURRENT_SESSION_NOT_REVOCABLE_MESSAGE: &str =
    "The current session cannot be revoked with RevokeUserSession.";

/// One active session of a user, as the stored state leaves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSession {
    /// The id this session is reported under ([`session_id`]).
    pub session_id: String,
    /// Which kind of session it is ([`TOKEN_SESSION_TYPE`],
    /// [`SSO_SESSION_TYPE`]).
    pub session_type: String,
    /// The app client the session's tokens were issued for, and `None` for a
    /// session no app client established — the browser session of a pool's
    /// hosted pages, which is the pool's rather than one client's.
    pub client_id: Option<String>,
    /// When the sign-in that established the session happened.
    pub created_at: SystemTime,
    /// The last instant this service did something on the session: the most
    /// recent token minted into its lineage, so a refresh moves it.
    pub last_active_at: SystemTime,
    /// What the request behind that most recent activity was made from
    /// ([`SessionActivity`]): the device it named and the address it came from, which
    /// `DeviceType`, `LastIPAddress` and `LastLocation` report.
    pub activity: SessionActivity,
}

impl UserSession {
    /// The key this session takes in a listing's stable ascending order.
    ///
    /// Sessions are ordered by the instant they were established, oldest first,
    /// with the session id breaking a tie: two sign-ins at the same instant
    /// still take a total order a page token can index into. The instant is
    /// rendered as fixed-width nanoseconds since the epoch, so the keys compare
    /// in that order as strings.
    #[must_use]
    pub fn listing_key(&self) -> String {
        let created_at = self
            .created_at
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_nanos())
            .unwrap_or_default();
        format!("{created_at:020}{SESSION_LISTING_KEY_SEPARATOR}{}", self.session_id)
    }

    /// This session as the modelled element a listing carries, told whether the
    /// calling access token belongs to it.
    ///
    /// The device, the address and the place of its MOST RECENT activity are what the
    /// request behind that activity was made from ([`SessionActivity`]): "Amazon Cognito
    /// overwrites this value on each sign-in, refresh, and rotation"
    /// (`SessionDescriptionType.DeviceType` in this service's model), so each is the
    /// generation that last touched the session's own signal, reported with the documented
    /// fallback where the request carried nothing to derive it from.
    ///
    /// `OriginSessionId` is "the ID of the SSO session that the token session originated
    /// from", which "is null for sessions that were initiated through the API" (the same
    /// shape): this service records no link from a token session back to a browser session,
    /// so none is reported.
    #[must_use]
    pub fn to_description(&self, is_current_session: bool) -> SessionDescriptionType {
        SessionDescriptionType {
            session_id: Some(self.session_id.clone()),
            session_type: Some(self.session_type.clone()),
            client_id: self.client_id.clone(),
            create_date: Some(to_date_time(self.created_at)),
            last_active_date: Some(to_date_time(self.last_active_at)),
            device_type: Some(self.activity.device_type.clone()),
            last_ip_address: Some(self.activity.ip_address.clone()),
            last_location: Some(self.activity.location()),
            origin_session_id: None,
            // "The IsCurrentSession field identifies the session that the
            // calling access token belongs to" (`ListUserSessions` in this
            // service's model), so every element states it — `false` for the
            // sessions it does not belong to.
            is_current_session: Some(is_current_session),
        }
    }
}

/// What separates the two parts of a [`UserSession::listing_key`]: the unit
/// separator, a character no session id carries, so the key splits nowhere else.
const SESSION_LISTING_KEY_SEPARATOR: char = '\u{1f}';

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// Every ACTIVE session the stored user `user` of the pool `pool` holds as of
    /// `now`, in the listing's stable ascending order.
    ///
    /// The TOKEN sessions are the sign-in lineages of the tokens this service
    /// issued to that user and still holds: a lineage with no token left — every
    /// one of them revoked by a sign-out or a revocation, or taken by the clock —
    /// is no longer an active session, and one whose refresh token is still live
    /// is, whether or not the access token of its latest refresh has expired. They
    /// are reported "across every app client in the user pool"
    /// (`ListUserSessions` in this service's model), so the app client a lineage
    /// belongs to narrows nothing. The SSO sessions are the unexpired browser
    /// sessions that user's hosted sign-ins established.
    ///
    /// The user is identified by its immutable id, so a token issued to a user
    /// that was deleted and created again under the same name belongs to the
    /// earlier user's sessions and not to this one's.
    ///
    /// A PURE read: nothing is swept, revoked or expired here, so asking changes
    /// nothing a later caller sees.
    #[must_use]
    pub fn user_sessions(&self, pool: &UserPool, user: &User, now: SystemTime) -> Vec<UserSession> {
        let mut sessions: Vec<UserSession> = self
            .token_sessions_by_lineage(&pool.id, &user.sub, now)
            .into_values()
            .collect();

        // The browser sessions the pool's hosted pages established for this same
        // user, each identified by the stored user its own name resolves to.
        for (id, hosted) in &self.hosted_sessions {
            let of_this_user = hosted.user_pool_id == pool.id
                && pool
                    .user(&hosted.username)
                    .is_some_and(|stored| stored.sub == user.sub);
            if !of_this_user || hosted.expires_at <= now {
                continue;
            }
            sessions.push(UserSession {
                session_id: session_id(SSO_SESSION_ID_PREFIX, id),
                session_type: SSO_SESSION_TYPE.to_string(),
                client_id: None,
                created_at: hosted.started_at,
                last_active_at: hosted.started_at,
                activity: hosted.activity.clone(),
            });
        }

        sessions.sort_by_key(UserSession::listing_key);
        sessions
    }

    /// The ACTIVE token sessions of the user `sub` in the pool `user_pool_id` as
    /// of `now`, keyed by the sign-in lineage each one IS
    /// ([`TokenRecord::origin`]).
    ///
    /// One entry per lineage, folded from every token of it this service still
    /// holds: the earliest token of the lineage dates the sign-in and the latest
    /// dates the last activity on it, so a refresh moves the session's last
    /// activity. A lineage with no token left — every one of them revoked by a
    /// sign-out, a revocation or the session cap, or taken by the clock — is no
    /// longer an active session, and one whose refresh token is still live is.
    /// A machine-to-machine token is issued to an app client rather than to a
    /// user, so it is no session of one.
    ///
    /// Both the listing of a user's sessions and the cap that bounds how many of
    /// them a user may hold read the sessions from here, so neither can count a
    /// session the other does not.
    ///
    /// A PURE read: nothing is swept, revoked or expired here.
    #[must_use]
    pub(super) fn token_sessions_by_lineage(
        &self,
        user_pool_id: &str,
        sub: &str,
        now: SystemTime,
    ) -> BTreeMap<String, UserSession> {
        let mut token_sessions: BTreeMap<String, UserSession> = BTreeMap::new();
        for record in self.issued_tokens.values() {
            let of_this_user = record.user_pool_id == user_pool_id
                && record.sub == sub
                && record.kind != TokenKind::ClientCredentials;
            if !of_this_user || record.revoked || record.expires_at <= now {
                continue;
            }
            let session = token_sessions
                .entry(record.origin.clone())
                .or_insert_with(|| UserSession {
                    session_id: token_session_id(&record.origin),
                    session_type: TOKEN_SESSION_TYPE.to_string(),
                    client_id: Some(record.client_id.clone()),
                    created_at: record.issued_at,
                    last_active_at: record.issued_at,
                    activity: record.activity.clone(),
                });
            session.created_at = session.created_at.min(record.issued_at);
            // The device, the address and the place the session is reported as last
            // active from are the LATEST generation's, which is what "Amazon Cognito
            // overwrites this value on each sign-in, refresh, and rotation"
            // (`SessionDescriptionType.DeviceType`) leaves: a tie keeps the activity
            // already folded in, so one instant's generations do not reorder the answer.
            if record.issued_at > session.last_active_at {
                session.activity = record.activity.clone();
            }
            session.last_active_at = session.last_active_at.max(record.issued_at);
        }
        token_sessions
    }

    /// Bring the user `sub` of the pool `user_pool_id` within that pool's cap on
    /// active token sessions, leaving room for the session the authentication
    /// running now is about to establish.
    ///
    /// "When a user reaches this limit, the next successful authentication
    /// automatically evicts that user's least recently used token session before
    /// it creates the new session. Lowering this value doesn't evict existing
    /// sessions on its own; the user is brought back within the limit on their
    /// next sign-in" (`UserPoolTokenSessionConfigType.MaxPerUser` in this
    /// service's model): so this runs at each sign-in that establishes a session,
    /// evicts as many of the least recently used sessions as it takes to leave
    /// the user holding the cap once the new one joins them, and evicting a
    /// session revokes the tokens that ARE it — the refresh token of that sign-in
    /// included, so a refresh of an evicted session is refused like any other
    /// revoked token.
    ///
    /// The sessions a pool tracks are what the cap bounds, so a pool whose
    /// server-side session tracking is off evicts nothing: with tracking
    /// `DISABLED` its session configuration is "retained but dormant"
    /// (`SetUserPoolSessionConfiguration.UserSessionTracking`).
    pub(super) fn evict_token_sessions_past_cap(
        &mut self,
        user_pool_id: &str,
        sub: &str,
        now: SystemTime,
    ) {
        let Some(pool) = self.pool(user_pool_id) else {
            return;
        };
        if !pool.tracks_user_sessions() {
            return;
        }
        let cap = usize::try_from(pool.session_configuration().max_sessions_per_user)
            .unwrap_or_default();
        // Room for the session this authentication establishes next: the user may
        // hold the cap once it joins the ones kept here.
        let keep = cap.saturating_sub(1);

        let sessions = self.token_sessions_by_lineage(user_pool_id, sub, now);
        if sessions.len() <= keep {
            return;
        }
        // Least recently used first, the lineage breaking a tie: two sessions last
        // active at the same instant still take a total order, so which one is
        // evicted does not depend on the order the records happen to be stored in.
        let mut least_recently_used: Vec<(SystemTime, String)> = sessions
            .into_iter()
            .map(|(origin, session)| (session.last_active_at, origin))
            .collect();
        least_recently_used.sort();
        let evicted = least_recently_used.len().saturating_sub(keep);
        let lineages: Vec<String> = least_recently_used
            .into_iter()
            .take(evicted)
            .map(|(_last_active_at, origin)| origin)
            .collect();
        for origin in lineages {
            self.revoke_token_lineage(user_pool_id, &origin);
        }
    }

    /// The id of the session the access token `access_token` belongs to, or
    /// `None` when this service issued no such token.
    ///
    /// "The IsCurrentSession field identifies the session that the calling access
    /// token belongs to" (`ListUserSessions` in this service's model): a token
    /// belongs to the sign-in lineage its record names, so the session it belongs
    /// to is that lineage's.
    #[must_use]
    pub fn session_id_of_token(&self, access_token: &str) -> Option<String> {
        self.token(access_token)
            .map(|record| token_session_id(&record.origin))
    }

    /// End the ACTIVE session `session` of the user `sub` in the pool
    /// `user_pool_id` as of `now`, answering whether one was ended.
    ///
    /// "Amazon Cognito revokes all refresh and access tokens that are associated
    /// with the session and deletes the session record" (`AdminRevokeUserSession`
    /// in this service's model), and "You can revoke either a token session or an
    /// SSO session" (the same sentence), so the id decides what is ended: a TOKEN
    /// session is the sign-in lineage the id names, whose every token — the
    /// refresh credential included — is revoked, which is also what deletes the
    /// session, since a lineage with no live token left is no session; an SSO
    /// session is the browser session the id names, which is removed outright.
    ///
    /// Only the sessions of THIS user answer, each identified by the stored user's
    /// immutable id, so an id naming another user's session ends nothing here and
    /// is reported as a session that cannot be found
    /// ([`SESSION_NOT_FOUND_MESSAGE`]) — as is one already revoked, one the clock
    /// has ended and one nothing opened.
    pub fn revoke_user_session(
        &mut self,
        user_pool_id: &str,
        sub: &str,
        session: &str,
        now: SystemTime,
    ) -> bool {
        // The TOKEN sessions of this user, read exactly as the listing reads them,
        // so a revocation can name every session a listing reported and no other.
        let lineage = self
            .token_sessions_by_lineage(user_pool_id, sub, now)
            .into_iter()
            .find(|(_origin, held)| held.session_id == session)
            .map(|(origin, _held)| origin);
        if let Some(origin) = lineage {
            self.revoke_token_lineage(user_pool_id, &origin);
            return true;
        }

        // Otherwise the browser session of a hosted sign-in, identified by the
        // stored user its own name resolves to.
        let hosted = {
            let Some(pool) = self.pool(user_pool_id) else {
                return false;
            };
            self.hosted_sessions
                .iter()
                .find(|(id, held)| {
                    held.user_pool_id == user_pool_id
                        && held.expires_at > now
                        && session_id(SSO_SESSION_ID_PREFIX, id) == session
                        && pool
                            .user(&held.username)
                            .is_some_and(|stored| stored.sub == sub)
                })
                .map(|(id, _held)| id.clone())
        };
        match hosted {
            Some(id) => self.end_hosted_session(&id).is_some(),
            None => false,
        }
    }
}

/// The id the TOKEN session of the sign-in lineage `origin` is named by
/// ([`TokenRecord::origin`], the `origin_jti` every token of that sign-in
/// carries).
///
/// One reading for every surface that names a token session: the id a listing
/// reports it under, the id the tokens of the sign-in state as their `sid` claim
/// and the id a revocation names it by are the same value, derived from the
/// lineage the session IS — so a client that read the claim can name the session
/// a listing shows it, and a refresh of the session, which joins that lineage,
/// keeps the id.
#[must_use]
pub fn token_session_id(origin: &str) -> String {
    session_id(TOKEN_SESSION_ID_PREFIX, origin)
}

/// The id the session stored under `key` is reported under: `prefix` followed by
/// [`SESSION_ID_BODY_LENGTH`] lowercase alphanumeric characters derived from
/// `key`.
///
/// `SessionIdType` fixes the FORM of the value (`^(tkn|sso)[a-z0-9]{25}$`) and
/// the value identifies one session, so it is derived from what this service
/// already holds that session under — the sign-in lineage of a token session, the
/// opaque id of a browser session — rather than drawn fresh: a listing read twice
/// reports one session under one id, two sessions take different ids, and nothing
/// of the key can be read back out of the digest the id is spelled from.
fn session_id(prefix: &str, key: &str) -> String {
    use ::sha2::Digest as _;

    let digest = ::sha2::Sha256::digest(key.as_bytes());
    let leading: [u8; 16] = digest
        .get(..16)
        .and_then(|leading| leading.try_into().ok())
        .unwrap_or_default();
    // The digest read as one number, spelled in the 36 characters the pattern's
    // body allows, which is what makes the body lowercase alphanumeric.
    let alphabet = LOWERCASE_ALPHANUMERIC_ALPHABET;
    let base = alphabet.len() as u128;
    let mut remaining = u128::from_be_bytes(leading);
    let mut body = String::with_capacity(SESSION_ID_BODY_LENGTH);
    for _ in 0..SESSION_ID_BODY_LENGTH {
        let index = usize::try_from(remaining % base).unwrap_or_default();
        body.push(char::from(alphabet[index.min(alphabet.len() - 1)]));
        remaining /= base;
    }
    format!("{prefix}{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a session id is the kind's prefix followed by 25 lowercase
    /// alphanumeric characters, the same on every derivation from one stored key
    /// and different for different keys.
    ///
    /// The rows span what the rule generalises over: the two kinds of session,
    /// keys of the two forms this service stores sessions under (a hyphenated
    /// sign-in lineage and an opaque browser-session id), a key that differs from
    /// another in one character, and an empty key.
    #[test]
    fn a_session_id_takes_the_modelled_form_for_every_stored_key() {
        let rows: &[(&str, &str, &str)] = &[
            (
                "a sign-in lineage",
                TOKEN_SESSION_ID_PREFIX,
                "6ff1a0c2-4d6c-4f52-9a9a-0f1b3c5d7e90",
            ),
            (
                "another sign-in lineage differing in one character",
                TOKEN_SESSION_ID_PREFIX,
                "6ff1a0c2-4d6c-4f52-9a9a-0f1b3c5d7e91",
            ),
            (
                "an opaque browser-session id",
                SSO_SESSION_ID_PREFIX,
                "VGhlIGJyb3dzZXIgc2Vzc2lvbg",
            ),
            ("an empty key", SSO_SESSION_ID_PREFIX, ""),
        ];
        let mut minted: Vec<String> = Vec::new();
        for (case, prefix, key) in rows {
            let id = session_id(prefix, key);
            let body = id.strip_prefix(prefix).unwrap_or_default();
            assert_eq!(
                body.len(),
                SESSION_ID_BODY_LENGTH,
                "case {case:?}: expected {SESSION_ID_BODY_LENGTH} characters after {prefix:?}, got {id:?}"
            );
            assert!(
                body.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
                "case {case:?}: expected lowercase alphanumerics after {prefix:?}, got {id:?}"
            );
            let again = session_id(prefix, key);
            assert_eq!(
                again, id,
                "case {case:?}: expected the id of one key to be stable, got {again:?} after {id:?}"
            );
            assert!(
                !minted.contains(&id),
                "case {case:?}: expected an id no other key took, got {id:?} among {minted:?}"
            );
            minted.push(id);
        }
    }
}
