// SPDX-License-Identifier: CC0-1.0

//! The OAuth2 endpoints a user pool serves on its DOMAIN: the token endpoint, the user-info
//! endpoint and the revocation endpoint.
//!
//! A pool's hosted authorization server is reached on the domain `CreateUserPoolDomain`
//! created — "a user pool domain hosts managed login, an authorization server and web server
//! for authentication in your application" (that operation's own doc) — and the OpenID
//! Connect discovery document of the pool is what names each endpoint of it
//! ([`crate::state::UserPool::openid_configuration`]). Those endpoints are not operations of
//! this service's Smithy model: they are the OAuth2 wire (RFC 6749 §3.2, RFC 7009 §2) and the
//! OpenID Connect UserInfo endpoint (OpenID Connect Core §5.3), each spoken in
//! `application/x-www-form-urlencoded` and answered in JSON, so no routing key names one and
//! they are answered through [`super::EmulatedService::override_routing_error`], the seam the
//! router consults for a request that named no modelled operation.
//!
//! ## Where they are served
//!
//! On THIS emulator's endpoint, at the paths a pool's hosted authorization server answers
//! them at: `<endpoint>/oauth2/token` and its two siblings. On AWS the DOMAIN is the HOST
//! those paths are served on (`<domain>.auth.<region>.amazoncognito.com/oauth2/token`), and
//! the path never carries the domain name — a client that follows the pool's discovery
//! document builds exactly those paths — so they are served at the root of the one endpoint
//! this emulator is reached on, because a URL a service hands a caller to fetch later has to
//! lead back to the emulator the caller reached and this emulator answers one address.
//!
//! WHICH pool's authorization server answers one request is therefore read from the request:
//! the HOST it addressed, whose whole name is a CUSTOM domain and whose first label is a
//! PREFIX domain one pool holds ([`addressed_domains`]) — which is where AWS carries it — and
//! otherwise the app client it authenticates as or names, or the access token the user-info
//! endpoint presents ([`addressed_pool`]), so a client that resolves no name of this emulator
//! and dials its endpoint directly is served too. The DOMAIN-prefixed paths
//! (`<endpoint>/<domain>/oauth2/token`) are served beside them, where the domain string
//! resolves to one pool
//! ([`crate::state::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::domain`]),
//! for a client that was handed one of those addresses.
//!
//! ## What each one does
//!
//! * **token** (`POST`): the grants an app client of the pool may exchange. `refresh_token`
//!   answers a new access and id token for the sign-in the presented refresh token names, and
//!   the refresh token the caller holds from here: an app client that ROTATES its refresh
//!   tokens is answered the replacement and the submitted token stops authorizing a refresh
//!   once its retry grace period lapses, while one that does not rotate is answered NO new
//!   refresh token and the one the caller holds stays in force — the same two readings
//!   `GetTokensFromRefreshToken` applies
//!   ([`crate::state::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::issue_rotated_tokens`]
//!   and
//!   [`crate::state::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::refresh_tokens`]).
//!   `client_credentials` answers the machine-to-machine access token of the app client
//!   itself, carrying the scopes the grant authorizes
//!   ([`crate::state::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::issue_client_token`]).
//!   `authorization_code` answers the tokens of the sign-in the presented code authorizes —
//!   the code a pool's hosted sign-in pages handed this app client
//!   ([`super::hosted_ui`]) — once, since a code is redeemable one time, and only to the app
//!   client, the callback and the proof key it was issued for.
//! * **userInfo** (`GET` or `POST`): the claims of the user whose access token the request
//!   presents as a bearer credential, bounded by the attributes the app client that token was
//!   issued for may read — the same bound `GetUser` applies to the same user.
//! * **revoke** (`POST`): revokes the sign-in the presented refresh token belongs to, which is
//!   the same revocation `RevokeToken` performs — and only for the app client the token was
//!   issued to, since an app client that does not hold the token may not end another's
//!   sign-ins ([`revoke`]).
//!
//! Every refusal is the OAuth2 error of its endpoint: the `error` code of RFC 6749 §5.2 and
//! RFC 7009 §2.2.1 for the token and revocation endpoints, and the `invalid_token` of RFC 6750
//! §3.1 for the user-info endpoint — the codes a client branches on, and no invented prose
//! beside them. A refusal of the BEARER credential the user-info endpoint authenticates its
//! caller by states that code again in the `WWW-Authenticate` challenge of RFC 6750 §3, beside
//! the realm it was refused in ([`bearer_challenge`]), and every answer of these endpoints —
//! grant and refusal alike — is the JSON document its media type states
//! ([`JSON_MEDIA_TYPE`]).
//!
//! ## Who may read the answer
//!
//! A single-page application makes these calls from a PAGE, so a browser decides whether it
//! may read what came back. Every answer to a request that states an origin carries the
//! CREDENTIALED cross-origin permission for that origin — the grants here are made with a
//! credential — and the preflight a browser sends before such a call is answered with the
//! terms of the endpoint it precedes ([`shared_with_the_stated_origin`], [`preflight`]). None
//! of it decides whether the request is SERVED: that is the credential's to decide
//! ([`answer`]).

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;

/// The path segment the three endpoints of a pool's authorization server live under, and the
/// last segment of each one.
const OAUTH2_SEGMENT: &str = "oauth2";
/// See [`OAUTH2_SEGMENT`].
const TOKEN_SEGMENT: &str = "token";
/// See [`OAUTH2_SEGMENT`]. Spelled as the discovery document announces it.
const USER_INFO_SEGMENT: &str = "userInfo";
/// See [`OAUTH2_SEGMENT`].
const REVOKE_SEGMENT: &str = "revoke";

/// The field a token request states the grant it is making in (RFC 6749 §4), and the two
/// grants an app client of a pool exchanges here.
const GRANT_TYPE_FIELD: &str = "grant_type";
/// See [`GRANT_TYPE_FIELD`].
const REFRESH_TOKEN_GRANT: &str = "refresh_token";
/// See [`GRANT_TYPE_FIELD`].
const CLIENT_CREDENTIALS_GRANT: &str = "client_credentials";
/// The grant the hosted sign-in pages hand a caller a code for (RFC 6749 §4.1).
const AUTHORIZATION_CODE_GRANT: &str = "authorization_code";

/// The fields a request states its app client, its secret, the refresh token and the scopes
/// in.
const CLIENT_ID_FIELD: &str = "client_id";
/// See [`CLIENT_ID_FIELD`].
const CLIENT_SECRET_FIELD: &str = "client_secret";
/// See [`CLIENT_ID_FIELD`].
const REFRESH_TOKEN_FIELD: &str = "refresh_token";
/// See [`CLIENT_ID_FIELD`].
const SCOPE_FIELD: &str = "scope";
/// The field a revocation states the token it revokes in (RFC 7009 §2.1).
const TOKEN_FIELD: &str = "token";
/// The field the authorization-code grant states the code it redeems in (RFC 6749 §4.1.3).
const CODE_FIELD: &str = "code";
/// The field that grant states the callback the code was issued for in (RFC 6749 §4.1.3).
const REDIRECT_URI_FIELD: &str = "redirect_uri";
/// The field that grant states the proof key the code is bound to in (RFC 7636 §4.5).
const CODE_VERIFIER_FIELD: &str = "code_verifier";

/// The OAuth2 flow an app client's `AllowedOAuthFlows` has to carry for the
/// `authorization_code` grant: "`code` Issue a code that your application can exchange for
/// user pool tokens" (`CreateUserPoolClient` in this service's model).
const CODE_FLOW: &str = "code";

/// How the scopes of one grant travel: "a list of space-delimited, case-sensitive strings"
/// (RFC 6749 §3.3).
const SCOPE_SEPARATOR: char = ' ';

/// The OAuth2 flow an app client's `AllowedOAuthFlows` has to carry for the
/// `client_credentials` grant: "`client_credentials` Issue the access token from the
/// /oauth2/token endpoint directly to a non-person user" (`CreateUserPoolClient` in this
/// service's model).
const CLIENT_CREDENTIALS_FLOW: &str = "client_credentials";

/// The header a request authenticates its app client in, and the scheme the token endpoint
/// takes there: "client_secret_basic", one of the two methods the pool's discovery document
/// advertises (OpenID Connect Core §9).
const AUTHORIZATION_HEADER: &str = "authorization";

/// One of the two authentication schemes these endpoints read a credential under, each with
/// the spelling the `Authorization` header and a `WWW-Authenticate` refusal state it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthScheme {
    /// HTTP Basic, which carries an app client's id and secret (RFC 6749 §2.3.1).
    Basic,
    /// Bearer, which an access token is presented under (RFC 6750 §2.1).
    Bearer,
}

impl AuthScheme {
    /// The scheme token as a request spells it, compared without case (RFC 9110 §11.1).
    fn presented(self) -> &'static str {
        match self {
            Self::Basic => "basic",
            Self::Bearer => "bearer",
        }
    }

    /// The scheme as a `WWW-Authenticate` challenge states it.
    fn stated(self) -> &'static str {
        match self {
            Self::Basic => "Basic",
            Self::Bearer => "Bearer",
        }
    }
}

/// The header a refusal of a credential names the scheme it expected in (RFC 6750 §3).
const AUTHENTICATE_HEADER: &str = "www-authenticate";

