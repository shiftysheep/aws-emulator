// SPDX-License-Identifier: CC0-1.0

//! The OAuth 2.0 token EXCHANGE of a user pool: which app client may exchange a token it
//! was presented, which presented token this service accepts for one, and the token the
//! exchange mints.
//!
//! `GetDerivedToken` "exchanges an existing token for a new token that is scoped and
//! audience-bound for a specific downstream service, following the OAuth 2.0 Token
//! Exchange grant type" (this service's model). Two facts of STORED state decide whether
//! an exchange is served — the app client's own secret, which authenticates the request,
//! and its `ExplicitAuthFlows`, which say whether it may exchange at all — and the token
//! it mints is computed from the stored pool (its issuer and signing keys), the stored
//! app client (its token validity) and the stored record of the token presented.

use std::collections::HashSet;

use super::*;

/// The `ExplicitAuthFlows` value that lets an app client exchange a token for one that
/// "appears as if the user acted directly": the exchange that presents NO `ActorToken`
/// (`GetDerivedToken` in this service's model).
pub const TOKEN_EXCHANGE_IMPERSONATION_FLOW: &str = "ALLOW_TOKEN_EXCHANGE_IMPERSONATION";

/// The `ExplicitAuthFlows` value that lets an app client exchange a token on behalf of an
/// intermediary: the exchange that presents an `ActorToken`, whose issued token "carries
/// an act claim that identifies the intermediary" (`GetDerivedToken` in this service's
/// model).
pub const TOKEN_EXCHANGE_DELEGATION_FLOW: &str = "ALLOW_TOKEN_EXCHANGE_DELEGATION";

/// The message the token exchange refuses an app client whose stored `ExplicitAuthFlows`
/// do not enable the exchange it was asked for.
///
/// "The requesting app client must have `ALLOW_TOKEN_EXCHANGE_IMPERSONATION` or
/// `ALLOW_TOKEN_EXCHANGE_DELEGATION` in its `ExplicitAuthFlows` (depending on whether you
/// include an `ActorToken`), or the request fails" (`GetDerivedToken` in this service's
/// model), so the refusal states the flow the app client has to be configured with: its
/// one variable part is that flow NAME — the enumerated `ExplicitAuthFlowsType` value the
/// exchange needs — and it says nothing else about the app client, so the sentence is the
/// same for every client id. An app client enabled for NEITHER exchange and one enabled
/// for only the OTHER are each refused the flow the request asked for.
///
/// Read from the refusal the service really answers (in the wire corpus
/// `simparity-wire-aws-v1`, fixture `derived-token-requires-token-exchange-flow`, whose
/// exchange made while the app client lacks the flow quotes it).
#[must_use]
pub fn token_exchange_flow_not_supported_message(flow: &str) -> String {
    format!("User pool client does not support {flow} authentication flow")
}

/// The message the token exchange refuses an app client that is not configured for the
/// pool's OAuth 2.0 grants at all.
///
/// The exchange follows "the OAuth 2.0 Token Exchange grant type" (`GetDerivedToken` in
/// this service's model), so it is one of the pool's OAuth 2.0 grants, and
/// `AllowedOAuthFlowsUserPoolClient` is "set to `true` if the client is allowed to use
/// OAuth 2.0 features" (`CreateUserPoolClient` in this service's model) — an app client
/// that is not serves no such grant, exactly as it serves none at the pool's hosted
/// authorization server. ONE fixed sentence answers every such request: it names neither
/// the grant asked for nor the app client it was asked of.
pub const CLIENT_FLOW_NOT_ENABLED_MESSAGE: &str = "Client is not enabled for the requested flow";

/// The message a grant this service does not AUTHENTICATE the requesting app client for
/// is refused with.
///
/// A request presents an app client and, "if the client has a secret", that secret
/// (`GetDerivedToken.ClientSecret`, and `GetClientToken` for the client-credentials
/// grant): either the pair authenticates or it does not, so ONE fixed sentence says that
/// much and no more — it does not say WHICH of the two was not accepted, and it names
/// neither value. Both grants that authenticate an app client by its own secret read it
/// here, so the two cannot word the same refusal differently.
pub const INVALID_CLIENT_OR_SECRET_MESSAGE: &str = "Invalid client or secret";

