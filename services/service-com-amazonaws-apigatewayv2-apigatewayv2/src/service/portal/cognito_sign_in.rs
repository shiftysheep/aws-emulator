// SPDX-License-Identifier: CC0-1.0

//! The SIGN-IN GATE in front of a published portal whose `Authorization` is a
//! `CognitoConfig`: the authorization-code flow a visitor without a session is started on,
//! the session a completed flow establishes, and the admission a later visit is served by.
//!
//! "Provide no authorization for your portal. This makes your portal publicly accesible on
//! the web" is what the OTHER alternative means (`Authorization$None`,
//! `smithy_query(query="shape", shape="Authorization")`), so a portal configured with a
//! user pool is not publicly readable: the pool "hosts managed login, an authorization
//! server and web server for authentication in your application"
//! (`CreateUserPoolDomain` in the user pools model), and the portal's site is served to a
//! visitor that authorization server has authenticated and to nobody else.
//!
//! What one visit to such a portal's site meets, in this order:
//!
//! 1. the visit carries the GRANT the authorization server sent the visitor back with (the
//!    `code` of RFC 6749 §4.1.2, at the `redirect_uri` the flow was started with, which is
//!    the portal's own URL): the grant is exchanged at the pool that issued it and, when it
//!    authorizes this portal's app client, the visitor is admitted — a session is recorded
//!    on the portal and the browser is sent to the portal's own URL carrying it. A grant
//!    that authorizes nothing, and an `error` the authorization server sent back instead of
//!    one (RFC 6749 §4.1.2.1), admit nobody;
//! 2. the visit carries a live session of THIS portal ([`crate::state::PortalSession`]):
//!    the page is served;
//! 3. anything else is an anonymous visit, which is answered with the redirect that STARTS
//!    the flow: `302` to the pool's hosted authorization endpoint on the domain the portal
//!    is configured with, carrying the app client the portal names, `response_type=code`,
//!    the portal's own URL as the `redirect_uri` the grant comes back to, and a `state`
//!    carrying that same URL.
//!
//! The pool is read in THIS process: the authorization server that issued the grant lives
//! in the user pools service on this same engine, so the exchange is made there rather than
//! over a connection — the same seam the HTTP data plane's JWT gate reads a pool through
//! (`crate::service::invoke::token_issuer`).
//!
//! LOCK ORDER: this plane holds THIS service's own store lock (taken by
//! `crate::service::portal::serve`) and takes the user pool's inside it. That order is safe
//! because the dependency is one-way: nothing in the user pools service reads this service's
//! state, so no path takes the two in the other order. The sibling JWT gate takes the user
//! pool's lock as the innermost one as well.
//!
//! Nothing a visitor presents is logged: the grant and the session id are both credentials.

use std::time::SystemTime;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;

use ::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as user_pools;

use crate::service::data_plane::{forbidden, query_parameters, UNPLACEABLE_STATUS};
use crate::state::{Portal, PortalSession, PORTAL_SESSION_LIFETIME};

/// The cookie an admitted visitor carries its portal session by.
///
/// A CHOSEN name — nothing AWS publishes states the one a developer portal uses — carried
/// with the protections a credential cookie travels with: `HttpOnly` keeps it out of reach
/// of script, `Secure` keeps it off a plaintext hop, and `SameSite=Lax` keeps a cross-site
/// request from carrying it.
const SESSION_COOKIE: &str = "apigw-portal-session";

/// The path of the pool's hosted authorization endpoint the portal sends a visitor to, on
/// the domain `CognitoConfig$UserPoolDomain` names.
const AUTHORIZE_PATH: &str = "/authorize";

/// The parameters the portal starts the flow with, and reads the answer to it by: the
/// authorization-code grant's own (RFC 6749 §4.1.1, §4.1.2).
const CLIENT_ID_PARAMETER: &str = "client_id";
const REDIRECT_URI_PARAMETER: &str = "redirect_uri";
const RESPONSE_TYPE_PARAMETER: &str = "response_type";
const STATE_PARAMETER: &str = "state";
const CODE_PARAMETER: &str = "code";
const ERROR_PARAMETER: &str = "error";

/// The `response_type` of the authorization-code flow (RFC 6749 §4.1.1), which is the flow
/// a portal's app client is configured for.
const CODE_RESPONSE_TYPE: &str = "code";

/// The ARN namespace a user pool is named in, and the type its resource field carries: what
/// `CognitoConfig$UserPoolArn` has to be an ARN OF for it to name a pool
/// ([`user_pool_id_of`]).
const USER_POOL_ARN_VENDOR: &str = "cognito-idp";
const USER_POOL_RESOURCE_TYPE: &str = "userpool";