/// The media type every answer of these endpoints carries, with the character encoding its
/// JSON document is served in.
///
/// RECORDED behaviour: a pool's hosted authorization server types its JSON answers
/// `application/json;charset=UTF-8` — the grants and the refusals alike, since both carry a
/// JSON document — which is what a client that selects its parser from the response media
/// type reads. The whole value is fixed text: nothing in it comes from the request or the
/// pool.
const JSON_MEDIA_TYPE: &str = "application/json;charset=UTF-8";

/// The error codes a token or revocation request is refused with (RFC 6749 §5.2, RFC 7009
/// §2.2.1).
const INVALID_REQUEST: &str = "invalid_request";
/// See [`INVALID_REQUEST`].
const INVALID_CLIENT: &str = "invalid_client";
/// See [`INVALID_REQUEST`].
const INVALID_GRANT: &str = "invalid_grant";
/// See [`INVALID_REQUEST`].
const UNSUPPORTED_GRANT_TYPE: &str = "unsupported_grant_type";
/// The code a revocation of a token the app client does not revoke is refused with (RFC 7009
/// §2.2.1).
const UNSUPPORTED_TOKEN_TYPE: &str = "unsupported_token_type";
/// The code a bearer credential that does not authorize the request is refused with (RFC 6750
/// §3.1).
const INVALID_TOKEN: &str = "invalid_token";

/// The type an access token of this authorization server is presented as, which every answer
/// that carries one states (RFC 6749 §7.1).
const BEARER_TOKEN_TYPE: &str = "Bearer";

/// This service's state, as these endpoints hold it under the lock.
type State =
    crate::state::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState;

/// Which endpoint of a pool's authorization server a request addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Endpoint {
    /// `/oauth2/token`, and `/<domain>/oauth2/token`.
    Token,
    /// `/oauth2/userInfo`, and `/<domain>/oauth2/userInfo`.
    UserInfo,
    /// `/oauth2/revoke`, and `/<domain>/oauth2/revoke`.
    Revoke,
}

impl Endpoint {
    /// The endpoint the last path segment names, or `None` for a segment that names none.
    fn of(segment: &str) -> Option<Self> {
        match segment {
            TOKEN_SEGMENT => Some(Self::Token),
            USER_INFO_SEGMENT => Some(Self::UserInfo),
            REVOKE_SEGMENT => Some(Self::Revoke),
            _ => None,
        }
    }

    /// Whether this endpoint answers a request made with `method`: the token and revocation
    /// endpoints take the `POST` their form-encoded request body travels in (RFC 6749 §3.2,
    /// RFC 7009 §2.1), and the user-info endpoint takes "either HTTP GET or HTTP POST"
    /// (OpenID Connect Core §5.3.1).
    fn answers(self, method: &str) -> bool {
        match self {
            Self::Token | Self::Revoke => method.eq_ignore_ascii_case("POST"),
            Self::UserInfo => {
                method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("POST")
            }
        }
    }

    /// The methods it answers, as a CORS preflight answer names the ones a page may use
    /// ([`preflight`]): the same reading [`Self::answers`] applies, stated rather than asked.
    fn answered_methods(self) -> &'static str {
        match self {
            Self::Token | Self::Revoke => "POST",
            Self::UserInfo => "GET, POST",
        }
    }
}

/// The endpoint `path` addresses, and the DOMAIN it names it under where it names one:
/// `/oauth2/<endpoint>`, the path a pool's hosted authorization server answers at, and
/// `/<domain>/oauth2/<endpoint>` beside it — and nothing else, so a path of any other shape
/// is no endpoint of an authorization server.
fn addressed(path: &str) -> Option<(Option<&str>, Endpoint)> {
    let mut segments = path.trim_start_matches('/').split('/');
    let first = segments.next().filter(|segment| !segment.is_empty())?;
    // The path of the endpoint itself, which is where a client that followed the pool's
    // discovery document arrives.
    if first == OAUTH2_SEGMENT {
        let endpoint = Endpoint::of(segments.next()?)?;
        return segments.next().is_none().then_some((None, endpoint));
    }
    if segments.next()? != OAUTH2_SEGMENT {
        return None;
    }
    let endpoint = Endpoint::of(segments.next()?)?;
    // Nothing may follow: `/<domain>/oauth2/token/anything` is not the token endpoint.
    if segments.next().is_some() {
        return None;
    }
    Some((Some(first), endpoint))
}

/// The path of a request, read the one way this service's non-modelled seams read it
/// ([`super::request_path::of`]).
fn request_path(uri: &str) -> &str {
    super::request_path::of(uri)
}

/// Whether `parts` addresses one of these endpoints — the request [`answer`] answers.
///
/// Read over the buffered parts, which is what the claiming seam
/// ([`super::EmulatedService::can_handle`]) is handed, by the same rule [`answer`] applies to
/// the request dispatch builds: both readings are here so the request this service CLAIMS and
/// the request it ANSWERS cannot drift apart. The CORS PREFLIGHT a browser sends before a
/// cross-origin call to one of them is claimed too, since the call it precedes is
/// ([`cross_origin_preflight`]).
pub fn is_endpoint(parts: &::http::request::Parts) -> bool {
    let header = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    addressed(request_path(&parts.uri.to_string())).is_some_and(|(_, endpoint)| {
        endpoint.answers(parts.method.as_str())
            || cross_origin_preflight(
                parts.method.as_str(),
                header(ORIGIN_HEADER),
                header(REQUEST_METHOD_HEADER),
            )
    })
}

/// What this service answers the OAuth2 request `req`, or `None` for a request that addresses
/// none of these endpoints, addresses one with a method it does not answer, or names a
/// DOMAIN this emulator holds no pool under — each of which keeps whatever answer the caller
/// would otherwise give.
pub fn answer<Eng: Send + Sync + 'static>(
    engine: &Eng,
    credentials: &::emulator_server::CredentialStore,
    req: &RtRequest,
) -> Option<RtResponse> {
    let (domain, endpoint) = addressed(request_path(req.uri()))?;
    // The PREFLIGHT a browser sends before a cross-origin call to this endpoint is answered
    // from the request alone: it carries no credential and no grant — it asks whether the call
    // it precedes may be made at all — so it reads no state and resolves no pool, exactly as
    // the preflight of this service's API does ([`super::cors_preflight`]).
    if cross_origin_preflight(
        req.method(),
        stated_origin(req),
        req.headers().get(REQUEST_METHOD_HEADER),
    ) {
        return Some(shared_with_the_stated_origin(req, preflight(req, endpoint)));
    }
    if !endpoint.answers(req.method()) {
        return None;
    }
    // Nothing of the BROWSER headers a request carries decides whether it is served here: a
    // pool's authorization server is a public endpoint any client reaches, and each of these
    // endpoints admits a request on the CREDENTIAL the request itself presents — the app
    // client's own secret at the token and revocation endpoints (RFC 6749 §5.2), the
    // single-use code and its proof key, the refresh token, and the bearer access token at
    // the user-info endpoint (RFC 6750 §3.1) — none of which a page of another site holds.
    // The origin a request states shapes only WHO MAY READ the answer
    // ([`shared_with_the_stated_origin`]).
    let state = crate::state::service_state(engine)?;
    let now = ::std::time::SystemTime::now();
    let fields = fields_of(req);
    let presented = presented_credential(req, AuthScheme::Bearer);
    // The pool whose authorization server answers, resolved before anything else of the
    // request is read. A path naming a DOMAIN no pool of this emulator holds serves no
    // authorization server at all; one naming the endpoint's own path is served by the pool
    // the request itself names ([`addressed_pool`]), and a request that names none of this
    // emulator's is refused the credential it presented rather than served.
    let user_pool_id = {
        let guard = state.lock();
        match domain {
            Some(domain) => guard.domain(domain).map(|stored| stored.user_pool_id.clone())?,
            None => {
                // The HOST a client that resolved the pool's hosted domain addressed, which
                // is where AWS carries the domain — the domain itself, or the CloudFront
                // endpoint this service announces as fronting it
                // ([`crate::state::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::domain_addressed_as`]).
                let by_host = addressed_domains(req)
                    .find_map(|named| guard.domain_addressed_as(named))
                    .map(|stored| stored.user_pool_id.clone());
                let resolved = by_host.or_else(|| {
                    addressed_pool(&guard, req, &fields, presented.as_deref())
                });
                match resolved {
                    Some(user_pool_id) => user_pool_id,
                    None => {
                        return Some(shared_with_the_stated_origin(
                            req,
                            unknown_client(endpoint, presented.as_deref()),
                        ))
                    }
                }
            }
        }
    };
    let mut guard = state.lock();
    let answered = match endpoint {
        Endpoint::Token => token(&mut guard, &user_pool_id, req, &fields, credentials, now),
        Endpoint::UserInfo => user_info(&guard, &user_pool_id, presented.as_deref(), now),
        Endpoint::Revoke => revoke(&mut guard, &user_pool_id, req, &fields),
    };
    Some(shared_with_the_stated_origin(req, answered))
}