/// The message an exchange that asks for both an audience and a resource server is
/// refused with: "You can't request both `Audiences` and `Resources` in the same request"
/// (`GetDerivedToken.Audiences` and `.Resources` in this service's model), which is the
/// rule the sentence states. Fixed text that quotes neither value.
pub const AUDIENCES_AND_RESOURCES_MESSAGE: &str =
    "You can't request both Audiences and Resources in the same request";

/// Which token an exchange ISSUES: the two values of `IssuedTokenTypeIdentifierType`
/// (`ACCESS_TOKEN`, `ID_TOKEN` — "Amazon Cognito can't issue a SAML assertion, so SAML2
/// isn't a valid value for this parameter", `GetDerivedToken.RequestedTokenType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssuedTokenType {
    Access,
    Id,
}

impl IssuedTokenType {
    /// The `IssuedTokenTypeIdentifierType` value this is reported as.
    #[must_use]
    pub fn wire_value(self) -> &'static str {
        match self {
            Self::Access => ACCESS_TOKEN_TYPE,
            Self::Id => ID_TOKEN_TYPE,
        }
    }

    /// The type an exchange issues when the request named `requested`.
    ///
    /// `RequestedTokenType` is "the type of token that you want Amazon Cognito to issue",
    /// and the exchange answers an access token for a request that named none: the grant
    /// is an access-token grant (`TokenType` "Bearer", RFC 8693 §2.2.1), and an id token
    /// is issued only where the request asks for one. The framework has already refused
    /// every value outside the enumerated type, so an unrecognised one cannot reach here.
    #[must_use]
    pub fn requested(requested: Option<&str>) -> Self {
        match requested {
            Some(value) if value == ID_TOKEN_TYPE => Self::Id,
            _ => Self::Access,
        }
    }

    /// The record kind a token of this type is stored under, so the issued token is
    /// resolved by every later reader exactly as a sign-in's token of the same kind is.
    #[must_use]
    fn record_kind(self) -> TokenKind {
        match self {
            Self::Access => TokenKind::Access,
            Self::Id => TokenKind::Id,
        }
    }
}

/// `TokenTypeIdentifierType`'s value for an access token.
pub const ACCESS_TOKEN_TYPE: &str = "ACCESS_TOKEN";

/// `TokenTypeIdentifierType`'s value for an identity token.
pub const ID_TOKEN_TYPE: &str = "ID_TOKEN";

/// `TokenTypeIdentifierType`'s value for a SAML 2.0 assertion ("SAML2 - The actor token
/// is a SAML 2.0 assertion", `GetDerivedToken.ActorTokenType` in this service's model).
pub const SAML2_TOKEN_TYPE: &str = "SAML2";

/// The token type URI of an OAuth 2.0 access token (RFC 8693 §3).
const ACCESS_TOKEN_TYPE_URI: &str = "urn:ietf:params:oauth:token-type:access_token";

/// The token type URI of an OpenID Connect ID Token (RFC 8693 §3).
const ID_TOKEN_TYPE_URI: &str = "urn:ietf:params:oauth:token-type:id_token";

/// The token type URI of a SAML 2.0 assertion (RFC 8693 §3).
const SAML2_TOKEN_TYPE_URI: &str = "urn:ietf:params:oauth:token-type:saml2";

/// The TOKEN TYPE URI of the token type `token_type` — the `TokenTypeIdentifierType`
/// value a request states for a token it presents — or `None` for a value that names
/// none of the types this exchange knows.
///
/// The exchange "follow[s] the OAuth 2.0 Token Exchange grant type" (`GetDerivedToken` in
/// this service's model), whose token types are named by the URIs of RFC 8693 §3: an
/// access token, an identity token and a SAML 2.0 assertion are the three a token type
/// identifier of this API names, so each is stated as the URI that grant gives it. The
/// mapping is stated ONCE here, so every claim and member naming a presented token's type
/// spells it the same way.
#[must_use]
pub fn token_type_uri(token_type: &str) -> Option<&'static str> {
    match token_type {
        ACCESS_TOKEN_TYPE => Some(ACCESS_TOKEN_TYPE_URI),
        ID_TOKEN_TYPE => Some(ID_TOKEN_TYPE_URI),
        SAML2_TOKEN_TYPE => Some(SAML2_TOKEN_TYPE_URI),
        _ => None,
    }
}