/// The member the `state` the portal sends carries the address the grant comes back to
/// under.
const STATE_REDIRECT_URI_MEMBER: &str = "redirect_uri";

/// The status a redirect carries (RFC 6749 §4.1.2 answers an authorization request with
/// exactly this one).
const FOUND_STATUS: u16 = 302;

/// What this gate decides about one visit to a Cognito-authorized portal's published site.
pub(super) enum Admission {
    /// The visitor is admitted: the portal's page is served.
    Admitted,
    /// The visit is answered with this response instead — the redirect that starts the
    /// flow, the redirect that completes it, or the refusal a grant that authorizes
    /// nothing earns.
    Answered(RtResponse),
}

/// Decide what one visit to `portal`'s published site is answered with.
///
/// `portal` is taken mutably because COMPLETING the flow records the session the visitor is
/// then admitted by — the one write this plane makes, and the write that establishing a
/// session IS. An anonymous visit and an admitted one write nothing.
pub(super) fn admit<Eng: Send + Sync + 'static>(
    engine: &Eng,
    portal: &mut Portal,
    req: &RtRequest,
    now: SystemTime,
) -> Admission {
    // The portal's authorization, taken by value so the record can be written below. A
    // portal whose alternative is `None` is "publicly accesible on the web", so every
    // visitor is admitted.
    let Some(cognito) = portal.authorization.cognito_config.clone() else {
        return Admission::Admitted;
    };
    // The portal's own https URL: the DOMAIN this service generated for the portal
    // (`EndpointConfigurationResponse$PortalDefaultDomainName`, held on the record's endpoint
    // configuration), which is the one address a consumer of the portal is handed and the
    // callback an account registers on the pool's app client — so the grant comes back to the
    // portal's own domain, which this plane answers for.
    let portal_url = format!(
        "https://{}",
        portal.endpoint_configuration.portal_default_domain_name
    );
    let parameters = query_parameters(req.uri());
    if parameters.contains_key(ERROR_PARAMETER) {
        // "the authorization server informs the client by adding the `error` parameter to
        // the redirection URI's query component" (RFC 6749 §4.1.2.1): the flow ended
        // without a grant, so nobody is admitted. What it says is the authorization
        // server's to report, not this portal's to echo.
        tracing::info!(
            portal_id = %portal.portal_id,
            "the portal's sign-in ended without a grant, so the visitor is not admitted"
        );
        return Admission::Answered(forbidden());
    }
    if let Some(code) = parameters.get(CODE_PARAMETER) {
        return Admission::Answered(completed(
            engine,
            portal,
            &cognito,
            &portal_url,
            code,
            parameters.get(STATE_PARAMETER).map(String::as_str),
            now,
        ));
    }
    // A session admits the visitor only while it is a session of the portal's CURRENT
    // configuration: it was established by one pool's authorization server for one app
    // client, so a portal repointed at another pool or another app client admits nobody on
    // the sessions the superseded configuration minted — the visitor is sent through the
    // flow of the pool the portal names now.
    let configured_pool = user_pool_id_of(&cognito.user_pool_arn);
    let admitted = presented_session(req)
        .and_then(|presented| portal.session(&presented, now))
        .is_some_and(|session| {
            configured_pool.as_deref() == Some(session.user_pool_id.as_str())
                && session.app_client_id == cognito.app_client_id
        });
    if admitted {
        return Admission::Admitted;
    }
    Admission::Answered(to_authorize(&cognito, &portal_url))
}