/// `answered` carrying the CORS permission for the origin `req` states, where it states one.
///
/// The permission names THAT origin rather than the wildcard, which is the form an endpoint a
/// request may carry a credential to states it in, and it is this endpoint's standing
/// statement about the API it shares, so nothing of the request but the origin reaches it. It
/// decides only what a PAGE may read of the answer: whether the request is served at all is
/// decided by the credential it presents ([`answer`]), exactly as a pool's own authorization
/// server decides it.
///
/// A grant of this endpoint is made with a CREDENTIAL — the app client's own secret, a
/// refresh token, a bearer access token — so the permission is the CREDENTIALED one: beside
/// the origin it names, the answer states that a page may send the request with its
/// credentials ([`ALLOW_CREDENTIALS_HEADER`]), which a browser requires before it hands such
/// an answer to the page at all, and which of the request's own headers the answer turns on
/// ([`VARY_HEADER`]), so a cache that holds one answer does not serve it to a request that
/// asked something else. Both travel on the grant and on the refusal alike, since a page
/// reads either one.
fn shared_with_the_stated_origin(req: &RtRequest, mut answered: RtResponse) -> RtResponse {
    if let Some(origin) = stated_origin(req) {
        set_header(&mut answered, ALLOW_ORIGIN_HEADER, origin);
        set_header(&mut answered, ALLOW_CREDENTIALS_HEADER, ALLOW_CREDENTIALS);
        set_header(&mut answered, VARY_HEADER, VARIES_BY);
    }
    answered
}

/// The origin a page this request acts for is served from, as the request states it: an origin
/// of some address, which is the only kind a permission can name — a page served from no
/// address at all states [`NULL_ORIGIN`], which is an origin of nothing and is never permitted.
fn stated_origin(req: &RtRequest) -> Option<&str> {
    req.headers()
        .get(ORIGIN_HEADER)
        .map(str::trim)
        .filter(|origin| !origin.is_empty() && *origin != NULL_ORIGIN)
}

/// Whether a request made with `method`, stating `origin` and asking about the method
/// `asked_about`, is the CORS PREFLIGHT a browser sends before a cross-origin call to one of
/// these endpoints: the `OPTIONS` of the Fetch standard's "CORS-preflight request", which
/// states the origin the page acts for and the method it intends to use. A request stating no
/// origin asks for a permission there is nobody to answer for, and one asking about no method
/// asks nothing a CORS answer could answer: neither is a preflight, and each keeps whatever
/// answer it would otherwise earn.
fn cross_origin_preflight(
    method: &str,
    origin: Option<&str>,
    asked_about: Option<&str>,
) -> bool {
    method.eq_ignore_ascii_case(PREFLIGHT_METHOD)
        && origin.is_some_and(|origin| !origin.trim().is_empty())
        && asked_about.is_some_and(|asked| !asked.trim().is_empty())
}

/// What this authorization server answers the preflight of a call to `endpoint`: the methods
/// that endpoint answers, the request headers the browser asked about as it spelled them, and
/// how long the answer may be cached — beside the credentialed permission every answer of
/// these endpoints carries for the origin it was asked by
/// ([`shared_with_the_stated_origin`], which the caller states).
///
/// A pure READ of the request: the terms are this endpoint's own standing statement about the
/// call it is about to be asked, so no state is consulted and none is written. The browser is
/// told the headers it ASKED about and nothing else of the request is echoed; a preflight that
/// asked about none is answered with no such permission at all rather than with an empty one.
fn preflight(req: &RtRequest, endpoint: Endpoint) -> RtResponse {
    let status = StatusCode::try_from(PREFLIGHT_STATUS).unwrap_or_else(|_| server_fault_status());
    let mut answered = RtResponse::new(status, SdkBody::empty());
    set_header(&mut answered, ALLOW_METHODS_HEADER, endpoint.answered_methods());
    if let Some(asked) = req
        .headers()
        .get(REQUEST_HEADERS_HEADER)
        .map(str::trim)
        .filter(|asked| !asked.is_empty())
    {
        set_header(&mut answered, ALLOW_HEADERS_HEADER, asked);
    }
    set_header(
        &mut answered,
        MAX_AGE_HEADER,
        &PREFLIGHT_MAX_AGE_SECONDS.to_string(),
    );
    set_header(&mut answered, "content-length", "0");
    answered
}

/// The DOMAIN candidates the HOST a request addressed names, in the order they are resolved:
/// the whole host, which is what a CUSTOM domain is — "for custom domains, this is the
/// fully-qualified domain name, such as auth.example.com" — and then every shorter run of its
/// LEADING labels, down to the first one, which is what a PREFIX domain is: "for prefix
/// domains, this is the prefix alone, such as myprefix. A prefix value of myprefix for a user
/// pool in the us-east-1 Region results in a domain of
/// myprefix.auth.us-east-1.amazoncognito.com" (`CreateUserPoolDomain.Domain` in this
/// service's model). That host is where a pool's hosted authorization server carries the
/// domain, so a request addressed on it is that pool's.
///
/// The leading labels are read run by run because the zone BEHIND them is whoever's serves
/// the domain: Amazon Cognito's own in the name a prefix domain yields, and the zone this
/// emulator answers in for the address it publishes that server at
/// ([`crate::state::hosted_ui_served_authority`]) — so one reading resolves a request
/// addressed at the domain's name, at the address this emulator publishes for it, and at the
/// prefix alone.
///
/// Empty for a request naming no host, and a host that names no labels of its own carries no
/// prefix candidate beyond itself — an address names no domain. How many candidates one request
/// can drive is bounded by what a DNS name may hold ([`MAX_ADDRESSED_LABELS`]), because each of
/// them is one lookup over the stored domains.
///
/// `pub(super)` because the BROWSER-facing pages of the same authorization server resolve the
/// pool they answer for the same way ([`super::hosted_ui`]), so one reading of where a
/// request carries a domain serves both planes.
pub(super) fn addressed_domains(req: &RtRequest) -> impl Iterator<Item = &str> {
    domains_of_host(req.headers().get("host"))
}

/// The most labels a host this reading looks a domain up by may hold: a DNS name is at most 255
/// octets and every label but the root carries at least two of them (RFC 1035), so a value
/// naming more labels than this is no DNS name and names no domain of this emulator — and the
/// work ONE request can drive here is bounded by it, since each candidate is one lookup over
/// the stored domains ([`addressed_domains`]).
const MAX_ADDRESSED_LABELS: usize = 127;

/// The same reading over the `Host` ALONE, for the claiming seam, which is handed the request's
/// parts rather than the request dispatch builds ([`super::hosted_ui::claims`]).
pub(super) fn domains_of_host(host: Option<&str>) -> impl Iterator<Item = &str> {
    let addressed = host
        .map(::service_common::data_plane_addressing::host_only)
        .filter(|host| {
            // A value longer than a DNS name may be, or carrying more labels than one may
            // hold, names no domain at all: the candidates are bounded before the first
            // lookup rather than after it.
            !host.is_empty()
                && host.len() <= MAX_ADDRESSED_HOST_LENGTH
                && host.split('.').count() <= MAX_ADDRESSED_LABELS
        });
    ::std::iter::successors(addressed, |named| {
        named
            .rsplit_once('.')
            .map(|(leading, _zone)| leading)
            .filter(|leading| !leading.is_empty())
    })
    .take(MAX_ADDRESSED_LABELS)
}

/// The most octets such a host may hold, from the same sentence: 255 octets is the whole of a
/// DNS name (RFC 1035), which is the bound every reading of a host in this workspace holds a
/// value to (`::service_common::data_plane_addressing::is_host_shaped`).
const MAX_ADDRESSED_HOST_LENGTH: usize = 255;

/// The pool whose authorization server answers a request made at the ENDPOINT's own path,
/// which names no domain: the pool of the app client the request authenticates as or names,
/// and the pool that issued the token a user-info request presents. `None` for a
/// request that names no app client and presents no token of this emulator, which names no
/// authorization server of it.
fn addressed_pool(
    state: &State,
    req: &RtRequest,
    fields: &[(String, String)],
    presented: Option<&str>,
) -> Option<String> {
    let named_client = authenticated_client(req, fields)
        .and_then(|credential| state.pool_of_client(&credential.client_id))
        .map(|pool| pool.id.clone());
    if let Some(user_pool_id) = named_client {
        return Some(user_pool_id);
    }
    // The user-info endpoint's request names no app client: the credential it presents is the
    // access token, and the authorization server it addresses is the one that ISSUED that
    // token — read off the stored record alone, because WHICH pool a request addresses is a
    // question about the credential's issuer and not about what the credential authorizes.
    // What it authorizes is then the endpoint's own to judge, which it does against the pool
    // resolved here ([`user_info`]), so a token that resolves its pool and authorizes nothing
    // is refused by the endpoint's own reading rather than answered as a request addressed to
    // no authorization server at all.
    let record = state.token(presented?)?;
    let pool = state.pool(&record.user_pool_id)?;
    Some(pool.id.clone())
}

/// The refusal a request to one of these endpoints that names no app client and no token of
/// this emulator earns: the credential each endpoint authenticates its caller by is the one
/// that was not accepted — the app client's own at the token and revocation endpoints (RFC
/// 6749 §5.2), the bearer access token at the user-info endpoint (RFC 6750 §3.1), whose
/// refusal states which of that endpoint's own requirements the presented value failed
/// ([`refused_bearer_credential`]), exactly as it does for a token of a pool the request did
/// resolve.
fn unknown_client(endpoint: Endpoint, presented: Option<&str>) -> RtResponse {
    match endpoint {
        Endpoint::Token | Endpoint::Revoke => error(400, INVALID_CLIENT),
        // A request that resolved no pool resolved no protection space either, so its
        // challenge names the scheme and the error class alone ([`bearer_challenge`]).
        Endpoint::UserInfo => refused_bearer_credential(None, presented, false),
    }
}