/// The `OAuthTokenTypeType` value a bearer token of this API is presented as, which is
/// the type every token this exchange issues carries ("The type of the issued token. For
/// example, Bearer", `GetDerivedToken.TokenType`).
pub const BEARER_TOKEN_TYPE: &str = "Bearer";

/// What one token exchange MINTS, as the stored state settled it: everything the issuing
/// call writes, decided before anything is written.
#[derive(Debug, Clone)]
pub struct TokenExchange {
    /// The pool whose issuer and signing keys sign the issued token.
    pub user_pool_id: String,
    /// The app client that requested the exchange, whose configured validity bounds the
    /// issued token's lifetime and whose id the token names as its client.
    pub client_id: String,
    /// The `sub` the issued token carries: the subject of the token presented, which is
    /// "the identity of the party on behalf of whom the request is being made"
    /// (`GetDerivedToken.SubjectToken`).
    pub subject: String,
    /// The stored user the subject token names, and EMPTY where it names none — the
    /// subject of a token issued to an app client rather than to a user.
    pub username: String,
    /// The authentication the sign-in behind the subject token proved, which the issued
    /// identity token states exactly as that sign-in's own did.
    pub authentication: Vec<String>,
    /// When the sign-in behind the subject token authenticated the user
    /// ([`TokenRecord::authenticated_at`]), which the issued identity token states as its
    /// `auth_time` exactly as that sign-in's own token did: the exchange authenticates
    /// nobody, so it does not restate the authentication at its own instant.
    pub authenticated_at: SystemTime,
    /// The scopes the issued token is authorized for, in the order the exchange granted
    /// them.
    pub scopes: Vec<String>,
    /// The type of token to issue.
    pub issued_token_type: IssuedTokenType,
    /// The audience the issued token is bound to: the `Audiences` entry or the
    /// `Resources` entry the request asked for, and `None` for a request that asked for
    /// neither.
    pub audience: Option<String>,
    /// The intermediary the issued token's `act` claim identifies, where an `ActorToken`
    /// was presented, and `None` for an exchange that presented none.
    pub actor: Option<ExchangeActor>,
}

/// The acting party an exchange presented an `ActorToken` for, as the issued token's
/// `act` claim names it.
///
/// "The `act` claim value is a JSON object and members in the JSON object are claims that
/// identify the actor", and those claims "pertain only to the identity of the current
/// actor" (RFC 8693 §4.1): the acting party is identified by the token presented for it,
/// so each member is read off THAT token — who it is the subject of, who issued it, and
/// what type of token it is.
#[derive(Debug, Clone)]
pub struct ExchangeActor {
    /// The `sub` of the token presented for the actor, which is the party that token
    /// identifies — the member RFC 8693 §4.1 states "identifies the actor".
    pub subject: String,
    /// The `iss` of the token presented for the actor: the issuer that vouched for the
    /// acting party, which for a token of a user pool is that pool's own issuer
    /// ([`UserPool::issuer`]).
    pub issuer: String,
    /// The token type URI of the type the actor token was presented AS
    /// ([`token_type_uri`] of `ActorTokenType`).
    pub token_type: &'static str,
}

/// One token an exchange issued, as the caller is answered with it.
#[derive(Debug, Clone)]
pub struct IssuedToken {
    /// The token itself, signed with the pool's key of its own kind.
    pub token: String,
    /// Its lifetime in whole seconds, which is the app client's configured validity for a
    /// token of that kind.
    pub expires_in: i32,
    /// The scopes it is authorized for, which are the ones its `scope` claim carries.
    pub scopes: Vec<String>,
}

/// The claim RFC 8693 §4.1 states the acting party in: "a JSON object... whose `sub`
/// value identifies the actor".
const ACTOR_CLAIM: &str = "act";

