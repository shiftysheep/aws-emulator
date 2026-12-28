// SPDX-License-Identifier: CC0-1.0

//! Completing a sign-in a listener's authenticate action started: the IdP's authorization
//! answer at the load balancer's own callback, the session that answer seals, and what the
//! load balancer tells the target behind it about the user whose session admitted a request.
//!
//! The challenge is the other half ([`super::user_authentication`], which sends the client
//! to the IdP's authorization endpoint). This is what happens when it comes back.
//!
//! # The callback
//!
//! `/oauth2/idpresponse` on the load balancer's own name is the address an authenticate
//! action's client registers as its callback, and the authorization answer arrives there as
//! the query of a redirect the client followed (RFC 6749 §4.1.2): a `code` and the `state`
//! the load balancer sent, or an `error` where the authorization server granted nothing
//! (§4.1.2.1).
//!
//! What the load balancer does with it is the CODE EXCHANGE — "the authorization code grant
//! ... can be exchanged for user pool tokens" — and a user is authenticated exactly when that
//! exchange answers tokens. Everything else is an authentication that FAILED, which Elastic
//! Load Balancing answers HTTP 401 ([`super::user_authentication::UNAUTHORIZED_STATUS`], the
//! status `deny` answers an unauthenticated request with): an answer carrying an `error`
//! instead of a grant, one carrying no grant at all, one whose `state` is not the value this
//! load balancer sent with the nonce it set beside it, and a `code` the authorization server
//! never issued, has already redeemed or issued to another client or callback. A failed
//! authentication is NOT a fresh challenge: answering it with the redirect that starts the
//! flow again would let a client that forged a grant loop instead of being refused, so
//! nothing of the flow is started here.
//!
//! WHICH authorization server the code is exchanged at is the action's own: for
//! `authenticate-cognito` naming a user pool THIS emulator holds, the exchange is made in
//! this process at the pool that issued the code — the very seam that pool's own token
//! endpoint redeems one with
//! (`service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::exchanged_authorization_code`)
//! — so a code it never issued authorizes nobody. For every other provider the token
//! endpoint is an address outside this emulator and no connection is made to it, so no code
//! it issued can be verified and no session is sealed: such a callback is the failed
//! authentication above.
//!
//! # The session
//!
//! A completed exchange SEALS a session ([`crate::state::AuthenticatedSessions`]) and sends
//! the client back to the address it was going to when the flow started, carrying the
//! session cookie the action names. The session is the load balancer's own: its id is drawn
//! from the system's randomness and carries nothing of the user, so a cookie naming no live
//! session of the addressed load balancer is a session nothing here sealed — which is what a
//! client that forged one presents.
//!
//! # What the target is told
//!
//! A request a session admits reaches the target carrying what Elastic Load Balancing tells
//! it about the authenticated user: the access token the provider issued
//! (`x-amzn-oidc-accesstoken`), the subject it identifies the user by
//! (`x-amzn-oidc-identity`), and the user's claims as a JWT the load balancer signed
//! (`x-amzn-oidc-data`). Whatever the client itself sent under those names is replaced, so
//! what is behind the edge can trust they came from the load balancer.

use std::time::{Duration, SystemTime};

use ::smithy_server_runtime::OperationContext;

use super::data_plane::{DataPlaneRequest, Served};
use super::user_authentication::{callback_url, Provider, UNAUTHORIZED_STATUS};
use crate::state::{
    AuthenticatedSession, ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State as ElbState,
    DEFAULT_AUTHENTICATION_SESSION_TIMEOUT,
};

use ::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as user_pools;

/// The path on the load balancer's own name that the authorization answer comes back to:
/// the endpoint a load balancer that authenticates users serves the IdP's callback at, and
/// so the one an IdP's client has registered as its callback URL.
pub(super) const CALLBACK_PATH: &str = "/oauth2/idpresponse";