/// The refusal a request a browser sent from ANOTHER SITE earns on the BROWSER-FACING pages
/// of the same authorization server ([`super::hosted_ui`]), or `None` for one no browser sent
/// cross-site.
///
/// A web page cannot be allowed to drive the sign-in pages of an authorization server running
/// on the developer's own machine: the sign-in form is submitted with a `POST` a page may send
/// cross-site without a preflight, and a visit to the authorization endpoint acts on the
/// browser's own session cookie. The verdict is the CORE's own reading of the headers a
/// browser sets (`Origin` and `Sec-Fetch-Site`), under the same-origin-only posture the core
/// applies to every request it serves itself, so that plane cannot be a hole in that rule; a
/// client that is no browser sets neither header and is served.
///
/// The OAuth2 endpoints beside those pages do NOT apply it: they admit a request on the
/// credential it presents rather than on the headers it carries, which is how a pool's own
/// authorization server admits one ([`answer`]).
pub(super) fn cross_site_browser(req: &RtRequest) -> Option<RtResponse> {
    let header = |name: &str| req.headers().get(name).map(str::trim).filter(|v| !v.is_empty());
    // Read against the address the request was ADDRESSED to — its `Host`, which for a browser
    // is the authority it dialled — through the tree's one reading of that question
    // (`service_common::data_plane_addressing::self_origin_handshake_verdict`, which hands the
    // core's classification both spellings of this emulator's own origin). The core's reading
    // alone is handed no self-origin to compare with, so it refuses every stated origin,
    // including a page of THIS endpoint's own; a request naming no host at all compares
    // against no origin and so stays refused.
    let verdict = ::service_common::data_plane_addressing::self_origin_handshake_verdict(
        header(ORIGIN_HEADER),
        header("sec-fetch-site"),
        header("host").unwrap_or_default(),
    );
    match verdict {
        ::emulator_server::BrowserVerdict::Allow => None,
        // RFC 6749 §5.2 `invalid_request`: the request is not one this endpoint serves. It
        // carries no CORS permission, so the page cannot read it either.
        ::emulator_server::BrowserVerdict::Forbid(_) => {
            Some(error(403, INVALID_REQUEST))
        }
    }
}

/// The `Origin` a page served from no address at all states (a sandboxed frame, a `file://`
/// document), which is never an origin of this authorization server
/// ([`cross_site_browser`]).
const NULL_ORIGIN: &str = "null";

/// The header a request states the origin the page it acts for is served from in, and the
/// header an answer states which origin may read it
/// ([`shared_with_the_stated_origin`]).
const ORIGIN_HEADER: &str = "origin";
/// See [`ORIGIN_HEADER`].
const ALLOW_ORIGIN_HEADER: &str = super::cors_preflight::ALLOW_ORIGIN_HEADER;

/// The header an answer states that a page may make this request WITH ITS CREDENTIALS in, and
/// the one value it carries: every grant of these endpoints is made with a credential, and a
/// browser hands a credentialed cross-origin answer to the page only when the answer says so
/// (Fetch, "CORS protocol"). Fixed text, with nothing of the request in it.
const ALLOW_CREDENTIALS_HEADER: &str = "access-control-allow-credentials";
/// See [`ALLOW_CREDENTIALS_HEADER`].
const ALLOW_CREDENTIALS: &str = "true";

/// The header an answer states which of the REQUEST's headers it was shaped by in, and the
/// header these endpoints name there: the answer states the request headers a page may send
/// ([`ALLOW_HEADERS_HEADER`]) as the request asked about them, so a cache holding one answer
/// may not serve it to a request that asked about others. Fixed text.
const VARY_HEADER: &str = "vary";
/// See [`VARY_HEADER`].
const VARIES_BY: &str = "Access-Control-Request-Headers";

/// The method a browser sends a CORS preflight with ([`cross_origin_preflight`]).
const PREFLIGHT_METHOD: &str = "OPTIONS";
/// The header a preflight states the method it asks about in (Fetch, "CORS-preflight
/// request").
const REQUEST_METHOD_HEADER: &str = "access-control-request-method";
/// The header a preflight lists the request headers it intends to send in.
const REQUEST_HEADERS_HEADER: &str = "access-control-request-headers";
/// The status a preflight of one of these endpoints is answered with.
const PREFLIGHT_STATUS: u16 = 200;
/// The response header a preflight answer names the methods the page may use in.
const ALLOW_METHODS_HEADER: &str = "access-control-allow-methods";
/// The response header it names the request headers the page may send in, which carries the
/// list the preflight asked about as the preflight spelled it.
const ALLOW_HEADERS_HEADER: &str = "access-control-allow-headers";
/// The response header it says how long a browser may cache the answer in, and the value a
/// pool's authorization server states there, in seconds.
///
/// RECORDED behaviour: the preflight of these endpoints is cacheable for half an hour. Fixed
/// text, which no app client or pool configures.
const MAX_AGE_HEADER: &str = "access-control-max-age";
/// See [`MAX_AGE_HEADER`].
const PREFLIGHT_MAX_AGE_SECONDS: u32 = 1800;

/// The form fields a request carries, in the body every one of these endpoints takes its
/// request in (`application/x-www-form-urlencoded`, RFC 6749 §3.2 and RFC 7009 §2.1).
///
/// A body this emulator cannot read as a form carries no field, which each endpoint then
/// refuses for the field it required.
fn fields_of(req: &RtRequest) -> Vec<(String, String)> {
    parsed_form(req.body().bytes().unwrap_or_default())
}

/// `encoded` read as `application/x-www-form-urlencoded`, in the order it states its fields.
///
/// The ONE reader of that encoding in this plane: a request body here
/// ([`fields_of`]) and a QUERY the browser-facing pages of the same authorization server take
/// their request in ([`super::hosted_ui`], RFC 6749 §3.1) are the same encoding, so one reader
/// serves both and neither reads a field the other would not.
pub(super) fn parsed_form(encoded: &[u8]) -> Vec<(String, String)> {
    ::url::form_urlencoded::parse(encoded)
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect()
}

/// The value of the field `name`, where the request states a non-empty one.
///
/// `pub(super)` for the reason [`parsed_form`] is: the browser-facing pages of the same
/// authorization server read their parameters with it too.
pub(super) fn field<'f>(fields: &'f [(String, String)], name: &str) -> Option<&'f str> {
    stated_field(fields, name).filter(|value| !value.is_empty())
}

/// The value of the field `name` AS STATED, empty or not: a field a request carried empty is a
/// field it carried, which is what tells a SUBMITTED sign-in form from a visited page
/// ([`super::hosted_ui`]).
pub(super) fn stated_field<'f>(fields: &'f [(String, String)], name: &str) -> Option<&'f str> {
    fields
        .iter()
        .find(|(stated, _)| stated == name)
        .map(|(_, value)| value.as_str())
}

/// The credential `req` presents in the `Authorization` header under `scheme`, where it
/// presents one.
fn presented_credential(req: &RtRequest, scheme: AuthScheme) -> Option<String> {
    let header = req.headers().get(AUTHORIZATION_HEADER)?.trim();
    let (stated, credential) = header.split_once(' ')?;
    stated
        .eq_ignore_ascii_case(scheme.presented())
        .then(|| credential.trim().to_string())
        .filter(|credential| !credential.is_empty())
}

/// The app client a request authenticates as: its id and the secret it presents, if any.
///
/// Both of the methods the pool's discovery document advertises are read, the header first:
/// `client_secret_basic` carries the pair as HTTP Basic credentials (RFC 6749 §2.3.1) and
/// `client_secret_post` carries them as form fields. A request that names no app client at all
/// is `None`.
fn authenticated_client(req: &RtRequest, fields: &[(String, String)]) -> Option<ClientCredential> {
    if let Some(encoded) = presented_credential(req, AuthScheme::Basic) {
        if let Some(pair) = basic_credentials(&encoded) {
            return Some(pair);
        }
    }
    Some(ClientCredential {
        client_id: field(fields, CLIENT_ID_FIELD)?.to_string(),
        client_secret: field(fields, CLIENT_SECRET_FIELD).map(ToString::to_string),
    })
}

/// The app client id and secret HTTP Basic credentials carry: `base64(client_id ":"
/// client_secret)` (RFC 6749 §2.3.1). `None` for a value that is not that encoding of a pair.
fn basic_credentials(encoded: &str) -> Option<ClientCredential> {
    use ::base64::Engine as _;
    let decoded = ::base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let decoded = String::from_utf8(decoded).ok()?;
    let (client_id, client_secret) = decoded.split_once(':')?;
    (!client_id.is_empty()).then(|| ClientCredential {
        client_id: client_id.to_string(),
        client_secret: (!client_secret.is_empty()).then(|| client_secret.to_string()),
    })
}

/// The app client a request authenticates as.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClientCredential {
    client_id: String,
    client_secret: Option<String>,
}