/// The answer to a visit that came back from the authorization server with a grant: the
/// visitor admitted on a new session, or the refusal a grant that authorizes nothing earns.
fn completed<Eng: Send + Sync + 'static>(
    engine: &Eng,
    portal: &mut Portal,
    cognito: &crate::ops::types::CognitoConfig,
    portal_url: &str,
    code: &str,
    state: Option<&str>,
    now: SystemTime,
) -> RtResponse {
    // The `state` is the portal's OWN, echoed back by the authorization server (RFC 6749
    // §4.1.2 returns it "exactly as received"), so it has to be the one this portal sends
    // — a grant arriving with any other state was not asked for by this portal. Nothing is
    // read OUT of it as an instruction: where the visitor is sent next is the portal's own
    // URL, computed from the record.
    if state.and_then(decoded_state).as_deref() != Some(portal_url) {
        return forbidden();
    }
    let Some(user_pool_id) = user_pool_id_of(&cognito.user_pool_arn) else {
        return forbidden();
    };
    let Some(username) = exchanged_grant(engine, &user_pool_id, cognito, portal_url, code, now)
    else {
        tracing::info!(
            portal_id = %portal.portal_id,
            "the grant the portal's sign-in came back with authorizes nobody here"
        );
        return forbidden();
    };
    let session = portal.start_session(PortalSession {
        user_pool_id,
        app_client_id: cognito.app_client_id.clone(),
        username,
        started_at: now,
        expires_at: now + PORTAL_SESSION_LIFETIME,
    });
    // The browser is sent back to the portal's own URL, so the address it then holds is
    // the site's rather than one carrying a spent grant.
    let mut response = redirect(portal_url);
    let seconds = PORTAL_SESSION_LIFETIME.as_secs();
    set_header(
        &mut response,
        "set-cookie",
        &format!(
            "{SESSION_COOKIE}={session}; Path=/; Max-Age={seconds}; HttpOnly; Secure; \
             SameSite=Lax"
        ),
    );
    response
}

/// The user of the pool the grant `code` authorizes for THIS portal, or `None` for a grant
/// that authorizes nobody here.
///
/// Everything the exchange owes is weighed BEFORE the grant is consumed, because a code is
/// redeemable once: a grant a visit does not authorize is left exactly as it stands for the
/// flow it belongs to, rather than spent by the visit that could not use it.
///
/// * the pool that issued it is the pool this portal is configured against;
/// * the app client it was issued to is the portal's own `AppClientId` — "the token
///   endpoint ensure[s] that the authorization code was issued to the authenticated
///   confidential client" (RFC 6749 §4.1.3), so a grant of another client of the same pool
///   authorizes nothing here;
/// * the `redirect_uri` it was issued for is the portal's own URL (RFC 6749 §4.1.3
///   requires the exchange to state the identical address);
/// * and a grant bound by a proof key is not redeemable by this portal, which stated no
///   `code_challenge` and therefore holds no verifier for one (RFC 7636 §4.6).
///
/// A grant that satisfies all of them is then taken through the very seam the pool's own
/// token endpoint redeems one with
/// (`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::redeem_authorization_code`,
/// which REMOVES it because "the client MUST NOT use the authorization code more than once",
/// RFC 6749 §4.1.2, and which answers nothing for a grant the clock has expired).
fn exchanged_grant<Eng: Send + Sync + 'static>(
    engine: &Eng,
    user_pool_id: &str,
    cognito: &crate::ops::types::CognitoConfig,
    portal_url: &str,
    code: &str,
    now: SystemTime,
) -> Option<String> {
    let pools = user_pools::state::service_state(engine)?;
    let mut pools = pools.lock();
    let held = pools.authorization_codes.get(code)?;
    let authorizes = held.user_pool_id == user_pool_id
        && held.client_id == cognito.app_client_id
        && held.redirect_uri == portal_url
        && user_pools::state::proof_key_satisfied(held, None);
    if !authorizes {
        return None;
    }
    pools
        .redeem_authorization_code(code, now)
        .map(|redeemed| redeemed.username)
}

/// The redirect that STARTS the flow: `302` to the pool's hosted authorization endpoint on
/// the domain the portal is configured with, carrying the authorization-code grant's own
/// parameters.
///
/// The domain is the stored `CognitoConfig$UserPoolDomain`, which is a domain NAME — a
/// value carrying a scheme is refused where it would be written
/// (`crate::state::validate_portal_authorization`) — so the locator is that name under
/// `https`, which is the only scheme a pool's hosted authorization server is served on.
fn to_authorize(cognito: &crate::ops::types::CognitoConfig, portal_url: &str) -> RtResponse {
    let state = encoded_state(portal_url);
    let query = query_string(&[
        (CLIENT_ID_PARAMETER, cognito.app_client_id.as_str()),
        (REDIRECT_URI_PARAMETER, portal_url),
        (RESPONSE_TYPE_PARAMETER, CODE_RESPONSE_TYPE),
        (STATE_PARAMETER, state.as_str()),
    ]);
    let domain = cognito.user_pool_domain.trim().trim_end_matches('/');
    redirect(&format!("https://{domain}{AUTHORIZE_PATH}?{query}"))
}