/// The cookie a load balancer that authenticates users sets on the redirect to the
/// authorization endpoint and reads back on the callback: it ties the answer the IdP sends
/// to the request that was redirected.
pub(super) const NONCE_COOKIE: &str = "AWSALBAuthNonce";

/// The parameters an authorization ANSWER carries (RFC 6749 §4.1.2, §4.1.2.1).
const CODE_PARAMETER: &str = "code";
const STATE_PARAMETER: &str = "state";
const ERROR_PARAMETER: &str = "error";

/// The members the `state` the load balancer sent carries: where the client was going when
/// the flow started, and the digest of the nonce that travelled beside it in a cookie.
const STATE_RETURN_TO_MEMBER: &str = "redirect";
const STATE_NONCE_MEMBER: &str = "nonce";

/// The status the client is sent back to where it was going with (RFC 6749 §4.1.2 moves a
/// client through the flow with exactly this one).
const FOUND_STATUS: u16 = 302;

/// The headers a load balancer hands the target about the authenticated user whose session
/// admitted the request.
const ACCESS_TOKEN_HEADER: &str = "x-amzn-oidc-accesstoken";
const IDENTITY_HEADER: &str = "x-amzn-oidc-identity";
const CLAIMS_HEADER: &str = "x-amzn-oidc-data";

/// All three, which SPEAK FOR the load balancer: whatever a client sent under those names is
/// taken off the request before the action decides it ([`cleared`]), so what is behind the
/// edge is told an identity by the load balancer or by nobody.
const CLAIMS_HEADERS: [&str; 3] = [ACCESS_TOKEN_HEADER, IDENTITY_HEADER, CLAIMS_HEADER];

/// The claim the subject of a sign-in is named by (OpenID Connect Core §2), which is what
/// the identity header carries.
const SUBJECT_CLAIM: &str = "sub";

/// How many bytes of randomness the nonce carries — enough that it is not guessable by
/// whoever holds the state it is paired with.
const NONCE_BYTES: usize = 16;

/// What a redirect to the authorization endpoint carries so the answer to it can be tied
/// back to the request that was redirected: the `state` the authorization request states,
/// and the `Set-Cookie` field the nonce it names travels in.
pub(super) struct Challenge {
    pub(super) state: String,
    pub(super) nonce_cookie: String,
}

/// The challenge values for one request: a nonce of this request's own, the state carrying
/// where the client was going and the digest of that nonce, and the cookie the nonce itself
/// travels in.
///
/// Nothing is STORED for it: the pair belongs to the one request it was produced for, and
/// the callback re-computes the digest off the cookie the client brings back — so serving a
/// request moves no status and mints no session, and two requests never share a pair.
pub(super) fn challenge(request: &DataPlaneRequest) -> Challenge {
    let nonce = ::hex::encode(::rand::random::<[u8; NONCE_BYTES]>());
    let document = ::serde_json::json!({
        STATE_RETURN_TO_MEMBER: request.request_target(),
        STATE_NONCE_MEMBER: nonce_digest(&nonce),
    });
    Challenge {
        state: encoded_state(&document.to_string()),
        // It covers the whole load balancer's paths, travels only over TLS and is kept from
        // any script, because what it protects is one leg of a sign-in.
        nonce_cookie: format!("{NONCE_COOKIE}={nonce}; Path=/; Secure; HttpOnly; SameSite=Lax"),
    }
}

/// What one authorization answer at the callback resolves to.
pub(super) enum Callback {
    /// The answer authenticates nobody, and is answered with this refusal.
    Refused(Served),
    /// The answer carries a grant to exchange at the authorization server that issued it,
    /// which is made with no store of this service held ([`authenticated`]).
    Exchange(Box<Exchange>),
}