/// The token endpoint's answer to `req`.
///
/// The app client is authenticated FIRST, because every grant below is one an app client of
/// this pool makes: a request naming none, or one whose secret the stored client does not
/// accept, is refused before the grant is looked at, so a refusal says nothing about which
/// grants exist.
fn token(
    state: &mut State,
    user_pool_id: &str,
    req: &RtRequest,
    fields: &[(String, String)],
    credentials: &::emulator_server::CredentialStore,
    now: ::std::time::SystemTime,
) -> RtResponse {
    let Some(credential) = authenticated_client(req, fields) else {
        return error(400, INVALID_REQUEST);
    };
    // A client that identifies itself with an HTTPS URL as its client id presents a client ID
    // METADATA DOCUMENT URL here, which this pool RECEIVES for every CIMD policy of its own
    // holding a pattern the URL matches
    // ([`crate::state::UserPool::receive_client_metadata_url`], which records the URL and
    // nothing else and ignores every value that is no such URL — every app client id among
    // them). What a pool received is what `ListClientMetadataURLs` reports; whether the
    // request is then served is decided below, by the app client it names, exactly as before.
    state.receive_client_metadata_url(user_pool_id, &credential.client_id);
    // Whether the pool holds the app client the request names at all, and whether that
    // client accepts the secret it presented: a request naming none of this pool's app
    // clients is refused the code for a client this server does not know, and one naming a
    // client whose secret it does not accept is refused the authentication itself
    // ([`client_authentication_refused`]).
    let authenticated = state
        .pool(user_pool_id)
        .and_then(|pool| pool.clients.get(&credential.client_id))
        .map(|client| client.accepts_client_secret(credential.client_secret.as_deref()));
    match authenticated {
        None => return error(400, INVALID_CLIENT),
        Some(false) => return client_authentication_refused(Endpoint::Token),
        Some(true) => {}
    }
    let client_id = credential.client_id;
    let Some(grant) = field(fields, GRANT_TYPE_FIELD) else {
        return error(400, INVALID_REQUEST);
    };
    // What this exchange was made from, which the session the tokens it mints belong to is
    // reported as last active from ([`crate::state::SessionActivity`]).
    let activity = crate::state::SessionActivity::of(
        req.headers().get(crate::state::USER_AGENT_HEADER),
        req.headers().get(crate::state::FORWARDED_FOR_HEADER),
    );
    match grant {
        REFRESH_TOKEN_GRANT => refresh_grant(
            state,
            user_pool_id,
            &client_id,
            fields,
            credentials,
            now,
            &activity,
        ),
        CLIENT_CREDENTIALS_GRANT => {
            client_credentials_grant(state, user_pool_id, &client_id, fields, now)
        }
        // The code a pool's hosted sign-in pages handed this app client
        // ([`crate::service::hosted_ui`]), exchanged for the tokens of the sign-in that
        // authorized it.
        AUTHORIZATION_CODE_GRANT => authorization_code_grant(
            state,
            user_pool_id,
            &client_id,
            fields,
            credentials,
            now,
            &activity,
        ),
        _ => error(400, UNSUPPORTED_GRANT_TYPE),
    }
}

/// The `authorization_code` grant: the tokens of the sign-in the presented code authorizes.
///
/// "The authorization code grant ... exchanges an authorization code for user pool tokens"
/// (Amazon Cognito Developer Guide, "Token endpoint"), and what the code authorizes is what
/// the hosted sign-in pages recorded with it
/// ([`crate::state::AuthorizationCode`]): one app client, one callback, one user and one set
/// of scopes. Every reading is RFC 6749 §4.1.3's, and each one that fails is the
/// `invalid_grant` of §5.2, since none of them authorizes the request:
///
/// * a value this authorization server issued no code for, one it has already redeemed — "the
///   client MUST NOT use the authorization code more than once" (§4.1.2), which is why the
///   redemption REMOVES it — and one the clock has expired;
/// * a code issued to ANOTHER app client of the same pool, which this request is not;
/// * a `redirect_uri` other than the one the code was issued for, which §4.1.3 requires to be
///   "identical";
/// * a proof key the code is bound to and the request does not satisfy (RFC 7636 §4.6).
fn authorization_code_grant(
    state: &mut State,
    user_pool_id: &str,
    client_id: &str,
    fields: &[(String, String)],
    credentials: &::emulator_server::CredentialStore,
    now: ::std::time::SystemTime,
    activity: &crate::state::SessionActivity,
) -> RtResponse {
    let Some(code) = field(fields, CODE_FIELD) else {
        return error(400, INVALID_REQUEST);
    };
    let serves_grant = state
        .pool(user_pool_id)
        .and_then(|pool| pool.clients.get(client_id))
        .map(|client| {
            client.allowed_oauth_flows_user_pool_client
                && client
                    .allowed_oauth_flows
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .any(|flow| flow == CODE_FLOW)
        });
    if serves_grant != Some(true) {
        // The grant is not one this app client was configured for, which is the
        // "authorization grant type ... not authorized for this client" of RFC 6749 §5.2.
        return error(400, "unauthorized_client");
    }
    // Taken out of the store whatever the rest of the reading decides: the code has been
    // used, so it is redeemable no longer.
    let Some(granted) = state.redeem_authorization_code(code, now) else {
        return error(400, INVALID_GRANT);
    };
    if granted.user_pool_id != user_pool_id || granted.client_id != client_id {
        return error(400, INVALID_GRANT);
    }
    // "`redirect_uri` REQUIRED, if the `redirect_uri` parameter was included in the
    // authorization request ..., and their values MUST be identical" (RFC 6749 §4.1.3), so a
    // grant the authorization request named an address for is redeemable only by an exchange
    // that names the same one, and one it named none for — answered at the app client's own
    // default — owes nothing here. The two name the same address by the comparison this
    // service makes between a stated address and a registered one
    // ([`crate::state::redirect_uri_matches`]), so an exchange spelling the callback as the
    // authorization request spelled it is served whichever of the two forms that was.
    let states_redirect_uri = field(fields, REDIRECT_URI_FIELD);
    let names_the_granted_callback = states_redirect_uri
        .is_some_and(|stated| crate::state::redirect_uri_matches(&granted.redirect_uri, stated));
    if granted.redirect_uri_stated && !names_the_granted_callback {
        return error(400, INVALID_GRANT);
    }
    if states_redirect_uri.is_some() && !names_the_granted_callback {
        return error(400, INVALID_GRANT);
    }
    if !crate::state::proof_key_satisfied(&granted, field(fields, CODE_VERIFIER_FIELD)) {
        return error(400, INVALID_GRANT);
    }
    let Some(result) = state.issue_authorized_code_tokens(&granted, now, credentials, activity)
    else {
        return error(400, INVALID_GRANT);
    };
    let mut answered = ::serde_json::Map::new();
    if let Some(access_token) = result.access_token {
        answered.insert("access_token".to_string(), access_token.into());
    }
    if let Some(id_token) = result.id_token {
        answered.insert("id_token".to_string(), id_token.into());
    }
    if let Some(refresh_token) = result.refresh_token {
        answered.insert("refresh_token".to_string(), refresh_token.into());
    }
    answered.insert("token_type".to_string(), BEARER_TOKEN_TYPE.into());
    answered.insert("expires_in".to_string(), result.expires_in.into());
    answered_json(200, ::serde_json::Value::Object(answered))
}

