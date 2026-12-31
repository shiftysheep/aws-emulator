// SPDX-License-Identifier: CC0-1.0

//! Minting the TOKENS of one sign-in, and resolving the user an access token names.
//!
//! One concern of [`super::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState`]:
//! every triple this service issues is minted here — the sign-in's own
//! ([`super::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::issue_tokens`]),
//! the rotated and the refreshed ones, and the machine-to-machine token of an app client —
//! so the claims a pool stamps into a token are computed in ONE place and the operations
//! that mint one cannot drift apart. Beside them is the reading every self-service
//! operation identifies its caller by, which resolves the stored record of a presented
//! access token.
//!
//! The members moved here unchanged from `state.rs`, which the file-length rule split: their
//! callers reach them through the same state struct.

use super::*;

/// The sign-in a generation of tokens CONTINUES rather than performs: what the record of
/// the refresh token it was presented holds about the authentication that established the
/// session.
///
/// A refresh "receive[s] new ID and access tokens when you pass a `REFRESH_TOKEN`
/// parameter with a valid refresh token as the value" (`InitiateAuth.AuthFlow` in this
/// service's model), which is not a new authentication: the tokens it mints join the
/// session that sign-in established, so they carry its lineage and state ITS
/// authentication time. Only the per-token claims (`jti`, `iat`, `exp`) are the new
/// generation's own.
#[derive(Debug, Clone)]
pub(super) struct ContinuedSignIn {
    /// The `origin_jti` the continued sign-in opened ([`TokenRecord::origin`]), which the
    /// tokens minted for it join, so a revocation naming any token of the session reaches
    /// them all.
    pub origin: String,
    /// When that sign-in authenticated the user ([`TokenRecord::authenticated_at`]),
    /// which is what the minted tokens state as their `auth_time`.
    pub authenticated_at: SystemTime,
}

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// The stored pool and user that an ACCESS token identifies as the currently
    /// signed-in user, as of `now`.
    ///
    /// The self-service half of this API identifies its user by the `AccessToken`
    /// the sign-in returned and models no `UserPoolId` or `Username` member at
    /// all, so the stored token record is what names the pool and the user:
    /// `ListDevices.AccessToken` is "a valid access token that Amazon Cognito
    /// issued to the currently signed-in user" (this service's model). Only an
    /// access token answers — an id or refresh token names its user too, but it
    /// is not the token the member asks for.
    ///
    /// An access token the pool issued is then checked against what it
    /// AUTHORIZES: each of these operations "must include the scope
    /// `aws.cognito.signin.user.admin`" (this service's model), so a live access
    /// token that does not carry it authorizes none of them
    /// ([`TokenRecord::authorizes_user_self_service`]). WHICH refusal that earns
    /// follows from what the token IS: a client-credentials token identifies an
    /// app client and no user, and its scopes are a resource server's, so it is
    /// refused as an access token whose scopes do not cover the call
    /// ([`TokenRejection::ClientCredentialsScopes`]), while a user's own token
    /// that a pre token generation trigger suppressed the scope out of is refused
    /// as a token that does not authorize the call at all, with nothing said about
    /// the scopes it carries ([`TokenRejection::MissingRequiredScopes`], which
    /// carries the sentence every refusal of the token itself does).
    ///
    /// A PURE read: a token the clock has already expired is refused where it
    /// stands rather than swept, so asking changes nothing a later caller sees.
    ///
    /// What the token NAMES is then resolved in one order — the pool, the app
    /// client, the user, that user's own state, and last the token's own state —
    /// so every operation authorized by an access token tells a caller the same
    /// thing about the same state, and a refusal reports the resource that is
    /// gone, or the user state a caller has to act on, rather than the token
    /// ([`TokenRejection`], whose order this is; it is the order the refresh
    /// surfaces read a refresh token in too, [`RefreshTokenRefusal`]).
    pub fn signed_in_user(
        &self,
        access_token: &str,
        now: SystemTime,
    ) -> Result<(&UserPool, &User), TokenRejection> {
        // A value no record resolves is still checked against the key the pool it names
        // publishes, so a token rewritten after it was signed is refused as the signature
        // this service could not verify rather than as a value it never issued
        // ([`Self::unissued_access_token_rejection`]).
        let record = self
            .issued_tokens
            .get(access_token)
            .ok_or_else(|| self.unissued_access_token_rejection(access_token))?;
        if !record.is_access_token() {
            return Err(TokenRejection::NotAnAccessToken);
        }
        // A live access token still has to AUTHORIZE this half of the API: one
        // whose scopes do not include the self-service scope identifies no
        // signed-in user here, whoever it was issued to — and a token a
        // client-credentials grant issued was never issued to a user at all,
        // which is the refusal that names its scopes.
        if !record.authorizes_user_self_service() {
            return Err(if record.kind == TokenKind::ClientCredentials {
                TokenRejection::ClientCredentialsScopes
            } else {
                TokenRejection::MissingRequiredScopes
            });
        }
        // The pool the token NAMES is resolved before the user it names: a token
        // is a self-contained credential whose issuer is one pool of this service
        // ([`UserPool::issuer`]), so a token presented after that pool was
        // deleted resolves no pool — the resource the refusal then reports, by
        // the id the token carries ([`TokenRejection::PoolGone`]), rather than
        // reporting the token itself as one this service cannot resolve.
        let pool = self
            .pool(&record.user_pool_id)
            .ok_or_else(|| TokenRejection::PoolGone(record.user_pool_id.clone()))?;
        // Then the APP CLIENT it names, for the same reason: an access token is
        // issued for one app client of that pool and its claims name it, and
        // deleting an app client ends what its tokens authorize — so a token of a
        // deleted app client identifies no signed-in user, whatever the user it
        // names is doing.
        if !pool.clients.contains_key(&record.client_id) {
            return Err(TokenRejection::ClientGone(record.client_id.clone()));
        }
        // The record points at the user by name, and a name can be taken again:
        // the stored user it finds is the one this token was issued to only when
        // it still carries the same id. A name NOTHING holds any more resolves no
        // user at all, while a name a LATER user holds resolves that user — whose
        // own state is what the refusal reports, because that is the state a
        // caller has to act on: a registration waiting on its confirmation is
        // reported as one, and any other user holding the name means the token is
        // simply not that user's.
        let Some(user) = pool.user(&record.username) else {
            return Err(TokenRejection::UserGone);
        };
        if user.sub != record.sub {
            return Err(if user.status == UserStatus::Unconfirmed {
                TokenRejection::UserNotConfirmed
            } else {
                TokenRejection::UserReplaced
            });
        }
        // A DEACTIVATED user authorizes nothing while it stays deactivated:
        // `AdminDisableUser` "deactivates a user profile and revokes all access
        // tokens for the user" (this service's model). Its own state is reported
        // AHEAD of the token's, for the reason the refresh reading states
        // ([`RefreshTokenRefusal`]): a caller told only that its token was revoked
        // would re-authenticate, which this same state refuses, while the user's
        // state tells it what has to change. Activating the user again leaves the
        // tokens that deactivation revoked revoked, so the refusal that follows is
        // the token's own.
        if !user.enabled {
            return Err(TokenRejection::UserDisabled);
        }
        // A registration the user never confirmed authorizes no self-service call
        // of its own either, and the operations that resolve a token declare
        // `UserNotConfirmedException` — "thrown when a user isn't confirmed
        // successfully" (this service's model) — for exactly that state.
        if user.status == UserStatus::Unconfirmed {
            return Err(TokenRejection::UserNotConfirmed);
        }
        // A user Amazon Cognito is waiting on a new password from authorizes no
        // self-service call until that password is set: a live access token
        // issued before the reset was asked for still resolves to this user, and
        // the operations that resolve one all declare
        // `PasswordResetRequiredException` — "thrown when a password reset is
        // required" (this service's model) — so the stored status is read here,
        // once, rather than by each of them.
        if user.status == UserStatus::ResetRequired {
            return Err(TokenRejection::PasswordResetRequired);
        }
        // Last, the TOKEN's own state: a record this emulator issued and has since
        // REVOKED — a sign-out of its user, or a revocation of its sign-in lineage
        // — is refused AS revoked, which is a different answer from the one a
        // value this service cannot resolve to an access token at all gets; and a
        // record the clock is past is refused for its lifetime.
        if record.revoked {
            return Err(TokenRejection::Revoked);
        }
        if record.expires_at <= now {
            return Err(TokenRejection::Expired);
        }
        Ok((pool, user))
    }

    /// Issue the access / id / refresh token triple for `username` on
    /// `client_id`, record all three, and return the modelled result.
    ///
    /// Every claim comes from stored state: the `sub` and `username` from the
    /// stored user, its `cognito:groups` from the groups the stored user belongs
    /// to, `client_id` from the stored app client, the issuer from the stored
    /// pool's Region, issuer configuration and id ([`UserPool::issuer`]), and
    /// each lifetime from the app client's validity
    /// settings — each of them as the pool's pre-token-generation function left it
    /// (`overrides`, which is what that function answered and
    /// [`lambda_triggers::TokenOverrides::none`] for a generation that invoked none). The
    /// access and id tokens are signed with the POOL's key pair, so a verifier
    /// can check them against the key set that pool publishes; the refresh token
    /// is an OPAQUE credential ([`mint_refresh_token`]), sealed under this
    /// service's own key and vended in JWE compact serialization, that carries no
    /// claim its holder can read. `None` when the pool, the client or the user is
    /// gone, when the signature could not be computed, or when no refresh
    /// credential was minted — never a token nothing signed.
    ///
    /// Tokens the clock has already expired are swept first, and the oldest are
    /// evicted if the store is still at [`MAX_ISSUED_TOKENS`], so repeated
    /// sign-ins cannot grow this map without limit.
    #[allow(clippy::too_many_arguments)]
    pub fn issue_tokens(
        &mut self,
        user_pool_id: &str,
        client_id: &str,
        username: &str,
        now: SystemTime,
        credentials: &::emulator_server::CredentialStore,
        overrides: &lambda_triggers::TokenOverrides,
        authentication: &Authentication,
        activity: &SessionActivity,
    ) -> Option<AuthenticationResultType> {
        let refresh_token = mint_refresh_token(credentials, self.refresh_token_key())?;
        self.mint_tokens(
            user_pool_id,
            client_id,
            username,
            now,
            Some(refresh_token),
            None,
            overrides,
            // This sign-in authenticated no device of its own, so its access
            // token states none.
            None,
            // A sign-in made through this API authorizes the user self-service
            // operations rather than a grant's scopes, which is what
            // [`Self::mint_tokens`] gives a generation that names none.
            None,
            authentication,
            activity,
        )
    }

    /// Issue a fresh triple that CONTINUES the sign-in lineage of
    /// `presented_refresh_token`, for a refresh that rotates the submitted
    /// refresh token out: the new tokens carry the submitted token's
    /// `origin_jti`, so they were "generated by" it (`RevokeToken` in this
    /// service's model) and a revocation naming either one reaches them all.
    /// Otherwise identical to [`issue_tokens`].
    #[allow(clippy::too_many_arguments)]
    pub fn issue_rotated_tokens(
        &mut self,
        user_pool_id: &str,
        client_id: &str,
        username: &str,
        now: SystemTime,
        presented_refresh_token: &str,
        credentials: &::emulator_server::CredentialStore,
        overrides: &lambda_triggers::TokenOverrides,
        activity: &SessionActivity,
    ) -> Option<AuthenticationResultType> {
        let continued = self.continued_sign_in(presented_refresh_token);
        // The tokens continue a SIGN-IN, so they state the authentication that sign-in
        // performed: the methods the record of the presented refresh token holds
        // ([`TokenRecord::authentication`]), rather than methods this exchange proved,
        // which are none.
        let authentication = self.recorded_authentication(presented_refresh_token);
        // And the DEVICE that sign-in was made from, which the whole lineage carries: the
        // replacement refresh token belongs to the same session, so the device condition a
        // pool that remembers devices puts on refreshing it goes on applying
        // ([`Self::resolve_refresh_token`]).
        let device_key = self.recorded_device_key(presented_refresh_token);
        let refresh_token = mint_refresh_token(credentials, self.refresh_token_key())?;
        self.mint_tokens(
            user_pool_id,
            client_id,
            username,
            now,
            Some(refresh_token),
            continued,
            overrides,
            device_key.as_deref(),
            None,
            &authentication,
            activity,
        )
    }

    /// Issue the access / id token pair for a sign-in that REUSES the refresh token the
    /// caller presented, record both, and return the modelled result.
    ///
    /// `InitiateAuth`'s `AuthFlow`: "REFRESH_TOKEN_AUTH and REFRESH_TOKEN — Receive new
    /// ID and access tokens when you pass a `REFRESH_TOKEN` parameter with a valid
    /// refresh token as the value" (this service's model). The refresh token in force
    /// stays the one the caller already holds, so none is minted and the result carries
    /// no `RefreshToken` member. Otherwise identical to [`issue_tokens`], whose claim
    /// building it shares.
    #[allow(clippy::too_many_arguments)]
    pub fn refresh_tokens(
        &mut self,
        user_pool_id: &str,
        client_id: &str,
        username: &str,
        now: SystemTime,
        presented_refresh_token: &str,
        overrides: &lambda_triggers::TokenOverrides,
        activity: &SessionActivity,
    ) -> Option<AuthenticationResultType> {
        let continued = self.continued_sign_in(presented_refresh_token);
        let authentication = self.recorded_authentication(presented_refresh_token);
        let device_key = self.recorded_device_key(presented_refresh_token);
        self.mint_tokens(
            user_pool_id,
            client_id,
            username,
            now,
            None,
            continued,
            overrides,
            device_key.as_deref(),
            None,
            &authentication,
            activity,
        )
    }

    /// The DEVICE the sign-in of the token `token` was made from
    /// ([`TokenRecord::device_key`]), or `None` for a sign-in made on a pool that
    /// remembers no device and for a token this emulator did not issue.
    ///
    /// Every token minted into that sign-in's lineage states the same device, so a
    /// rotation of its refresh token leaves the session bound to the device it was issued
    /// to rather than unbinding it ([`Self::resolve_refresh_token`]).
    pub(super) fn recorded_device_key(&self, token: &str) -> Option<String> {
        self.issued_tokens
            .get(token)
            .and_then(|record| record.device_key.clone())
    }

    /// The authentication the sign-in of the token `token` performed
    /// ([`TokenRecord::authentication`]), or one this service states no method of when
    /// this emulator issued no such token — in which case the tokens minted next state
    /// no method either, rather than claiming one nothing proved.
    pub(super) fn recorded_authentication(&self, token: &str) -> Authentication {
        self.issued_tokens
            .get(token)
            .map_or_else(Authentication::unstated, |record| {
                Authentication::of_recorded(&record.authentication)
            })
    }

    /// The sign-in the token `token` belongs to — its lineage
    /// ([`TokenRecord::origin`]) and the instant it authenticated the user
    /// ([`TokenRecord::authenticated_at`]) — or `None` when this emulator issued no
    /// such token, in which case the tokens minted next establish a session of their
    /// own.
    pub(super) fn continued_sign_in(&self, token: &str) -> Option<ContinuedSignIn> {
        self.issued_tokens
            .get(token)
            .map(|record| ContinuedSignIn {
                origin: record.origin.clone(),
                authenticated_at: record.authenticated_at,
            })
    }

    /// Issue the machine-to-machine access token of the app client `client_id`
    /// in `user_pool_id`, carrying `scopes`, record it, and return the modelled
    /// result.
    ///
    /// "Issues an access token for machine-to-machine (M2M) authorization. Your
    /// app client provides its client ID and secret, and receives an access
    /// token that authorizes requests to your resource servers"
    /// (`GetClientToken` in this service's model): the token is issued to the
    /// APP CLIENT, so its subject is that client's id, it carries no user claim
    /// and no id or refresh token is minted beside it. Its lifetime is the app
    /// client's own configured access-token validity — the same setting that
    /// bounds every other access token this client issues — and it is signed
    /// with the POOL's key pair and names that key by `kid`, so a resource
    /// server verifies it against the key set that pool publishes.
    ///
    /// `overrides` is what the pool's pre-token-generation function asked of this token
    /// ([`crate::state::lambda_triggers::TokenOverrides`]), which — like every other token
    /// this service mints — is applied to the claims the stored state computed and to the
    /// scopes the grant authorized, before anything is signed. A grant that invoked no
    /// function hands this nothing to apply.
    ///
    /// `None` when the pool or the app client is gone, or when the signature
    /// could not be computed — never a token nothing signed.
    ///
    /// Tokens the clock has already expired are swept first, and the oldest are
    /// evicted if the store is still at [`MAX_ISSUED_TOKENS`], exactly as a
    /// sign-in's are.
    pub fn issue_client_token(
        &mut self,
        user_pool_id: &str,
        client_id: &str,
        scopes: &[String],
        now: SystemTime,
        overrides: &crate::state::lambda_triggers::TokenOverrides,
    ) -> Option<ClientAuthenticationResultType> {
        let (issuer, signing_keys, access_ttl) = {
            let pool = self.user_pools.get(user_pool_id)?;
            let client = pool.clients.get(client_id)?;
            (pool.issuer(), pool.signing_keys.clone(), client.access_token_ttl())
        };

        // The scopes this token is authorized for: the ones the grant authorized, plus the
        // ones the function added, less the ones it suppressed — the same merge a user's own
        // access token applies ([`crate::state::lambda_triggers::TokenOverrides::access_scopes`]),
        // and what both the `scope` claim below and the record of the token carry.
        let scopes = overrides.access_scopes(scopes.to_vec());

        let issued_at = unix_seconds(now);
        let jti = new_uuid();
        // The expiry is derived from the app client's configured validity, which
        // a caller chose, so both sums are CHECKED and computed before anything
        // is stored: a validity whose expiry cannot be represented issues no
        // token at all rather than storing half a record.
        let expires_at = now.checked_add(access_ttl)?;
        let exp = expiry_claim(issued_at, access_ttl)?;
        let mut claims = serde_json::json!({
            "sub": client_id,
            "iss": issuer,
            "client_id": client_id,
            "token_use": "access",
            // An access token's granted scopes are carried as "a list of
            // space-delimited, case-sensitive strings" (RFC 6749 §3.3), in the
            // order the grant authorized them.
            "scope": scopes.join(" "),
            "iat": issued_at,
            "exp": exp,
            "jti": jti.clone(),
        });
        // Last of all, what the pre-token-generation function asked this token's own claims
        // to be: it customises what the state computed above, so it is applied once every
        // computed claim is in place and before anything is signed.
        overrides.apply_to_access_token(&mut claims, client_id);
        let access_token = signed_jws(&claims, signing_keys.for_use(SigningKeyUse::AccessToken))?;

        self.issued_tokens
            .retain(|_, record| record.expires_at > now);
        evict_oldest_until(
            &mut self.issued_tokens,
            MAX_ISSUED_TOKENS.saturating_sub(1),
            |record| record.expires_at,
        );
        self.issued_tokens.insert(
            access_token.clone(),
            TokenRecord {
                user_pool_id: user_pool_id.to_string(),
                client_id: client_id.to_string(),
                // Issued to the app client, not to a user: the record names the
                // client as its subject and no user at all.
                username: String::new(),
                sub: client_id.to_string(),
                kind: TokenKind::ClientCredentials,
                // The scopes this grant authorized, which are what the token's
                // `scope` claim above carries.
                scopes: scopes.clone(),
                // Issued alone, with no `origin_jti` claim to share: its own
                // `jti` is its lineage, so no revocation of a sign-in's tokens
                // reaches it.
                origin: jti,
                // Issued to the app client itself, which authenticated no user: there
                // is no sign-in whose methods this record could state.
                authentication: Vec::new(),
                // Issued to the app client, which authenticated no user: the record holds
                // the instant it was issued, and the token states no `auth_time` claim.
                authenticated_at: now,
                issued_at: now,
                expires_at,
                revoked: false,
                // Issued to the app client itself: no sign-in of a user, so no device
                // a sign-in was made from.
                device_key: None,
                rotated_out_at: None,
                // Issued to the app client rather than to a user, so it belongs to no
                // session whose activity a listing could report.
                activity: SessionActivity::unobserved(),
            },
        );

        Some(ClientAuthenticationResultType {
            access_token: Some(access_token),
            // "The number of seconds until the access token expires"
            // (`ClientAuthenticationResultType.ExpiresIn` in this service's
            // model).
            expires_in: i32::try_from(access_ttl.as_secs()).unwrap_or(i32::MAX),
            // "The type of the token. For example, `Bearer`"
            // (`ClientAuthenticationResultType.TokenType`), which is the type a
            // bearer access token of this API is presented as.
            token_type: Some("Bearer".to_string()),
        })
    }

    /// The one token-minting path behind [`issue_tokens`] and [`refresh_tokens`]:
    /// `refresh_token` is the opaque refresh credential to record and report beside the
    /// access and id tokens, and `None` for a refresh that reuses the one the caller
    /// already holds, so the two entry points cannot disagree about a claim.
    ///
    /// Every token it SIGNS is signed with the POOL's key pair and names that key by
    /// `kid`, so a verifier can check it against the key set the pool publishes; a token
    /// whose signature could not be computed is not issued at all ([`signed_jws`]). The
    /// refresh credential is signed by nothing and carries no claims: it is opaque to
    /// its holder, and the record this writes for it is the only place its sign-in is
    /// stated.
    ///
    /// `continued` is the sign-in these tokens CONTINUE — the one the refresh token a
    /// refresh presented belongs to ([`ContinuedSignIn`]), whose lineage they join and
    /// whose authentication time they state — and `None` establishes a session, which is
    /// what a first sign-in does.
    ///
    /// The `iss` claim is the minting pool's own issuer ([`UserPool::issuer`]):
    /// the base that pool publishes its discovery document and key set under, which
    /// its stored endpoint, Region, issuer configuration and id render, so a token
    /// announces the same issuer however its holder addressed this emulator, and
    /// that issuer is the discovery root a verifier resolves the pool's key set
    /// from.
    /// `device_key` is the device whose own proof of possession completed this
    /// sign-in ([`Self::issue_tokens_for_device`]), which the access token
    /// states as its `device_key` claim, and `None` for a sign-in no device
    /// authenticated.
    ///
    /// `granted_scopes` are the scopes the GRANT this generation completes
    /// authorized — the ones a hosted authorization-code grant was issued for
    /// ([`crate::state::AuthorizationCode`]) — which are what its access token is
    /// authorized for; `None` is a sign-in made through this API, whose access token
    /// authorizes the user self-service operations instead.
    ///
    /// `authentication` is what AUTHENTICATED this sign-in, which the identity token
    /// states as its `acr` and `amr` claims and every record of the triple holds, so a
    /// refresh of it states the same authentication ([`Authentication`]).
    ///
    /// `activity` is what the request minting these tokens was made from
    /// ([`SessionActivity`]), which every record of the generation holds: the session they
    /// belong to is reported as last active from the activity of its LATEST generation, so
    /// a refresh and a rotation move it the way the model states they do.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn mint_tokens(
        &mut self,
        user_pool_id: &str,
        client_id: &str,
        username: &str,
        now: SystemTime,
        refresh_token: Option<String>,
        continued: Option<ContinuedSignIn>,
        overrides: &lambda_triggers::TokenOverrides,
        device_key: Option<&str>,
        granted_scopes: Option<&[String]>,
        authentication: &Authentication,
        activity: &SessionActivity,
    ) -> Option<AuthenticationResultType> {
        // The authentication EVENT this generation's tokens belong to: both tokens of one
        // sign-in carry its id, and so does the record the pool's threat protection logs
        // for that sign-in ([`auth_events`]) — "you can use the `event_id` claim to
        // correlate a token with the sign-in event that issued it". An attempt still
        // WAITING on a challenge was already logged when it started, so the tokens that
        // finish it carry THAT event's id; a sign-in with no event open yet mints one here
        // and leaves it for the log of this same attempt to take.
        let event_id = {
            let user = self
                .user_pools
                .get_mut(user_pool_id)?
                .user_mut(username)?;
            match user.open_attempt_event_id() {
                // The attempt is already logged, so the minting leaves nothing for a later
                // event to take: these tokens belong to THAT event.
                Some(logged) => {
                    user.minted_event_id = None;
                    logged
                }
                None => {
                    let minted = auth_events::new_event_id();
                    user.minted_event_id = Some(minted.clone());
                    minted
                }
            }
        };

        let TokenInputs {
            issuer,
            sub,
            stored_username,
            attribute_claims,
            groups,
            role_claims,
            signing_keys,
            acr_configuration,
            tracks_user_sessions,
            access_ttl,
            id_ttl,
            refresh_ttl,
        } = {
            let pool = self.user_pools.get(user_pool_id)?;
            let client = pool.clients.get(client_id)?;
            let user = pool.user(username)?;
            TokenInputs {
                issuer: pool.issuer(),
                sub: user.sub.clone(),
                stored_username: user.username.clone(),
                // The attributes this app client has READ ACCESS to are the ones
                // its identity tokens state: `ReadAttributes` authorizes the
                // signed-in user to "read their own attribute value for any
                // attribute in this list"
                // (`CreateUserPoolClient.ReadAttributes` in this service's
                // model), and an identity token is where that value is read —
                // so a client configured with a narrower list issues tokens
                // carrying that much of the profile and no more, exactly as its
                // `GetUser` reports that much of it.
                attribute_claims: tokens::attribute_claims(&user.attributes)
                    .into_iter()
                    .filter(|(name, _claim)| client.reads_attribute(name))
                    .collect(),
                groups: pool.user_group_claim_names(user),
                role_claims: pool.user_group_role_claims(user),
                signing_keys: pool.signing_keys.clone(),
                acr_configuration: pool.acr_configuration.clone(),
                tracks_user_sessions: pool.tracks_user_sessions(),
                access_ttl: client.access_token_ttl(),
                id_ttl: client.id_token_ttl(),
                refresh_ttl: client.refresh_token_ttl(),
            }
        };

        // What the pool's pre-token-generation function asked these tokens to carry, where
        // one ran and answered: the group configuration it replaced the user's stored
        // memberships with, the scopes it added to or took out of the access token's grant,
        // and (below, once every computed claim is in place) the claims it gave values for
        // or suppressed. A generation that invoked no function overrides none of it.
        let (groups, role_claims) = overrides.group_claims(groups, role_claims);

        let issued_at = unix_seconds(now);
        // A generation that continues no sign-in ESTABLISHES a session, and it is the
        // authentication being performed right now; one that continues the sign-in its
        // refresh token names joins the session that sign-in already established, and
        // establishes none — so it states THAT sign-in's lineage and the time IT
        // authenticated the user. `auth_time` is "time when the End-User authentication
        // occurred" (OpenID Connect Core 1.0 §2), and a refresh performs no
        // authentication, so the claim does not move with it: a relying party enforcing a
        // maximum authentication age reads the sign-in's own instant however many times
        // the session has been refreshed since.
        let establishes_session = continued.is_none();
        let (origin_jti, authenticated_at) = match continued {
            Some(continued) => (continued.origin, continued.authenticated_at),
            None => (new_uuid(), now),
        };
        let auth_time = unix_seconds(authenticated_at);

        // Every expiry is derived from the app client's configured validity, which
        // the request chose, so each sum is computed with CHECKED arithmetic and
        // before anything is stored: a validity whose expiry cannot be represented
        // mints no token at all, the same answer this function already gives for a
        // token it could not sign, rather than panicking part-way through. The
        // refresh token's own expiry is computed only where that token is minted.
        let access_expires_at = now.checked_add(access_ttl)?;
        let id_expires_at = now.checked_add(id_ttl)?;
        let access_exp = expiry_claim(issued_at, access_ttl)?;
        let id_exp = expiry_claim(issued_at, id_ttl)?;

        // An access token of a sign-in authorizes the user self-service
        // operations, so it carries the one scope those operations require, and
        // the claim and the record read it from the same place. An access token
        // exchanged for a GRANT is authorized for the scopes that grant carries
        // instead, which the authorization request asked for and the app client
        // permitted.
        let access_scopes = overrides.access_scopes(match granted_scopes {
            Some(granted) => granted.to_vec(),
            None => vec![USER_ADMIN_SCOPE.to_string()],
        });
        let mut access_claims = serde_json::json!({
            "sub": sub,
            "iss": issuer,
            "client_id": client_id,
            "username": stored_username,
            "token_use": "access",
            "scope": access_scopes.join(" "),
            "auth_time": auth_time,
            "iat": issued_at,
            "exp": access_exp,
            "jti": new_uuid(),
            "origin_jti": origin_jti,
            "event_id": event_id,
        });
        let mut id_claims = serde_json::json!({
            "sub": sub,
            "iss": issuer,
            "aud": client_id,
            "cognito:username": stored_username,
            "token_use": "id",
            "auth_time": auth_time,
            "iat": issued_at,
            "exp": id_exp,
            "jti": new_uuid(),
            "origin_jti": origin_jti,
            "event_id": event_id,
        });
        // The user's OWN attributes are the identity token's claims beside the ones
        // this sign-in mints ([`tokens::attribute_claims`]), so a token minted after an
        // attribute changed carries the value the store holds now.
        if let Some(members) = id_claims.as_object_mut() {
            members.extend(attribute_claims);
        }
        // What AUTHENTICATED this sign-in, which the identity token states beside the
        // user's own claims: the methods it proved and the pool's name for the
        // authentication context class they satisfy
        // ([`Authentication::id_token_claims`], the one place those two claims are
        // built). A sign-in whose methods this service states none of states neither.
        if let Some(members) = id_claims.as_object_mut() {
            members.extend(authentication.id_token_claims(&acr_configuration));
        }
        // The LEVEL those methods met is reported by the access token too
        // ([`Authentication::access_token_claims`]): the name a pool reports for an
        // assurance level is what a relying party authorizing on this token reads the
        // level off.
        if let Some(members) = access_claims.as_object_mut() {
            members.extend(authentication.access_token_claims(&acr_configuration));
        }
        // An access token a pre-token-generation function suppressed every scope of is
        // authorized for none, and the claim states the scopes a token IS authorized for
        // ("a list of space-delimited, case-sensitive strings", RFC 6749 §3.3), so it
        // carries no `scope` claim rather than an empty one — the same answer the group
        // claim below gives for a generation left with no group.
        if access_scopes.is_empty() {
            if let Some(members) = access_claims.as_object_mut() {
                members.remove("scope");
            }
        }

        // `AdminAddUserToGroup`: "A user who is in a group ... populates a
        // `cognito:groups` claim to their access and identity tokens" (this
        // service's model), so the claim is carried by both of those two tokens
        // and by neither the refresh token. The groups are the ones this generation
        // carries — the user's stored memberships, or the configuration a
        // pre-token-generation function replaced them with. A generation with no group
        // at all carries no claim rather than an empty list. The model documents no order
        // for the list, so it is rendered in the stored order, which is stable across
        // reads.
        if !groups.is_empty() {
            let claim = serde_json::Value::Array(
                groups
                    .iter()
                    .map(|name| serde_json::Value::String(name.clone()))
                    .collect(),
            );
            for claims in [&mut access_claims, &mut id_claims] {
                if let Some(members) = claims.as_object_mut() {
                    members.insert("cognito:groups".to_string(), claim.clone());
                }
            }
        }

        // The ROLE a group grants is the identity token's alone: "Amazon Cognito ID tokens
        // have a `cognito:preferred_role` claim that presents the highest-precedence group
        // that a user belongs to. Both ID and access tokens also contain a `cognito:groups`
        // claim" (`CreateGroup`'s `RoleArn`, this service's model). Which roles those are,
        // and whether the groups name one of them unambiguously, is the stored precedence's
        // decision (`UserPool::user_group_role_claims`); a user whose groups grant no role
        // carries neither claim rather than an empty list, and one whose best precedence is
        // tied between different roles carries the list without a preference.
        if let Some(members) = id_claims.as_object_mut() {
            if !role_claims.roles.is_empty() {
                members.insert(
                    "cognito:roles".to_string(),
                    serde_json::Value::Array(
                        role_claims
                            .roles
                            .iter()
                            .map(|role_arn| serde_json::Value::String(role_arn.clone()))
                            .collect(),
                    ),
                );
            }
            if let Some(preferred_role) = role_claims.preferred_role {
                members.insert(
                    "cognito:preferred_role".to_string(),
                    serde_json::Value::String(preferred_role),
                );
            }
        }

        // The TOKEN SESSION these tokens belong to, where the pool tracks its
        // users' sessions: a sign-in on such a pool opens a session its tokens
        // name, so both tokens state the id that session is reported and revoked
        // under ([`token_session_id`], derived from the lineage the session IS).
        // A refresh joins the lineage it continues, so it states the same id, and
        // a pool that tracks no session has none for a token to name
        // ([`UserPool::tracks_user_sessions`], whose configuration is "retained
        // but dormant" while tracking is off).
        if tracks_user_sessions {
            let session = serde_json::Value::String(token_session_id(&origin_jti));
            for claims in [&mut access_claims, &mut id_claims] {
                if let Some(members) = claims.as_object_mut() {
                    members.insert("sid".to_string(), session.clone());
                }
            }
        }

        // The DEVICE this sign-in was authenticated by, where one proved itself
        // for it: the access token of a device-authenticated sign-in states the
        // device it came from, so a resource server reading that token knows
        // which device holds it.
        if let Some(device_key) = device_key {
            if let Some(members) = access_claims.as_object_mut() {
                members.insert(
                    "device_key".to_string(),
                    serde_json::Value::String(device_key.to_string()),
                );
            }
        }

        // Last of all, what the pre-token-generation function asked each token's own claims
        // to be: it customises what the state computed above, so it is applied once every
        // computed claim is in place and before anything is signed.
        overrides.apply_to_id_token(&mut id_claims);
        overrides.apply_to_access_token(&mut access_claims, client_id);

        // Each token is signed with the pool key of ITS OWN kind, so the access
        // token and the identity token of one sign-in name different keys of the
        // pool's published key set.
        let access_token =
            signed_jws(&access_claims, signing_keys.for_use(SigningKeyUse::AccessToken))?;
        let id_token = signed_jws(&id_claims, signing_keys.for_use(SigningKeyUse::IdToken))?;

        // The pool's cap on how many active token sessions one user may hold is
        // applied where a session is ESTABLISHED, before the tokens that are it
        // are stored: the user's least recently used sessions are evicted until
        // this one leaves them within the cap
        // ([`Self::evict_token_sessions_past_cap`]).
        if establishes_session {
            self.evict_token_sessions_past_cap(user_pool_id, &sub, now);
        }

        let minted = 2 + usize::from(refresh_token.is_some());
        self.issued_tokens
            .retain(|_, record| record.expires_at > now);
        evict_oldest_until(
            &mut self.issued_tokens,
            MAX_ISSUED_TOKENS.saturating_sub(minted),
            |record| record.expires_at,
        );

        // A token's lifetime comes from the app client's stored validity
        // settings, which a caller sets, so every instant a token expires at is
        // the CHECKED sum computed above, before anything is stored: an
        // unrepresentable one answers no token at all rather than unwinding out
        // of this state mutation or leaving half a triple behind.
        let refresh_expires_at = match refresh_token.as_ref() {
            Some(_) => Some(now.checked_add(refresh_ttl)?),
            None => None,
        };
        let mut records = Vec::with_capacity(minted);
        for (token, kind, expires_at) in [
            Some((&access_token, TokenKind::Access, access_expires_at)),
            Some((&id_token, TokenKind::Id, id_expires_at)),
            refresh_token
                .as_ref()
                .zip(refresh_expires_at)
                .map(|(token, expires_at)| (token, TokenKind::Refresh, expires_at)),
        ]
        .into_iter()
        .flatten()
        {
            records.push((
                token.clone(),
                TokenRecord {
                    user_pool_id: user_pool_id.to_string(),
                    client_id: client_id.to_string(),
                    username: stored_username.clone(),
                    sub: sub.clone(),
                    kind,
                    // Only the access token of the triple carries a `scope`
                    // claim, so only its record holds scopes.
                    scopes: match kind {
                        TokenKind::Access => access_scopes.clone(),
                        _ => Vec::new(),
                    },
                    origin: origin_jti.clone(),
                    // Every token of the triple records the authentication of the
                    // sign-in it belongs to, so a refresh presenting its refresh token
                    // states that same authentication.
                    authentication: authentication.methods().to_vec(),
                    // The instant the sign-in these tokens belong to authenticated the
                    // user, which they state as `auth_time` above: a refresh of them
                    // carries it forward unchanged.
                    authenticated_at,
                    issued_at: now,
                    expires_at,
                    revoked: false,
                    // The device this sign-in was authenticated by, where one proved
                    // itself for it; a sign-in that registered a device of its own is
                    // bound to it once the device is stored
                    // ([`Self::track_sign_in_device`]).
                    device_key: device_key.map(str::to_string),
                    rotated_out_at: None,
                    // What the request that minted this generation was made from, which
                    // the session these tokens belong to is reported as last active from.
                    activity: activity.clone(),
                },
            ));
        }
        for (token, record) in records {
            self.issued_tokens.insert(token, record);
        }

        Some(AuthenticationResultType {
            access_token: Some(access_token),
            // `ExpiresIn` is the access token's lifetime, in seconds.
            expires_in: i32::try_from(access_ttl.as_secs()).unwrap_or(i32::MAX),
            token_type: Some("Bearer".to_string()),
            refresh_token,
            id_token: Some(id_token),
            new_device_metadata: None,
        })
    }
}