/// Everything the code exchange of one callback needs, read off the answer and the action
/// alone.
pub(super) struct Exchange {
    /// The action that is authenticating, which the load balancer's own access log records
    /// as the action performed for this request.
    pub(super) action_type: String,
    /// The load balancer whose action is authenticating, which the sealed session belongs
    /// to.
    load_balancer_arn: String,
    /// The app client the grant was issued to, and the callback it was issued for: the
    /// exchange states both (RFC 6749 §4.1.3).
    client_id: String,
    callback_url: String,
    /// The grant itself, which is a credential: it is never logged.
    code: String,
    /// Where the client was going when the flow started, as the whole request target.
    return_to: String,
    /// The address the client is sent back to that target on: the one it dialled.
    client_authority: String,
    /// The cookie the session travels in, and how long the session lasts.
    session_cookie_name: String,
    session_timeout: Duration,
}

/// Renders everything about the exchange EXCEPT the grant: an authorization code is a
/// credential, so it is not logged, traced or rendered.
impl std::fmt::Debug for Exchange {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Exchange")
            .field("action_type", &self.action_type)
            .field("load_balancer_arn", &self.load_balancer_arn)
            .field("client_id", &self.client_id)
            .field("callback_url", &self.callback_url)
            .field("return_to", &self.return_to)
            .finish_non_exhaustive()
    }
}

/// What the load balancer answers one authorization answer at its own callback with.
///
/// Read off the ANSWER and the action: the grant, the `state` this load balancer sent and
/// the nonce cookie it set beside it. Nothing of this service's store is read or written
/// here — the exchange that decides the request is made outside every lock
/// ([`authenticated`]).
pub(super) fn callback(
    provider: &Provider,
    action_type: &str,
    load_balancer_arn: &str,
    request: &DataPlaneRequest,
) -> Callback {
    let answered = query_parameters(&request.query);
    let stated = |name: &str| {
        answered
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, value)| value.clone())
            .filter(|value| !value.is_empty())
    };
    if stated(ERROR_PARAMETER).is_some() {
        // "the authorization server informs the client by adding the `error` parameter to
        // the redirection URI's query component" (RFC 6749 §4.1.2.1): the flow ended with no
        // grant, so nobody is authenticated. What it says is the authorization server's to
        // report, not this load balancer's to echo.
        return Callback::Refused(refused("the identity provider granted no authorization"));
    }
    let (Some(code), Some(state)) = (stated(CODE_PARAMETER), stated(STATE_PARAMETER)) else {
        return Callback::Refused(refused(
            "the answer at the callback carries no authorization grant",
        ));
    };
    let Some(sent) = decoded_state(&state) else {
        return Callback::Refused(refused("the answer carries no state this load balancer sent"));
    };
    let presented = carried_nonce(request);
    let ties = presented
        .as_deref()
        .is_some_and(|nonce| sent.nonce == nonce_digest(nonce));
    if !ties {
        return Callback::Refused(refused(
            "the answer is not tied to a request this load balancer redirected",
        ));
    }
    // Only a provider whose authorization server lives in THIS emulator can have a grant
    // verified: for every other one the token endpoint is an address nothing here connects
    // to, so no code it issued authenticates anybody.
    if !provider.exchanges_in_process {
        return Callback::Refused(refused(
            "the identity provider's token endpoint is not an address this emulator reaches, \
             so the grant could not be exchanged",
        ));
    }
    Callback::Exchange(Box::new(Exchange {
        action_type: action_type.to_string(),
        load_balancer_arn: load_balancer_arn.to_string(),
        client_id: provider.client_id.clone(),
        callback_url: callback_url(request),
        code,
        return_to: sent.return_to,
        client_authority: client_authority(request),
        session_cookie_name: provider.session_cookie_name.clone(),
        session_timeout: provider.session_timeout,
    }))
}