/// The `refresh_token` grant: new ID and access tokens for the sign-in the presented refresh
/// token names, plus the refresh token that REPLACES it on an app client that rotates its
/// refresh tokens, and none on one that does not.
///
/// The token is resolved by the store's own shared reading of a refresh
/// ([`crate::state::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::resolve_refresh_token`]),
/// the one `InitiateAuth`'s refresh flow and `GetTokensFromRefreshToken` apply: a token this
/// service never issued, one issued for another app client, one revoked, one expired and one a
/// rotation has replaced are all `invalid_grant` here, since none of them authorizes the
/// request.
///
/// Whether the exchange ROTATES is the app client's own standing configuration —
/// `RefreshTokenRotationType` is "the configuration of your app client for refresh token
/// rotation" (this service's model), where rotation "issues a new refresh token and invalidates
/// the original refresh token after an optional grace period"
/// (`GetTokensFromRefreshToken` in this service's model) and `RetryGracePeriodSeconds` is how
/// long "the original refresh token that you're rotating out can remain valid ... [to] allow for
/// client-side retries" (`RefreshTokenRotationType` in this service's model). It is a property
/// of the client rather than of one operation, so this grant renews a rotating client's session
/// exactly as that operation does — RFC 6749 §6 has the authorization server issue the
/// replacement refresh token in this response, and the client "MUST discard the old refresh
/// token and replace it with the new refresh token" — while a client that does not rotate leaves
/// the submitted token in force and is answered no refresh token at all.
fn refresh_grant(
    state: &mut State,
    user_pool_id: &str,
    client_id: &str,
    fields: &[(String, String)],
    credentials: &::emulator_server::CredentialStore,
    now: ::std::time::SystemTime,
    activity: &crate::state::SessionActivity,
) -> RtResponse {
    let Some(refresh_token) = field(fields, REFRESH_TOKEN_FIELD) else {
        return described_error(400, INVALID_REQUEST, INVALID_REFRESH_TOKEN_DESCRIPTION);
    };
    let Ok(refreshed) = state.resolve_refresh_token(user_pool_id, client_id, refresh_token, now)
    else {
        return error(400, INVALID_GRANT);
    };
    let username = refreshed.username;
    // No pre-token-generation trigger is fired here: this seam is answered synchronously,
    // before the router's own request walk, so the tokens carry the claims the pool's stored
    // configuration states and nothing a function would have overridden.
    let overrides = crate::state::lambda_triggers::TokenOverrides::default();
    // The grace period the app client's rotation leaves the submitted token valid for, and
    // `None` for a client that does not rotate its refresh tokens at all
    // ([`crate::state::UserPoolClient::refresh_token_rotation_grace`]).
    let rotation_grace = state
        .pool(user_pool_id)
        .and_then(|pool| pool.clients.get(client_id))
        .and_then(crate::state::UserPoolClient::refresh_token_rotation_grace);
    let result = match rotation_grace {
        Some(grace) => {
            // The submitted token is rotated out BEFORE the new triple is minted: minting
            // sweeps and evicts token records, so a record marked after it could be a record
            // that is no longer there, leaving the rotated-out token still usable.
            let Some(invalid_from) = now.checked_add(grace) else {
                return error(500, "server_error");
            };
            // A refresh made with a token an earlier rotation ALREADY rotated out is the
            // client-side retry the grace period exists for: the token that earlier attempt
            // issued is one nobody holds, so the token this retry issues replaces it and it
            // is superseded here and now, leaving ONE refresh token of the sign-in in force.
            if let Some(lineage) = state
                .token(refresh_token)
                .filter(|record| record.rotated_out_at.is_some())
                .map(|record| record.origin.clone())
            {
                state.supersede_refresh_token_lineage(&lineage, refresh_token, now);
            }
            state.rotate_out_refresh_token(refresh_token, invalid_from);
            state.issue_rotated_tokens(
                user_pool_id,
                client_id,
                &username,
                now,
                refresh_token,
                credentials,
                &overrides,
                activity,
            )
        }
        None => state.refresh_tokens(
            user_pool_id,
            client_id,
            &username,
            now,
            refresh_token,
            &overrides,
            activity,
        ),
    };
    let Some(result) = result else {
        return error(400, INVALID_GRANT);
    };
    let mut answered = ::serde_json::Map::new();
    if let Some(access_token) = result.access_token {
        answered.insert("access_token".to_string(), access_token.into());
    }
    if let Some(id_token) = result.id_token {
        answered.insert("id_token".to_string(), id_token.into());
    }
    // The replacement a rotation issued, which the client holds from here; a client that does
    // not rotate is answered none, since the token it already holds stays in force.
    if let Some(refresh_token) = result.refresh_token {
        answered.insert("refresh_token".to_string(), refresh_token.into());
    }
    answered.insert("token_type".to_string(), BEARER_TOKEN_TYPE.into());
    answered.insert("expires_in".to_string(), result.expires_in.into());
    answered_json(200, ::serde_json::Value::Object(answered))
}

/// The `client_credentials` grant: the machine-to-machine access token of the app client
/// itself.
///
/// "`client_credentials` Issue the access token from the /oauth2/token endpoint directly to a
/// non-person user" (`CreateUserPoolClient.AllowedOAuthFlows`), so an app client whose stored
/// flows do not carry it does not serve this grant. The scopes are the ones the request asks
/// for, each of which the client has to have been permitted — "the ... scopes that you want to
/// permit your app client to authorize access with" (`AllowedOAuthScopes`) — and the client's
/// own permitted scopes where the request asks for none.
///
/// The granted scopes travel in the access token's own `scope` claim and NOT in the response
/// body, which carries the access token, its type and its lifetime and nothing else.
fn client_credentials_grant(
    state: &mut State,
    user_pool_id: &str,
    client_id: &str,
    fields: &[(String, String)],
    now: ::std::time::SystemTime,
) -> RtResponse {
    let Some(client) = state
        .pool(user_pool_id)
        .and_then(|pool| pool.clients.get(client_id))
    else {
        return error(400, INVALID_CLIENT);
    };
    let serves_grant = client
        .allowed_oauth_flows
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|flow| flow == CLIENT_CREDENTIALS_FLOW);
    if !serves_grant {
        // The grant is not one this app client's stored configuration authorizes, which is
        // the `invalid_grant` of RFC 6749 §5.2 here: Amazon Cognito's token endpoint reserves
        // `unauthorized_client` for the flows that answer a USER's sign-in — "the client isn't
        // allowed for code grant flow or for refreshing tokens" (Amazon Cognito Developer
        // Guide, "Token endpoint") — and reports a machine-to-machine grant it cannot issue
        // as the grant it does not have.
        return error(400, INVALID_GRANT);
    }
    let granted = client.allowed_oauth_scopes.clone().unwrap_or_default();
    let requested: Vec<String> = field(fields, SCOPE_FIELD)
        .unwrap_or_default()
        .split(SCOPE_SEPARATOR)
        .filter(|scope| !scope.is_empty())
        .map(ToString::to_string)
        .collect();
    // The grant is issued for the scopes the request asks for, in the order it asked for
    // them, and EVERY one of them has to be a scope this app client may authorize: the
    // client's permitted scopes are "the ... scopes that you want to permit your app client to
    // authorize access with" (`AllowedOAuthScopes`), so one outside them is a scope this
    // client was never permitted and the whole request is refused rather than quietly
    // narrowed to the rest — the same reading `GetClientToken` applies to the same grant
    // through the modelled plane. A request that asks for no scope at all is granted the
    // client's own permitted scopes.
    let scopes: Vec<String> = if requested.is_empty() {
        granted
    } else {
        if requested
            .iter()
            .any(|scope| !granted.iter().any(|permitted| permitted == scope))
        {
            return error(400, INVALID_GRANT);
        }
        requested
    };
    // No pre-token-generation trigger is fired here: this seam is answered synchronously,
    // before the router's own request walk, so the token carries the claims the pool's stored
    // configuration states and nothing a function would have overridden. `GetClientToken`
    // serves the same grant through the modelled plane, where the invocation can be awaited.
    let overrides = crate::state::lambda_triggers::TokenOverrides::default();
    let Some(result) = state.issue_client_token(user_pool_id, client_id, &scopes, now, &overrides)
    else {
        return error(400, INVALID_GRANT);
    };
    let mut answered = ::serde_json::Map::new();
    if let Some(access_token) = result.access_token {
        answered.insert("access_token".to_string(), access_token.into());
    }
    answered.insert("token_type".to_string(), BEARER_TOKEN_TYPE.into());
    answered.insert("expires_in".to_string(), result.expires_in.into());
    answered_json(200, ::serde_json::Value::Object(answered))
}

/// The user-info endpoint's answer: the claims of the user whose access token the request
/// presents.
///
/// "The UserInfo Endpoint is an OAuth 2.0 Protected Resource ... Access Tokens ... SHOULD be
/// sent using the Authorization Request Header Field" (OpenID Connect Core §5.3), so the
/// credential is the bearer access token, and a request presenting none or presenting one this
/// pool does not accept is refused `invalid_token` (RFC 6750 §3.1).
///
/// The claims are the STORED user's: the subject the pool minted for it, its user name, and
/// each attribute the app client that token was issued for may read — the same bound `GetUser`
/// applies to the same user ([`crate::state::UserPoolClient::reads_attribute`]).
///
/// WHICH access tokens read them is the OpenID Connect reading of this endpoint
/// ([`crate::state::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::openid_claims_user`]):
/// a token issued under the `openid` scope, which is what a hosted grant of this
/// authorization server asks for, and a token of a sign-in made through this API.
///
/// A pure READ: the token is resolved against the clock and nothing is written.
fn user_info(
    state: &State,
    user_pool_id: &str,
    presented: Option<&str>,
    now: ::std::time::SystemTime,
) -> RtResponse {
    let realm = protected_realm(state, user_pool_id);
    let Some(access_token) = presented else {
        return refused_bearer_credential(realm.as_deref(), None, false);
    };
    let Some((pool, user)) = state.openid_claims_user(access_token, now) else {
        return refused_access_token(state, user_pool_id, access_token);
    };
    // The token has to be one of THIS pool's: a token of another pool of the same emulator
    // authorizes nothing on this domain.
    if pool.id != user_pool_id {
        return refused_access_token(state, user_pool_id, access_token);
    }
    let client = state
        .token(access_token)
        .and_then(|record| pool.clients.get(&record.client_id));
    let mut claims = ::serde_json::Map::new();
    claims.insert("sub".to_string(), user.sub.clone().into());
    for attribute in user.attribute_list() {
        if attribute.name == "sub" {
            continue;
        }
        if client.is_none_or(|client| client.reads_attribute(&attribute.name)) {
            if let Some(value) = attribute.value.clone() {
                claims.insert(attribute.name.clone(), value.into());
            }
        }
    }
    // "username": the claim Amazon Cognito's user-info document names the user by, beside the
    // subject every OpenID Connect claim set carries.
    claims.insert("username".to_string(), user.username.clone().into());
    answered_json(200, ::serde_json::Value::Object(claims))
}