/// The `state` the portal starts the flow with: the address the grant comes back to,
/// carried as a base64url JSON object, so what the portal sent is legible to the client
/// that reads the redirect.
///
/// It is the portal's own value, compared against what comes back and never read as an
/// instruction ([`completed`]).
fn encoded_state(portal_url: &str) -> String {
    use ::base64::Engine as _;
    let document = ::serde_json::json!({ STATE_REDIRECT_URI_MEMBER: portal_url }).to_string();
    ::base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(document)
}

/// The address the `state` a visit came back with carries, or `None` when it carries none —
/// a value that is not base64url, is not a JSON object, or names no address.
fn decoded_state(state: &str) -> Option<String> {
    use ::base64::Engine as _;
    let decoded = ::base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(state)
        .ok()?;
    let document: ::serde_json::Value = ::serde_json::from_slice(&decoded).ok()?;
    document
        .get(STATE_REDIRECT_URI_MEMBER)
        .and_then(::serde_json::Value::as_str)
        .map(str::to_string)
}

/// `pairs` as a query string, each name and value percent-encoded as
/// `application/x-www-form-urlencoded` states them — by the maintained encoder for that
/// grammar, so this file spells none of it.
fn query_string(pairs: &[(&str, &str)]) -> String {
    let mut encoded = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        encoded.append_pair(name, value);
    }
    encoded.finish()
}

/// The portal session id the visitor's cookie carries, where it carries one.
fn presented_session(req: &RtRequest) -> Option<String> {
    let header = req.headers().get("cookie")?;
    header.split(';').find_map(|cookie| {
        let (name, value) = cookie.trim().split_once('=')?;
        (name == SESSION_COOKIE && !value.is_empty()).then(|| value.to_string())
    })
}

/// A `302` to `location`, carrying no body and nothing cached: the answer that moves a
/// browser through the flow.
fn redirect(location: &str) -> RtResponse {
    let mut response = RtResponse::new(
        StatusCode::try_from(FOUND_STATUS).unwrap_or_else(|_| {
            StatusCode::try_from(UNPLACEABLE_STATUS).expect("500 is a valid status code")
        }),
        SdkBody::empty(),
    );
    set_header(&mut response, "location", location);
    set_header(&mut response, "cache-control", "no-store");
    set_header(&mut response, "content-length", "0");
    response
}

/// Set one header on `response`, dropping a value no header can carry rather than failing
/// the answer.
fn set_header(response: &mut RtResponse, name: &'static str, value: &str) {
    let _ = response.headers_mut().try_insert(name, value.to_string());
}

/// The pool an `arn:aws:cognito-idp:{region}:{account}:userpool/{poolId}` names, read with
/// the tree's ONE caller-supplied-ARN parse (`service_common::arn`, which this crate reads
/// every other ARN a caller writes with): a value that is not a well-formed ARN of the user
/// pools namespace, or whose resource is not a `userpool`, names no pool at all.
fn user_pool_id_of(user_pool_arn: &str) -> Option<String> {
    let value = user_pool_arn.trim();
    ::service_common::arn::parse_of(value, USER_POOL_ARN_VENDOR)?;
    let id = ::service_common::arn::resource_id_of_type(value, USER_POOL_RESOURCE_TYPE)?;
    (!id.is_empty()).then(|| id.to_string())
}

#[cfg(test)]
mod tests {
    //! The pure rules this gate owns that a wire test cannot vary cheaply: what the
    //! redirect that starts the flow carries, the round trip of the `state` it sends, and
    //! which values name a pool. The gate itself is driven end to end in
    //! `tests/all/portal_cognito_sign_in.rs`.

    use super::*;

    /// The configuration a portal is authorized with, as the record holds it.
    fn cognito(user_pool_domain: &str) -> crate::ops::types::CognitoConfig {
        crate::ops::types::CognitoConfig {
            app_client_id: "1h57kf5cpq17m0eml12eqemjq1".to_string(),
            user_pool_arn:
                "arn:aws:cognito-idp:eu-west-1:000000000000:userpool/eu-west-1_pooL1"
                    .to_string(),
            user_pool_domain: user_pool_domain.to_string(),
        }
    }