/// Perform the code exchange `exchange` names and answer what the client is told: the
/// redirect back to where it was going carrying the session this seals, or the 401 a grant
/// that authenticates nobody earns.
///
/// LOCK ORDER: the two stores are taken ONE AT A TIME — the authorization server's to make
/// the exchange, and then this service's to seal the session — so this path holds neither
/// while taking the other.
pub(super) fn authenticated<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    state: &::engine::ServiceState<ElbState>,
    exchange: &Exchange,
    now: SystemTime,
) -> Served {
    let granted = user_pools::state::exchanged_authorization_code(
        engine,
        &exchange.client_id,
        &exchange.callback_url,
        &exchange.code,
        now,
        ctx.credential_store(),
        // The session this exchange opens with the authorization server is active from
        // where THIS request came from, which is the browser the grant arrived on.
        &user_pools::state::SessionActivity::of_request(ctx.parts()),
    );
    let Some(granted) = granted else {
        tracing::info!(
            load_balancer = %exchange.load_balancer_arn,
            "the grant the answer at the callback carried authorizes nobody here, so the \
             request is not authenticated"
        );
        return refused("the authorization grant authorizes nobody");
    };
    // The claims the provider minted for this user, read off the identity token it issued —
    // which is the document that states them — and the subject it identifies the user by.
    let claims = granted
        .id_token
        .as_deref()
        .and_then(|token| ::service_common::jwt::read(token).ok())
        .map(|read| ::serde_json::Value::Object(read.claims));
    let subject = claims
        .as_ref()
        .and_then(|claims| claims.get(SUBJECT_CLAIM))
        .and_then(::serde_json::Value::as_str)
        .unwrap_or(granted.username.as_str())
        .to_string();
    let expires_at = match now.checked_add(exchange.session_timeout) {
        Some(expires_at) => expires_at,
        // A timeout the clock cannot carry ends no session the clock could reach, so the
        // session lasts the documented default instead of taking the request down with it.
        None => now + DEFAULT_AUTHENTICATION_SESSION_TIMEOUT,
    };
    let sealed = {
        let mut store = state.lock();
        // The claims the target is told about this user are signed ONCE, here, under the
        // one key this emulator's load balancers sign with: a verifier reads the `kid` off
        // the token's header and finds that key.
        let claims_jws = claims
            .as_ref()
            .and_then(|claims| {
                store
                    .authenticated_sessions
                    .claims_signing_key()
                    .and_then(|key| key.signed_compact_jws(claims))
            })
            .unwrap_or_default();
        store.authenticated_sessions.seal(
            now,
            AuthenticatedSession {
                load_balancer_arn: exchange.load_balancer_arn.clone(),
                client_id: exchange.client_id.clone(),
                subject,
                access_token: granted.access_token.unwrap_or_default(),
                claims_jws,
                expires_at,
            },
        )
    };
    tracing::info!(
        load_balancer = %exchange.load_balancer_arn,
        user_pool = %granted.user_pool_id,
        "the load balancer authenticated a user at its own callback and sealed a session"
    );
    Served {
        status: FOUND_STATUS,
        location: Some(format!(
            "https://{authority}{target}",
            authority = exchange.client_authority,
            target = exchange.return_to
        )),
        headers: vec![(
            "set-cookie".to_string(),
            format!(
                "{name}={sealed}; Path=/; Max-Age={seconds}; Secure; HttpOnly; SameSite=Lax",
                name = exchange.session_cookie_name,
                seconds = exchange.session_timeout.as_secs()
            ),
        )],
        ..Served::default()
    }
}

/// Take the headers that speak for the load balancer OFF the request, whatever the client
/// sent under those names.
///
/// Done for every request a user-authentication action guards, before the action decides it:
/// a request the action lets through without authenticating anybody (`allow`) must reach the
/// target carrying no identity, exactly as one it authenticated carries the identity this load
/// balancer put there ([`admitted`]).
pub(super) fn cleared(headers: &mut Vec<(String, String)>) {
    headers.retain(|(name, _)| !CLAIMS_HEADERS.contains(&name.as_str()));
}