/// Which of this endpoint's requirements the presented bearer credential failed, as the
/// refusal that says so: the `invalid_request` of a request presenting NONE (OpenID Connect
/// Core §5.3.1 and RFC 6750 §2.1 require the credential), the `invalid_token` of RFC 6750
/// §3.1 for a value that is not a token of this authorization server's FORM — every token a
/// pool issues travels in compact JWS serialization — and, where `without_the_scope` says the
/// token this pool issued carries none of the scopes claims are read under (OpenID Connect
/// Core §5.3), the `invalid_token` that names that scope.
///
/// Anything else — a token this server never issued, one it has revoked, one the clock has
/// expired, one of another pool — is refused as the token that does not authorize the request,
/// with no further description: which of those it is says something about the state of this
/// emulator that the holder of a token it does not accept is not told.
///
/// Every one of them carries the `WWW-Authenticate` challenge of the scheme this endpoint
/// authenticates its caller under, naming `realm` and the error class ([`bearer_refusal`]).
fn refused_bearer_credential(
    realm: Option<&str>,
    presented: Option<&str>,
    without_the_scope: bool,
) -> RtResponse {
    let Some(presented) = presented else {
        return bearer_refusal(
            400,
            INVALID_REQUEST,
            Some(AUTHORIZATION_HEADER_MISSING_DESCRIPTION),
            realm,
        );
    };
    if ::service_common::jwt::read(presented).is_err() {
        return bearer_refusal(401, INVALID_TOKEN, Some(ACCESS_TOKEN_FORM_DESCRIPTION), realm);
    }
    if without_the_scope {
        return bearer_refusal(
            401,
            INVALID_TOKEN,
            Some(ACCESS_TOKEN_WITHOUT_OPENID_DESCRIPTION),
            realm,
        );
    }
    bearer_refusal(401, INVALID_TOKEN, None, realm)
}

/// The refusal an access token the user-info endpoint does not read claims for earns, read
/// against the pool this request resolved: the classification above, with the token's own
/// stored scopes deciding the `openid` case.
fn refused_access_token(state: &State, user_pool_id: &str, presented: &str) -> RtResponse {
    let without_the_scope = state.token(presented).is_some_and(|record| {
        record.is_access_token()
            && !record.scopes.iter().any(|scope| {
                scope == crate::state::OPENID_SCOPE || scope == crate::state::USER_ADMIN_SCOPE
            })
    });
    refused_bearer_credential(
        protected_realm(state, user_pool_id).as_deref(),
        Some(presented),
        without_the_scope,
    )
}

/// The REALM a refusal of the user-info endpoint names: the issuer of the pool whose
/// authorization server refused the request ([`crate::state::UserPool::issuer`]), which is
/// the name of the protection space a client re-authenticates against — the URL it reads this
/// pool's discovery document and key set under, and the `iss` of every token that pool
/// accepts here. `None` only where the request resolved no pool of this emulator, which names
/// no protection space to state.
fn protected_realm(state: &State, user_pool_id: &str) -> Option<String> {
    Some(state.pool(user_pool_id)?.issuer())
}

/// One refusal of the user-info endpoint: the code, the `error_description` that says which
/// requirement the credential failed where the endpoint states one, and the
/// `WWW-Authenticate` challenge that names the scheme, the protection space and the error
/// (RFC 6750 §3) — the header an OAuth client or API gateway reads to learn which realm
/// refused it and whether refreshing the credential is what recovers.
fn bearer_refusal(
    status: u16,
    code: &str,
    description: Option<&str>,
    realm: Option<&str>,
) -> RtResponse {
    let mut response = match description {
        Some(description) => described_error(status, code, description),
        None => answered_json(status, ::serde_json::json!({ "error": code })),
    };
    set_header(
        &mut response,
        AUTHENTICATE_HEADER,
        &bearer_challenge(realm, code),
    );
    response
}

/// The `WWW-Authenticate` challenge that refusal carries: the scheme the credential is
/// presented under, the realm it was refused in and the error class of the refusal.
///
/// RECORDED behaviour: a pool's user-info endpoint words it `Bearer realm=<issuer>,
/// error=<ERROR>` — the scheme, the `realm=` and `, error=` of RFC 6750 §3 unquoted, and the
/// error class spelled in upper case. The realm is the refusing pool's issuer
/// ([`protected_realm`]); the error is the `error` code of the body beside it, which is the
/// one classification of the refusal, so the header and the document cannot disagree. A
/// request that resolved no pool names no realm, and the challenge states the scheme and the
/// error alone.
fn bearer_challenge(realm: Option<&str>, code: &str) -> String {
    let scheme = AuthScheme::Bearer.stated();
    let error = code.to_ascii_uppercase();
    match realm {
        Some(realm) => format!("{scheme} realm={realm}, error={error}"),
        None => format!("{scheme} error={error}"),
    }
}

/// The revocation endpoint's answer: the sign-in the presented refresh token belongs to is
/// revoked, which is the revocation `RevokeToken` performs.
///
/// "The authorization server responds with HTTP status code 200 if the token has been revoked
/// successfully or if the client submitted an invalid token" (RFC 7009 §2.2), so a value this
/// authorization server issued NO token for is served and revokes nothing. A value it DID
/// issue a token for, to another app client than the one the request authenticated as, is a
/// token this caller may not act on at all: the app-client credential is refused
/// `invalid_client` with the `401` of RFC 6749 §5.2 (RFC 7009 §2.2.1 defers to it) and nothing
/// is revoked, the same reading the modelled `RevokeToken` applies to the same request. An app
/// client whose token revocation is off revokes no token at all, which is the
/// `unsupported_token_type` of RFC 7009 §2.2.1.
fn revoke(
    state: &mut State,
    user_pool_id: &str,
    req: &RtRequest,
    fields: &[(String, String)],
) -> RtResponse {
    let Some(credential) = authenticated_client(req, fields) else {
        return error(400, INVALID_REQUEST);
    };
    let client = state
        .pool(user_pool_id)
        .and_then(|pool| pool.clients.get(&credential.client_id));
    let Some(client) = client else {
        return error(400, INVALID_CLIENT);
    };
    if !client.accepts_client_secret(credential.client_secret.as_deref()) {
        return client_authentication_refused(Endpoint::Revoke);
    }
    if !client.enable_token_revocation {
        return error(400, UNSUPPORTED_TOKEN_TYPE);
    }
    let Some(token) = field(fields, TOKEN_FIELD) else {
        return error(400, INVALID_REQUEST);
    };
    // WHOSE the presented token is decides whether this caller may act on it at all. A token
    // this service DID issue, for an app client other than the one the request authenticated
    // as, is not a token this request revokes: the client presenting it did not authenticate as
    // the client the token belongs to, so the app-client credential is what is refused — the
    // `invalid_client` of RFC 6749 §5.2, which RFC 7009 §2.2.1 defers to, with the `401` §5.2
    // gives a client whose authentication failed, exactly as the modelled `RevokeToken` refuses
    // the same request `UnauthorizedException`. Nothing is revoked by it: otherwise any app
    // client of the pool could end another's sign-ins.
    let presented = state.token(token).map(|record| {
        (
            record.user_pool_id == user_pool_id && record.client_id == credential.client_id,
            record.origin.clone(),
        )
    });
    let revoked = match presented {
        Some((false, _)) => return error(401, INVALID_CLIENT),
        // The token the request names is one this app client holds: the sign-in it belongs to
        // is what the revocation ends.
        Some((true, origin)) => Some(origin),
        // "The authorization server responds with HTTP status code 200 ... if the client
        // submitted an invalid token" (RFC 7009 §2.2): a value this emulator issued no token
        // for is served and revokes nothing.
        None => None,
    };
    if let Some(origin) = revoked {
        state.revoke_token_lineage(user_pool_id, &origin);
    }
    // A served revocation carries no body at all.
    let mut response = RtResponse::new(
        StatusCode::try_from(200).unwrap_or_else(|_| server_fault_status()),
        SdkBody::empty(),
    );
    set_header(&mut response, "content-length", "0");
    response
}

/// The refusal a request whose app client AUTHENTICATION the pool does not accept earns at
/// the token and revocation endpoints: the client named one of this pool's app clients but
/// presented a secret that client does not accept, or presented none where it requires one.
///
/// RECORDED behaviour: the code is the `invalid_client` of RFC 6749 §5.2, and the STATUS and
/// the `error_description` are the ones the endpoint that refused it answers — the token
/// endpoint answers `400` with [`INVALID_CLIENT_SECRET_DESCRIPTION`], which names WHICH half
/// of the credential was not accepted, and the revocation endpoint answers the `401` §5.2
/// gives a client whose authentication failed (RFC 7009 §2.2.1 defers to it) with
/// [`INVALID_CLIENT_CREDENTIALS_DESCRIPTION`], which names the pair without saying which half
/// it was. Both are per ENDPOINT rather than per request, so neither turns on how the
/// credential was presented.
fn client_authentication_refused(endpoint: Endpoint) -> RtResponse {
    let (status, description) = match endpoint {
        Endpoint::Revoke => (401, INVALID_CLIENT_CREDENTIALS_DESCRIPTION),
        Endpoint::Token | Endpoint::UserInfo => (400, INVALID_CLIENT_SECRET_DESCRIPTION),
    };
    described_error(status, INVALID_CLIENT, description)
}

/// One JSON answer of these endpoints.
fn answered_json(status: u16, document: ::serde_json::Value) -> RtResponse {
    let status = StatusCode::try_from(status).unwrap_or_else(|_| server_fault_status());
    let mut response = RtResponse::new(status, SdkBody::from(document.to_string()));
    set_header(&mut response, "content-type", JSON_MEDIA_TYPE);
    response
}