impl UserPoolClient {
    /// The `ExplicitAuthFlows` value the token exchange `delegated` NEEDS of this app
    /// client, or `None` when this client already holds it.
    ///
    /// "The requesting app client must have `ALLOW_TOKEN_EXCHANGE_IMPERSONATION` or
    /// `ALLOW_TOKEN_EXCHANGE_DELEGATION` in its `ExplicitAuthFlows` (depending on whether
    /// you include an `ActorToken`)" (`GetDerivedToken` in this service's model): an
    /// `ActorToken` is what makes the exchange a DELEGATION — the issued token "carries an
    /// act claim that identifies the intermediary" — and without one "the issued token
    /// appears as if the user acted directly", which is the impersonation the other flow
    /// enables. So one flow does not stand in for the other, and an app client holding
    /// neither exchanges nothing: the answer is the flow the refusal then names
    /// ([`token_exchange_flow_not_supported_message`]).
    #[must_use]
    pub fn token_exchange_flow_needed(&self, delegated: bool) -> Option<&'static str> {
        let needed = if delegated {
            TOKEN_EXCHANGE_DELEGATION_FLOW
        } else {
            TOKEN_EXCHANGE_IMPERSONATION_FLOW
        };
        (!self.allows_any_of(&[needed])).then_some(needed)
    }

    /// Whether this app client serves the pool's OAuth 2.0 grants at all:
    /// `AllowedOAuthFlowsUserPoolClient` is "set to `true` if the client is allowed to use
    /// OAuth 2.0 features" (`CreateUserPoolClient` in this service's model), which is the
    /// same switch the pool's hosted authorization server reads before it serves a grant
    /// to this client.
    #[must_use]
    pub fn serves_oauth_grants(&self) -> bool {
        self.allowed_oauth_flows_user_pool_client
    }
}

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// The stored record of a token PRESENTED to an exchange of the pool `user_pool_id`,
    /// as of `now`, or why this service does not accept it.
    ///
    /// `SubjectToken` is "the token that you want to exchange for a new token... the
    /// credential that represents the identity of the party on behalf of whom the request
    /// is being made" and `SubjectTokenType` "the type of the SubjectToken that you want
    /// to exchange" (`GetDerivedToken` in this service's model), so the value has to be a
    /// token this service ISSUED, of the type the request states, still live, and one of
    /// the pool whose app client is exchanging it — a token of another pool is no
    /// credential of this one.
    ///
    /// The refusals are the ones this service already words for a presented token
    /// ([`TokenRejection`], stated once so no two surfaces disagree): a value that
    /// resolves to no token of the stated type is refused as the non-token it is, a
    /// revoked one and one the clock is past report their own state, and the user the
    /// token names being gone or replaced is reported as that user.
    ///
    /// A `SAML2` token, and any other value this service did not issue, resolves nothing
    /// here: Amazon Cognito validates such an assertion "against that provider's
    /// configuration" (`SubjectTokenProviderName`), and a value this service cannot
    /// verify authorizes no exchange.
    ///
    /// A PURE read: a token the clock has already expired is refused where it stands
    /// rather than swept, so asking changes nothing a later caller sees.
    pub fn presented_exchange_token(
        &self,
        user_pool_id: &str,
        presented: &str,
        token_type: &str,
        now: SystemTime,
    ) -> Result<&TokenRecord, TokenRejection> {
        let record = self
            .issued_tokens
            .get(presented)
            .filter(|record| record.user_pool_id == user_pool_id)
            .ok_or_else(|| self.unissued_access_token_rejection(presented))?;
        let states_the_type = match token_type {
            // An access token of a sign-in and the one a client-credentials grant issued
            // both state `token_use` `access` ([`TokenRecord::is_access_token`]), so each
            // is an access token a caller can present as the subject of an exchange.
            ACCESS_TOKEN_TYPE => record.is_access_token(),
            ID_TOKEN_TYPE => record.kind == TokenKind::Id,
            // `SAML2` names an assertion this service issues none of.
            _ => false,
        };
        if !states_the_type {
            return Err(TokenRejection::NotAnAccessToken);
        }
        if record.revoked {
            return Err(TokenRejection::Revoked);
        }
        if record.expires_at <= now {
            return Err(TokenRejection::Expired);
        }
        // A record names its user by name, and a name can be taken again, so the stored
        // user it finds stands behind the token only while it still carries the same id —
        // the same reading every other resolution of a presented token makes
        // ([`Self::signed_in_user`]). A record naming no user at all was issued to an app
        // client, and there is no user state to read.
        if !record.username.is_empty() {
            let pool = self
                .pool(user_pool_id)
                .ok_or_else(|| TokenRejection::PoolGone(user_pool_id.to_string()))?;
            match pool.user(&record.username) {
                None => return Err(TokenRejection::UserGone),
                Some(user) if user.sub != record.sub => {
                    return Err(TokenRejection::UserReplaced);
                }
                Some(user) if !user.enabled => return Err(TokenRejection::UserDisabled),
                Some(_) => {}
            }
        }
        Ok(record)
    }

    /// Issue the token `exchange` settled, record it, and answer it as the caller reads
    /// it.
    ///
    /// Every claim comes from stored state: the `sub` and the username from the record of
    /// the presented token, the issuer and the signing key from the stored pool
    /// ([`UserPool::issuer`]), the client the token names and its lifetime from the stored
    /// app client, and an identity token's own profile claims from the stored user —
    /// bounded, as every identity token of that app client is, by the attributes it is
    /// granted to read ([`UserPoolClient::reads_attribute`]).
    ///
    /// The exchange's own two claims are what tells the issued token from the one
    /// presented: the audience it is bound to, where the request named one, and the `act`
    /// claim identifying the intermediary, where an `ActorToken` was presented — "the
    /// issued token carries an act claim that identifies the intermediary, and downstream
    /// services can distinguish a user acting directly from an intermediary acting on the
    /// user's behalf" (`GetDerivedToken` in this service's model).
    ///
    /// The issued token is RECORDED exactly as a sign-in's token of the same kind is, so
    /// every later reader resolves it the same way: it authorizes what its scopes say it
    /// does, a revocation of the user's tokens reaches it, and the clock expires it. It
    /// starts a lineage of its own — it is minted alone, long after the sign-in that
    /// issued the token presented, so no revocation of that sign-in's triple names it.
    ///
    /// `None` when the pool or the app client is gone, or when the signature could not be
    /// computed — never a token nothing signed.
    ///
    /// Tokens the clock has already expired are swept first, and the oldest are evicted
    /// if the store is still at [`MAX_ISSUED_TOKENS`], exactly as a sign-in's are.
    pub fn issue_derived_token(
        &mut self,
        exchange: &TokenExchange,
        now: SystemTime,
        activity: &SessionActivity,
    ) -> Option<IssuedToken> {
        let issued_token_type = exchange.issued_token_type;
        let (issuer, signing_keys, acr_configuration, ttl, attribute_claims) = {
            let pool = self.user_pools.get(&exchange.user_pool_id)?;
            let client = pool.clients.get(&exchange.client_id)?;
            // Only an IDENTITY token states the user's profile, and only where the
            // subject is a user this pool still holds.
            let mut attribute_claims = Vec::new();
            if issued_token_type == IssuedTokenType::Id {
                if let Some(user) = pool.user(&exchange.username) {
                    attribute_claims = tokens::attribute_claims(&user.attributes)
                        .into_iter()
                        .filter(|(name, _claim)| client.reads_attribute(name))
                        .collect();
                }
            }
            (
                pool.issuer(),
                pool.signing_keys.clone(),
                pool.acr_configuration.clone(),
                match issued_token_type {
                    IssuedTokenType::Access => client.access_token_ttl(),
                    IssuedTokenType::Id => client.id_token_ttl(),
                },
                attribute_claims,
            )
        };

        let issued_at = unix_seconds(now);
        let jti = new_uuid();
        // The lifetime is the app client's configured validity, which a caller chose, so
        // both sums are CHECKED before anything is stored: a validity whose expiry cannot
        // be represented issues no token at all rather than storing half a record.
        let expires_at = now.checked_add(ttl)?;
        let exp = expiry_claim(issued_at, ttl)?;
        let mut claims = match issued_token_type {
            IssuedTokenType::Access => serde_json::json!({
                "sub": exchange.subject,
                "iss": issuer,
                "client_id": exchange.client_id,
                "token_use": "access",
                "iat": issued_at,
                "exp": exp,
                "jti": jti.clone(),
                "origin_jti": jti.clone(),
            }),
            IssuedTokenType::Id => serde_json::json!({
                "sub": exchange.subject,
                "iss": issuer,
                // An identity token states the party it was issued FOR as its audience:
                // the requesting app client, unless this exchange bound the token to an
                // audience of its own (below).
                "aud": exchange.client_id,
                "token_use": "id",
                // The authentication this token stands for is the one behind the token
                // presented, so it states WHEN that authentication occurred ("time when
                // the End-User authentication occurred", OpenID Connect Core 1.0 §2)
                // rather than the instant this exchange minted it.
                "auth_time": unix_seconds(exchange.authenticated_at),
                "iat": issued_at,
                "exp": exp,
                "jti": jti.clone(),
                "origin_jti": jti.clone(),
            }),
        };
        if let Some(members) = claims.as_object_mut() {
            // The user the token stands for, named as a token of its kind names it: an
            // access token carries `username` and an identity token `cognito:username`,
            // the same claims a sign-in's tokens carry. A subject that is an app client
            // names no user, so neither claim is stated.
            if !exchange.username.is_empty() {
                let claim = match issued_token_type {
                    IssuedTokenType::Access => "username",
                    IssuedTokenType::Id => "cognito:username",
                };
                members.insert(
                    claim.to_string(),
                    serde_json::Value::String(exchange.username.clone()),
                );
            }
            // An access token's granted scopes are carried as "a list of space-delimited,
            // case-sensitive strings" (RFC 6749 §3.3). A token authorized for none
            // carries no `scope` claim rather than an empty one, exactly as a sign-in's
            // access token a trigger suppressed every scope of does.
            if !exchange.scopes.is_empty() && issued_token_type == IssuedTokenType::Access {
                members.insert(
                    "scope".to_string(),
                    serde_json::Value::String(exchange.scopes.join(" ")),
                );
            }
            // "A new token that is scoped and audience-bound for a specific downstream
            // service" (`GetDerivedToken` in this service's model): the audience the
            // request named is what the issued token states, which is what binds it to
            // that one downstream service.
            if let Some(audience) = exchange.audience.as_ref() {
                members.insert(
                    "aud".to_string(),
                    serde_json::Value::String(audience.clone()),
                );
            }
            // The intermediary this exchange acted through, where it named one: "the act
            // claim value is a JSON object and members in the JSON object are claims that
            // identify the actor", and those claims "pertain only to the identity of the
            // current actor" (RFC 8693 §4.1) — which here is the subject of the token
            // presented for it, the party that token identifies.
            if let Some(actor) = exchange.actor.as_ref() {
                members.insert(
                    ACTOR_CLAIM.to_string(),
                    serde_json::json!({
                        "sub": actor.subject,
                        "iss": actor.issuer,
                        "token_type": actor.token_type,
                    }),
                );
            }
            // What AUTHENTICATED the sign-in behind the presented token, which an
            // identity token states beside the user's own claims, exactly as that
            // sign-in's own identity token did ([`Authentication::id_token_claims`]);
            // the LEVEL those methods met is stated by an issued access token too, as
            // that sign-in's own access token states it
            // ([`Authentication::access_token_claims`]).
            let authentication = Authentication::of_recorded(&exchange.authentication);
            match issued_token_type {
                IssuedTokenType::Id => {
                    members.extend(authentication.id_token_claims(&acr_configuration));
                }
                IssuedTokenType::Access => {
                    members.extend(authentication.access_token_claims(&acr_configuration));
                }
            }
            members.extend(attribute_claims);
        }

        let signing_key = signing_keys.for_use(match issued_token_type {
            IssuedTokenType::Access => SigningKeyUse::AccessToken,
            IssuedTokenType::Id => SigningKeyUse::IdToken,
        });
        let token = signed_jws(&claims, signing_key)?;

        self.issued_tokens
            .retain(|_, record| record.expires_at > now);
        evict_oldest_until(
            &mut self.issued_tokens,
            MAX_ISSUED_TOKENS.saturating_sub(1),
            |record| record.expires_at,
        );
        self.issued_tokens.insert(
            token.clone(),
            TokenRecord {
                user_pool_id: exchange.user_pool_id.clone(),
                client_id: exchange.client_id.clone(),
                username: exchange.username.clone(),
                sub: exchange.subject.clone(),
                kind: issued_token_type.record_kind(),
                // Only an access token carries a `scope` claim, so only its record holds
                // the scopes the exchange granted.
                scopes: match issued_token_type {
                    IssuedTokenType::Access => exchange.scopes.clone(),
                    IssuedTokenType::Id => Vec::new(),
                },
                // Minted alone: its own `jti` is its lineage, so no revocation of the
                // sign-in behind the presented token reaches it.
                origin: jti,
                // The issued token stands for the same authentication the sign-in behind
                // the presented token performed, so a reader of either states the same
                // methods rather than claiming one this exchange proved.
                authentication: exchange.authentication.clone(),
                // The authentication behind the presented token happened at its own
                // instant, which this token states and carries on holding.
                authenticated_at: exchange.authenticated_at,
                issued_at: now,
                expires_at,
                revoked: false,
                // Minted from a presented token rather than by a sign-in of its own, so
                // it names no device a sign-in was made from.
                device_key: None,
                rotated_out_at: None,
                // What the request that minted it was made from, which is what the
                // lineage it starts is reported as active from.
                activity: activity.clone(),
            },
        );

        Some(IssuedToken {
            token,
            // "The number of seconds until the issued token expires"
            // (`GetDerivedToken.ExpiresIn` in this service's model).
            expires_in: i32::try_from(ttl.as_secs()).unwrap_or(i32::MAX),
            scopes: exchange.scopes.clone(),
        })
    }
}