/// The headers the target is told about the user whose session admits this request, or
/// `None` where the request presents no live session of this load balancer for this
/// provider's app client — which is every request carrying a cookie nothing here sealed.
///
/// A pure READ of the session store: admitting a request moves no status and ends no
/// session.
pub(super) fn admitted(
    store: &ElbState,
    provider: &Provider,
    load_balancer_arn: &str,
    request: &DataPlaneRequest,
    now: SystemTime,
) -> Option<Vec<(String, String)>> {
    let session = presented_sessions(request, &provider.session_cookie_name).find_map(|id| {
        store
            .authenticated_sessions
            .presented(&id, load_balancer_arn, now)
    })?;
    // A session admits a request only while it is a session of the action's CURRENT
    // configuration: it was sealed for one app client of one provider, so a rule repointed
    // at another client admits nobody on the sessions the superseded one sealed.
    if session.client_id != provider.client_id {
        return None;
    }
    Some(vec![
        (ACCESS_TOKEN_HEADER.to_string(), session.access_token.clone()),
        (IDENTITY_HEADER.to_string(), session.subject.clone()),
        (CLAIMS_HEADER.to_string(), session.claims_jws.clone()),
    ])
}

/// The ids the request presents under the session cookie's name, in the order it carried
/// them.
///
/// An Application Load Balancer splits a session over as many cookies as it needs, each the
/// configured name with its own index behind it ([`super::user_authentication`] reads the
/// same names), so every one of them names a session of this load balancer.
fn presented_sessions<'r>(
    request: &'r DataPlaneRequest,
    session_cookie_name: &'r str,
) -> impl Iterator<Item = String> + 'r {
    super::target_group_selection::carried_cookies(
        request.header(super::target_group_selection::COOKIE_HEADER),
    )
    .filter(move |(name, _)| {
        *name == session_cookie_name
            || name
                .strip_prefix(session_cookie_name)
                .is_some_and(|rest| rest.starts_with('-'))
    })
    .map(|(_, value)| value.to_string())
}

/// The nonce the request brings back under [`NONCE_COOKIE`], where it carries one.
fn carried_nonce(request: &DataPlaneRequest) -> Option<String> {
    super::target_group_selection::carried_cookies(
        request.header(super::target_group_selection::COOKIE_HEADER),
    )
    .find(|(name, value)| *name == NONCE_COOKIE && !value.is_empty())
    .map(|(_, value)| value.to_string())
}

/// What the `state` of one flow carries ([`challenge`]).
struct SentState {
    /// Where the client was going when the flow started, as a request target. Compared and
    /// re-joined to the load balancer's own authority, never followed as an address of its
    /// own, so nothing a client wrote can send it off this load balancer.
    return_to: String,
    /// The digest of the nonce that travelled in the cookie beside it.
    nonce: String,
}

/// `document` as the `state` carries it: one opaque value, which is what RFC 6749 §4.1.1
/// states of it ("an opaque value used by the client to maintain state").
fn encoded_state(document: &str) -> String {
    use ::base64::Engine as _;
    ::base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(document.as_bytes())
}