/// The `error_description` a refused app-client authentication carries at the REVOCATION
/// endpoint ([`client_authentication_refused`]): fixed text that reports the credential pair
/// the request failed on without saying which half of it was wrong, and quotes nothing of the
/// request.
const INVALID_CLIENT_CREDENTIALS_DESCRIPTION: &str = "Invalid client credentials in request";

/// The `error_description` the TOKEN endpoint carries for the same refusal: fixed text naming
/// the half of the credential that was not accepted.
const INVALID_CLIENT_SECRET_DESCRIPTION: &str = "invalid_client_secret";

/// The `error_description` the TOKEN endpoint carries for a `refresh_token` grant that states
/// no refresh token to exchange: fixed text naming the token the grant was made without,
/// beside the `invalid_request` of RFC 6749 §5.2.
const INVALID_REFRESH_TOKEN_DESCRIPTION: &str = "invalid_refresh_token";

/// The `error_description` the USER-INFO endpoint carries for a request that presents no
/// bearer credential at all: fixed text naming the header the request has to carry (OpenID
/// Connect Core §5.3.1, RFC 6750 §2.1).
const AUTHORIZATION_HEADER_MISSING_DESCRIPTION: &str =
    "Authorization header required, but missing from request";

/// The `error_description` that endpoint carries for a credential that is not an access token
/// of this authorization server's FORM at all — a value that is no compact JWS
/// (`::service_common::jwt::read`), which is the serialization every token a pool issues
/// travels in.
const ACCESS_TOKEN_FORM_DESCRIPTION: &str = "Access token format is not valid";

/// The `error_description` that endpoint carries for an access token of this pool that was
/// issued without the scope the user-info endpoint reads claims under: "the UserInfo Endpoint
/// ... Access Tokens" are the ones issued for the `openid` scope (OpenID Connect Core §5.3).
const ACCESS_TOKEN_WITHOUT_OPENID_DESCRIPTION: &str =
    "Access token does not contain the 'openid' scope";

/// One refusal of these endpoints carrying the `error_description` that says WHICH part of
/// the request was not accepted beside the code (RFC 6749 §5.2).
fn described_error(status: u16, code: &str, description: &str) -> RtResponse {
    answered_json(
        status,
        ::serde_json::json!({ "error": code, "error_description": description }),
    )
}

/// One refusal of these endpoints: the `error` code alone, which is what a client branches
/// on (RFC 6749 §5.2). A refusal of the BEARER credential the user-info endpoint
/// authenticates its caller by carries the challenge of that scheme beside it
/// ([`bearer_refusal`]).
fn error(status: u16, code: &str) -> RtResponse {
    answered_json(status, ::serde_json::json!({ "error": code }))
}

/// The status a response whose own status could not be built carries, which the fixed statuses
/// above cannot actually provoke.
fn server_fault_status() -> StatusCode {
    StatusCode::try_from(500).expect("500 is a status")
}

/// Set one response header, dropping a value the wire cannot carry rather than turning an
/// answered request into a transport failure.
///
/// `pub(super)` so the browser-facing pages of the same authorization server
/// ([`super::hosted_ui`]) set their `Location`, their media type and their session cookie the
/// same way.
pub(super) fn set_header(response: &mut RtResponse, name: &'static str, value: &str) {
    if let Err(refused) = response.headers_mut().try_insert(name, value.to_string()) {
        ::tracing::info!(
            header = name,
            error = %refused,
            "this header cannot be sent on the wire and is left off the OAuth2 answer"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of [`only_the_published_paths_name_an_endpoint_of_an_authorization_server`]:
    /// the case, the path, and the domain and endpoint it addresses.
    type AddressRow<'r> = (&'r str, &'r str, Option<(Option<&'r str>, Endpoint)>);

    /// Which paths address an endpoint of a pool's authorization server: the rows differ along
    /// the shape of the path and the endpoint its last segment names.
    #[test]
    fn only_the_published_paths_name_an_endpoint_of_an_authorization_server() {
        let rows: [AddressRow<'_>; 14] = [
            (
                "the token endpoint, at the path the discovery document names",
                "/oauth2/token",
                Some((None, Endpoint::Token)),
            ),
            (
                "the user-info endpoint at its own path",
                "/oauth2/userInfo",
                Some((None, Endpoint::UserInfo)),
            ),
            (
                "the revocation endpoint at its own path",
                "/oauth2/revoke",
                Some((None, Endpoint::Revoke)),
            ),
            (
                "an absolute URI of the token endpoint's own path",
                "https://127.0.0.1:9297/oauth2/token",
                Some((None, Endpoint::Token)),
            ),
            (
                "the token endpoint under a domain",
                "/auth-example/oauth2/token",
                Some((Some("auth-example"), Endpoint::Token)),
            ),
            (
                "the user-info endpoint under a domain",
                "/auth-example/oauth2/userInfo",
                Some((Some("auth-example"), Endpoint::UserInfo)),
            ),
            (
                "the revocation endpoint under a domain",
                "/auth-example/oauth2/revoke",
                Some((Some("auth-example"), Endpoint::Revoke)),
            ),
            (
                "an absolute URI of the token endpoint under a domain",
                "https://127.0.0.1:9297/auth-example/oauth2/token",
                Some((Some("auth-example"), Endpoint::Token)),
            ),
            (
                "the token endpoint with a query",
                "/auth-example/oauth2/token?x=1",
                Some((Some("auth-example"), Endpoint::Token)),
            ),
            ("another segment in place of oauth2", "/d/oauth/token", None),
            (
                "an endpoint this server does not serve",
                "/auth-example/oauth2/authorize",
                None,
            ),
            (
                "a segment after the endpoint",
                "/oauth2/token/extra",
                None,
            ),
            (
                "a segment after the endpoint under a domain",
                "/auth-example/oauth2/token/extra",
                None,
            ),
            (
                "a pool's key-set document",
                "/us-east-1_abc123def/.well-known/jwks.json",
                None,
            ),
        ];
        for (case, path, expected) in rows {
            let resolved = addressed(request_path(path));
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }

    /// One row of [`each_endpoint_answers_the_methods_its_request_is_made_with`]: the case,
    /// the endpoint, the method and whether it answers it.
    type MethodRow<'r> = (&'r str, Endpoint, &'r str, bool);

    /// Which method each endpoint answers: the form-encoded grants are posted, and the
    /// user-info endpoint takes either of the two OpenID Connect names for it.
    #[test]
    fn each_endpoint_answers_the_methods_its_request_is_made_with() {
        let rows: [MethodRow<'_>; 6] = [
            ("a posted token request", Endpoint::Token, "POST", true),
            ("a token request made with GET", Endpoint::Token, "GET", false),
            ("a posted revocation", Endpoint::Revoke, "POST", true),
            ("a fetched user-info document", Endpoint::UserInfo, "GET", true),
            ("a posted user-info request", Endpoint::UserInfo, "POST", true),
            (
                "a user-info request made with DELETE",
                Endpoint::UserInfo,
                "DELETE",
                false,
            ),
        ];
        for (case, endpoint, method, expected) in rows {
            let answers = endpoint.answers(method);
            assert_eq!(
                answers, expected,
                "case {case:?}: expected the endpoint to answer {method}: {expected}, got \
                 {answers}"
            );
        }
    }

    /// One row of [`an_app_client_is_authenticated_from_the_header_or_from_the_form`]: the
    /// case, the `Authorization` header it carries, its form fields, and the app client it
    /// authenticates as.
    type CredentialRow<'r> = (
        &'r str,
        Option<String>,
        &'r [(&'r str, &'r str)],
        Option<(&'r str, Option<&'r str>)>,
    );

    /// The two methods a request authenticates its app client with, and the values that
    /// authenticate none.
    #[test]
    fn an_app_client_is_authenticated_from_the_header_or_from_the_form() {
        use ::base64::Engine as _;
        let encoded = ::base64::engine::general_purpose::STANDARD.encode("client-1:secret-1");
        let rows: [CredentialRow<'_>; 6] = [
            (
                "basic credentials carrying a pair",
                Some(format!("Basic {encoded}")),
                &[],
                Some(("client-1", Some("secret-1"))),
            ),
            (
                "form fields carrying a pair",
                None,
                &[("client_id", "client-2"), ("client_secret", "secret-2")],
                Some(("client-2", Some("secret-2"))),
            ),
            (
                "a public client naming no secret",
                None,
                &[("client_id", "client-3")],
                Some(("client-3", None)),
            ),
            (
                "basic credentials the header spells in another case",
                Some(format!("basic {encoded}")),
                &[],
                Some(("client-1", Some("secret-1"))),
            ),
            (
                "a header that is no base64 pair, with the form naming the client",
                Some("Basic not-base64!!".to_string()),
                &[("client_id", "client-4")],
                Some(("client-4", None)),
            ),
            ("a request naming no app client", None, &[], None),
        ];
        for (case, header, form, expected) in rows {
            let mut req = RtRequest::new(SdkBody::empty());
            req.set_method("POST").expect("a valid method");
            req.set_uri("/d/oauth2/token").expect("a valid URI");
            if let Some(header) = header {
                req.headers_mut()
                    .append(AUTHORIZATION_HEADER.to_string(), header);
            }
            let fields: Vec<(String, String)> = form
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect();
            let resolved = authenticated_client(&req, &fields);
            let expected = expected.map(|(client_id, secret)| ClientCredential {
                client_id: client_id.to_string(),
                client_secret: secret.map(ToString::to_string),
            });
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }
}