    #[test]
    fn the_redirect_that_starts_the_flow_names_the_pools_authorize_endpoint_and_the_grant() {
        // (case, the domain the portal is configured with, the portal's own URL)
        let cases: &[(&str, &str, &str)] = &[
            (
                "a prefix domain of the pool",
                "portal-users.auth.eu-west-1.amazoncognito.com",
                "https://127.0.0.1:45001",
            ),
            (
                "a custom hosted-UI domain",
                "auth.developer.example.com",
                "https://developer.example.com",
            ),
            (
                "a domain stored with a trailing slash and whitespace",
                " auth.developer.example.com/ ",
                "https://127.0.0.1:45002/_aws/portal/abcdefghij",
            ),
        ];
        for (case, domain, portal_url) in cases {
            let answer = to_authorize(&cognito(domain), portal_url);
            let status = answer.status().as_u16();
            assert_eq!(
                status, FOUND_STATUS,
                "case {case:?}: expected {FOUND_STATUS}, got {status}"
            );
            let location = answer
                .headers()
                .get("location")
                .unwrap_or_default()
                .to_string();
            let (base, query) = location
                .split_once('?')
                .unwrap_or_else(|| panic!("case {case:?}: no query in {location:?}"));
            assert_eq!(
                base,
                format!("https://{}{AUTHORIZE_PATH}", domain.trim().trim_matches('/')),
                "case {case:?}: expected the pool's authorize endpoint, got {base:?}"
            );
            let stated: Vec<(String, String)> = ::url::form_urlencoded::parse(query.as_bytes())
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect();
            let named: Vec<&str> = stated.iter().map(|(name, _)| name.as_str()).collect();
            assert_eq!(
                named,
                vec![
                    CLIENT_ID_PARAMETER,
                    REDIRECT_URI_PARAMETER,
                    RESPONSE_TYPE_PARAMETER,
                    STATE_PARAMETER
                ],
                "case {case:?}: expected exactly the grant's parameters, got {named:?}"
            );
            let value = |name: &str| {
                stated
                    .iter()
                    .find(|(stated, _)| stated == name)
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default()
            };
            assert_eq!(
                value(CLIENT_ID_PARAMETER),
                cognito(domain).app_client_id,
                "case {case:?}: expected the portal's app client, got {location:?}"
            );
            assert_eq!(
                value(REDIRECT_URI_PARAMETER),
                *portal_url,
                "case {case:?}: expected the portal's own URL, got {location:?}"
            );
            assert_eq!(
                value(RESPONSE_TYPE_PARAMETER),
                CODE_RESPONSE_TYPE,
                "case {case:?}: expected the code flow, got {location:?}"
            );
            assert_eq!(
                decoded_state(&value(STATE_PARAMETER)).as_deref(),
                Some(*portal_url),
                "case {case:?}: the state must carry the portal's own URL, got {location:?}"
            );
        }
    }

    #[test]
    fn a_state_that_carries_no_address_resolves_none() {
        // (case, the value a visit came back with, the address it carries)
        let cases: &[(&str, &str, Option<&str>)] = &[
            (
                "the value the portal itself sent",
                &encoded_state("https://127.0.0.1:45003"),
                Some("https://127.0.0.1:45003"),
            ),
            ("a value that is not base64url", "not base64url!", None),
            (
                "base64url that is not JSON",
                "bm90IGpzb24",
                None,
            ),
            (
                // `{"other":"x"}`
                "a JSON object naming no address",
                "eyJvdGhlciI6IngifQ",
                None,
            ),
            ("the empty value", "", None),
        ];
        for (case, state, expected) in cases {
            let actual = decoded_state(state);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn a_user_pool_arn_resolves_the_pool_it_names_and_nothing_else_does() {
        // (case, the value a portal's `UserPoolArn` carries, the pool it names)
        let cases: &[(&str, &str, Option<&str>)] = &[
            (
                "the ARN of a pool",
                "arn:aws:cognito-idp:eu-west-1:000000000000:userpool/eu-west-1_pooL1",
                Some("eu-west-1_pooL1"),
            ),
            (
                "the ARN of a pool in another partition and Region",
                "arn:aws-us-gov:cognito-idp:us-gov-west-1:000000000000:userpool/\
                 us-gov-west-1_pooL2",
                Some("us-gov-west-1_pooL2"),
            ),
            (
                "an ARN of another service whose resource ends in a pool id",
                "arn:aws:s3:::bucket/eu-west-1_pooL1",
                None,
            ),
            (
                "an ARN of this namespace naming another resource type",
                "arn:aws:cognito-idp:eu-west-1:000000000000:identityprovider/eu-west-1_pooL1",
                None,
            ),
            ("a value naming no resource at all", "eu-west-1_pooL1", None),
            (
                "an ARN whose resource id is empty",
                "arn:aws:cognito-idp:eu-west-1:000000000000:userpool/",
                None,
            ),
            ("the empty value", "", None),
        ];
        for (case, arn, expected) in cases {
            let actual = user_pool_id_of(arn);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