/// What the `state` an answer came back with carries, or `None` for a value this load
/// balancer did not send: one that is not base64url, is not a JSON object, or names no
/// target and nonce.
fn decoded_state(state: &str) -> Option<SentState> {
    use ::base64::Engine as _;
    let decoded = ::base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(state.as_bytes())
        .ok()?;
    let document: ::serde_json::Value = ::serde_json::from_slice(&decoded).ok()?;
    let member = |name: &str| {
        document
            .get(name)
            .and_then(::serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    // The target has to be a path of this load balancer's own, so a value carrying an
    // authority or a scheme names no address this answers for.
    let return_to = member(STATE_RETURN_TO_MEMBER).filter(|target| target.starts_with('/'))?;
    Some(SentState {
        return_to,
        nonce: member(STATE_NONCE_MEMBER)?,
    })
}

/// The digest the `state` carries the nonce as: the nonce itself travels in the cookie, so
/// what the state states is a value a holder of the state alone cannot turn back into it.
fn nonce_digest(nonce: &str) -> String {
    use ::sha2::Digest as _;
    ::hex::encode(::sha2::Sha256::digest(nonce.as_bytes()))
}

/// The authority the CLIENT dialled, as the address it is sent back to carries it: its host
/// and its own port where that is not the one `https` implies.
fn client_authority(request: &DataPlaneRequest) -> String {
    match request.client_port.filter(|port| *port != HTTPS_PORT) {
        Some(port) => format!("{}:{port}", request.host),
        None => request.host.clone(),
    }
}

/// The port an `https` URL implies, and so leaves out.
const HTTPS_PORT: i32 = 443;

/// The refusal an authentication that failed is answered with: "Return an HTTP 401
/// Unauthorized error" is what Elastic Load Balancing answers a request whose user is not
/// authenticated, and a sign-in that did not complete leaves the user exactly that.
///
/// `reason` is recorded for the operator and carried in no response: what a client is told
/// is the status alone.
fn refused(reason: &str) -> Served {
    tracing::info!(reason, "the load balancer authenticated no user at its own callback");
    Served::status(UNAUTHORIZED_STATUS)
}

/// The parameters `query` states, in the order it states them, read by the maintained
/// reader of that grammar.
fn query_parameters(query: &str) -> Vec<(String, String)> {
    ::url::form_urlencoded::parse(query.as_bytes())
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

/// The session timeout one action states, bounded by what the model admits — "the maximum
/// duration of the authentication session, in seconds" — and the documented default for an
/// action stating none ([`DEFAULT_AUTHENTICATION_SESSION_TIMEOUT`]).
///
/// A value of zero or less states no session at all, so the default stands there too: a
/// session the clock has already ended would admit nobody the instant it was sealed.
pub(super) fn session_timeout(stated: Option<i64>) -> Duration {
    stated
        .filter(|seconds| *seconds > 0)
        .map_or(DEFAULT_AUTHENTICATION_SESSION_TIMEOUT, |seconds| {
            Duration::from_secs(seconds.unsigned_abs())
        })
}

#[cfg(test)]
mod tests {
    //! The pure rules this module owns: what the challenge values tie together, what a
    //! callback resolves to, and the session timeout one action states. What the plane
    //! SERVES is pinned end to end in `tests/all/alb_cognito_authentication_callback.rs`.

    use super::*;

    /// The request every row is answered for: one the client addressed at the callback
    /// path, carrying `query` and `cookie`.
    fn at_the_callback(query: &str, cookie: Option<&str>) -> DataPlaneRequest {
        DataPlaneRequest {
            method: "GET".to_string(),
            path: CALLBACK_PATH.to_string(),
            query: query.to_string(),
            host: "shop.example.com".to_string(),
            headers: cookie
                .map(|carried| vec![("cookie".to_string(), carried.to_string())])
                .unwrap_or_default(),
            ..DataPlaneRequest::default()
        }
    }

    /// A provider whose authorization server this emulator holds.
    fn provider() -> Provider {
        Provider {
            authorization_endpoint: "https://127.0.0.1:9297/oauth2/authorize".to_string(),
            client_id: "4example".to_string(),
            scope: "openid email".to_string(),
            session_cookie_name: "AWSELBAuthSessionCookie".to_string(),
            session_timeout: DEFAULT_AUTHENTICATION_SESSION_TIMEOUT,
            extra_parameters: Default::default(),
            on_unauthenticated_request: String::new(),
            exchanges_in_process: true,
        }
    }

    /// The challenge values one request to `path` was redirected with: the `state` the
    /// authorization request carried, and the nonce the cookie carried beside it.
    fn challenged(path: &str) -> (String, String) {
        let request = DataPlaneRequest {
            path: path.to_string(),
            ..at_the_callback("", None)
        };
        let challenge = challenge(&request);
        let nonce = challenge
            .nonce_cookie
            .strip_prefix(&format!("{NONCE_COOKIE}="))
            .and_then(|rest| rest.split(';').next())
            .expect("the challenge sets a nonce")
            .to_string();
        (challenge.state, nonce)
    }

    /// RULE: the `state` a challenge sends carries the target the client was going to and
    /// the digest of the nonce set beside it, and only the two together read back.
    #[test]
    fn the_challenge_ties_the_state_to_the_nonce_it_sets() {
        // The rows differ along what the rule generalises over: the target the client was
        // going to.
        let rows: &[(&str, &str, &str)] = &[
            ("the root", "/", ""),
            ("a path", "/basket", ""),
            ("a path with a query", "/search", "q=socks&page=2"),
        ];
        for (case, path, query) in rows {
            let request = DataPlaneRequest {
                path: (*path).to_string(),
                query: (*query).to_string(),
                ..at_the_callback("", None)
            };
            let challenge = challenge(&request);
            let nonce = challenge
                .nonce_cookie
                .strip_prefix(&format!("{NONCE_COOKIE}="))
                .and_then(|rest| rest.split(';').next())
                .unwrap_or_else(|| panic!("case {case:?}: no nonce in {:?}", challenge.nonce_cookie))
                .to_string();
            let sent = decoded_state(&challenge.state)
                .unwrap_or_else(|| panic!("case {case:?}: the state does not read back"));
            assert_eq!(
                sent.return_to,
                request.request_target(),
                "case {case:?}: expected the target the client was going to, got {:?}",
                sent.return_to
            );
            assert_eq!(
                sent.nonce,
                nonce_digest(&nonce),
                "case {case:?}: the state must name the nonce it set, got {:?}",
                sent.nonce
            );
            assert!(
                !challenge.state.contains(&nonce),
                "case {case:?}: the state must not carry the nonce itself, got {:?}",
                challenge.state
            );
        }
    }

    /// RULE: an authorization answer at the callback is refused with HTTP 401 unless it
    /// carries a grant together with the state and the nonce this load balancer sent — and
    /// a refusal is never a fresh challenge.
    #[test]
    fn an_answer_that_authenticates_nobody_is_refused_with_401() {
        let (state, nonce) = challenged("/");
        let cookie = format!("{NONCE_COOKIE}={nonce}");
        // (case, the query the answer carried, the cookie the client brought back)
        let rows: Vec<(&str, String, Option<String>)> = vec![
            (
                "an error instead of a grant",
                format!("error=access_denied&state={state}"),
                Some(cookie.clone()),
            ),
            ("no grant at all", format!("state={state}"), Some(cookie.clone())),
            ("no state at all", "code=a-forged-code".to_string(), Some(cookie.clone())),
            (
                "a state this load balancer did not send",
                "code=a-forged-code&state=not-the-one-sent".to_string(),
                Some(cookie.clone()),
            ),
            (
                "no nonce brought back",
                format!("code=a-forged-code&state={state}"),
                None,
            ),
            (
                "another nonce brought back",
                format!("code=a-forged-code&state={state}"),
                Some(format!("{NONCE_COOKIE}=0123456789abcdef0123456789abcdef")),
            ),
            ("nothing at all", String::new(), None),
        ];
        for (case, query, carried) in rows {
            let answered = callback(
                &provider(),
                "authenticate-cognito",
                "arn:aws:elasticloadbalancing:us-west-2:111111111111:loadbalancer/app/shop/1",
                &at_the_callback(&query, carried.as_deref()),
            );
            match answered {
                Callback::Refused(served) => {
                    assert_eq!(
                        served.status, UNAUTHORIZED_STATUS,
                        "case {case:?}: expected HTTP {UNAUTHORIZED_STATUS}, got {}",
                        served.status
                    );
                    assert!(
                        served.location.is_none(),
                        "case {case:?}: a failed authentication must not be a fresh challenge, \
                         got {:?}",
                        served.location
                    );
                }
                Callback::Exchange(_) => {
                    panic!("case {case:?}: expected a refusal, got an exchange")
                }
            }
        }
    }

    /// RULE: an answer carrying the grant, the state and the nonce this load balancer sent
    /// is EXCHANGED at the authorization server that issued it — and only for a provider
    /// this emulator serves that server for.
    #[test]
    fn a_tied_answer_is_exchanged_at_the_server_that_issued_the_grant() {
        let (state, nonce) = challenged("/");
        let answered = at_the_callback(
            &format!("code=a-real-code&state={state}"),
            Some(&format!("{NONCE_COOKIE}={nonce}")),
        );
        let lb = "arn:aws:elasticloadbalancing:us-west-2:111111111111:loadbalancer/app/shop/1";
        match callback(&provider(), "authenticate-cognito", lb, &answered) {
            Callback::Exchange(exchange) => {
                assert_eq!(
                    exchange.code, "a-real-code",
                    "case a tied answer: expected the grant it carried, got {:?}",
                    exchange.code
                );
                assert_eq!(
                    exchange.callback_url, "https://shop.example.com/oauth2/idpresponse",
                    "case a tied answer: expected the callback the grant was issued for, got {:?}",
                    exchange.callback_url
                );
                assert_eq!(
                    exchange.return_to, "/",
                    "case a tied answer: expected where the client was going, got {:?}",
                    exchange.return_to
                );
            }
            Callback::Refused(served) => panic!(
                "case a tied answer: expected an exchange, got HTTP {}",
                served.status
            ),
        }
        // A provider whose token endpoint is outside this emulator verifies no grant.
        let outside = Provider {
            exchanges_in_process: false,
            ..provider()
        };
        match callback(&outside, "authenticate-cognito", lb, &answered) {
            Callback::Refused(served) => assert_eq!(
                served.status, UNAUTHORIZED_STATUS,
                "case a provider outside this emulator: expected HTTP {UNAUTHORIZED_STATUS}, got {}",
                served.status
            ),
            Callback::Exchange(_) => {
                panic!("case a provider outside this emulator: no grant of its own can be exchanged")
            }
        }
    }

    /// RULE: the headers that speak for the load balancer are taken off every guarded
    /// request, whatever the client sent under them, and nothing else is touched.
    #[test]
    fn what_speaks_for_the_load_balancer_is_taken_off_the_request() {
        let mut headers: Vec<(String, String)> = [
            ("host", "shop.example.com"),
            (ACCESS_TOKEN_HEADER, "a token the client wrote"),
            ("cookie", "AWSELBAuthSessionCookie=forged"),
            (IDENTITY_HEADER, "somebody-else"),
            (CLAIMS_HEADER, "a.jwt.the-client-wrote"),
            ("x-amzn-oidc-dataset", "a name that only starts the same"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        cleared(&mut headers);
        let named: Vec<&str> = headers.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            named,
            vec![
                "host",
                "cookie",
                "x-amzn-oidc-dataset",
            ],
            "case a client that wrote the load balancer's own headers: expected exactly the \
             client's own headers to remain, got {named:?}"
        );
    }

    /// RULE: the session lasts as long as the action states, and the documented default
    /// where it states nothing usable.
    #[test]
    fn the_session_lasts_as_long_as_the_action_states() {
        // (case, the stated SessionTimeout, the span the session lasts)
        let rows: &[(&str, Option<i64>, Duration)] = &[
            ("an hour", Some(3_600), Duration::from_secs(3_600)),
            ("a day", Some(86_400), Duration::from_secs(86_400)),
            (
                "nothing stated",
                None,
                DEFAULT_AUTHENTICATION_SESSION_TIMEOUT,
            ),
            ("zero", Some(0), DEFAULT_AUTHENTICATION_SESSION_TIMEOUT),
            (
                "a negative value",
                Some(-10),
                DEFAULT_AUTHENTICATION_SESSION_TIMEOUT,
            ),
        ];
        for (case, stated, expected) in rows {
            let read = session_timeout(*stated);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