/// The scopes an exchange GRANTS: what it asked for, what the token it presented carries,
/// and what the requesting app client is allowed.
///
/// "Amazon Cognito issues a token with the intersection of these requested scopes, the
/// scopes of your SubjectToken, and the scopes that are allowed for the requesting app
/// client. If you don't specify any scopes, Amazon Cognito issues a token with the same
/// scopes as your SubjectToken" (`GetDerivedToken.Scopes` in this service's model). So a
/// request that asks for none inherits the subject token's scopes unchanged, and one that
/// asks for some is granted only the asked-for scopes the subject token carries and the
/// app client is allowed — in the order the request asked for them, each at most once,
/// since the scopes a token authorizes are a set.
///
/// `AllowedOAuthScopes` are "the OAuth, OpenID Connect (OIDC), and custom scopes that you
/// want to permit your app client to authorize access with" (`CreateUserPoolClient` in
/// this service's model), so that list is the whole of what the app client is allowed: an
/// exchange is served only for an app client allowed the pool's OAuth 2.0 grants
/// ([`UserPoolClient::serves_oauth_grants`]), which is a client configured with such a
/// list.
///
/// What each scope is checked against is held in a SET, so an exchange naming many scopes
/// costs the lists' lengths rather than their product.
#[must_use]
pub fn exchanged_scopes(
    requested: Option<&[String]>,
    subject_scopes: &[String],
    client: &UserPoolClient,
) -> Vec<String> {
    let requested = requested.unwrap_or_default();
    if requested.is_empty() {
        return subject_scopes.to_vec();
    }
    let allowed: HashSet<&str> = client
        .allowed_oauth_scopes
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .collect();
    let carried: HashSet<&str> = subject_scopes.iter().map(String::as_str).collect();
    let mut granted: Vec<String> = Vec::with_capacity(requested.len());
    let mut seen: HashSet<&str> = HashSet::with_capacity(requested.len());
    for scope in requested {
        if allowed.contains(scope.as_str())
            && carried.contains(scope.as_str())
            && seen.insert(scope.as_str())
        {
            granted.push(scope.clone());
        }
    }
    granted
}
