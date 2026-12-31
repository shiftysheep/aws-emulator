// SPDX-License-Identifier: CC0-1.0

//! What a pool's OAuth2 endpoints tell a BROWSER about the cross-origin call it is making.
//!
//! RULE under test: **every answer of these endpoints to a request that states an `Origin` —
//! a grant and a refusal alike — carries the CREDENTIALED cross-origin permission: the
//! stated origin echoed in `Access-Control-Allow-Origin`, `Access-Control-Allow-Credentials:
//! true`, and `Vary: Access-Control-Request-Headers`; and the `OPTIONS` preflight of such a
//! call is answered `200` with those three plus the methods that endpoint answers, the
//! request headers the browser asked about echoed as it spelled them, and how long the answer
//! may be cached.** Every grant of these endpoints is made with a credential — the app
//! client's own secret, a refresh token, a bearer access token — and a browser drops a
//! credentialed cross-origin answer that does not say credentials were allowed, so a page
//! could not complete the grant at all; a cache keyed without `Vary` would serve one answer
//! to a request that asked about other headers.
//!
//! The rows span what the rule generalises over: the ENDPOINT addressed (the token, user-info
//! and revocation endpoints), whether the answer is a grant or a refusal, and what the request
//! states as its origin (an origin of some address, none at all, and the `null` of a page
//! served from no address, neither of which names an origin a permission can be given to).
//! The preflight rows differ along the endpoint — which decides the methods stated — and
//! along whether the browser asked about request headers at all.
//!
//! Nothing here is asserted against a value baked into the service: the client ids, the
//! secrets and the domain all come back from the state the setup calls created.
//!
//! The harness is the one `hosted_sign_in_form_token.rs` builds for this service's hosted
//! authorization server, reached through the test crate root rather than copied.

use crate::hosted_sign_in_form_token::{encoded, hosted_pool, router, send, RESOURCE_SCOPES};

/// The headers a credentialed cross-origin answer states, and the one value each carries
/// beside the echoed origin.
const ALLOW_ORIGIN: &str = "access-control-allow-origin";
const ALLOW_CREDENTIALS: &str = "access-control-allow-credentials";
const VARY: &str = "vary";
const ALLOW_CREDENTIALS_VALUE: &str = "true";
const VARY_VALUE: &str = "Access-Control-Request-Headers";

/// The headers a preflight answer states beyond those three.
const ALLOW_METHODS: &str = "access-control-allow-methods";
const ALLOW_HEADERS: &str = "access-control-allow-headers";
const MAX_AGE: &str = "access-control-max-age";

/// The headers a browser sends a preflight with.
const REQUEST_METHOD: &str = "access-control-request-method";
const REQUEST_HEADERS: &str = "access-control-request-headers";

/// The origin a single-page application acts for.
const PAGE_ORIGIN: &str = "https://app.example.com";

/// The media type a form-encoded request body travels in.
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";

/// Every answer of these endpoints to a cross-origin request carries the credentialed
/// permission, and a request that names no origin a permission could be given to carries
/// none.
#[tokio::test]
async fn a_cross_origin_answer_carries_the_credentialed_permission() {
    let router = router();
    let hosted = hosted_pool(&router, "cors-pool", "cors-domain").await;
    let granted = encoded(&[
        ("grant_type", "client_credentials"),
        ("client_id", &hosted.machine_client_id),
        ("client_secret", &hosted.machine_client_secret),
        ("scope", &hosted.scope(RESOURCE_SCOPES[0])),
    ]);
    // The same grant presenting a secret the client does not hold, which this endpoint
    // refuses — the answer a page reads just as it reads a grant.
    let refused = encoded(&[
        ("grant_type", "client_credentials"),
        ("client_id", &hosted.machine_client_id),
        ("client_secret", "not-the-secret-this-client-holds"),
    ]);
    // The revocation and user-info endpoints, each refusing the credential it was not
    // presented: the permission is the endpoint's standing statement, not the grant's.
    let revocation = encoded(&[
        ("client_id", &hosted.machine_client_id),
        ("client_secret", &hosted.machine_client_secret),
    ]);

    // (case, the endpoint's path, the method, the request body, the origin stated, the
    //  expected status, and the origin the answer must permit)
    type Row<'r> = (&'r str, String, &'r str, String, Option<&'r str>, u16, Option<&'r str>);
    let rows: Vec<Row<'_>> = vec![
        (
            "a granted token request from a page",
            hosted.under_domain("/oauth2/token"),
            "POST",
            granted.clone(),
            Some(PAGE_ORIGIN),
            200,
            Some(PAGE_ORIGIN),
        ),
        (
            "a refused token request from a page",
            hosted.under_domain("/oauth2/token"),
            "POST",
            refused,
            Some(PAGE_ORIGIN),
            400,
            Some(PAGE_ORIGIN),
        ),
        (
            "a revocation from a page",
            hosted.under_domain("/oauth2/revoke"),
            "POST",
            revocation,
            Some(PAGE_ORIGIN),
            400,
            Some(PAGE_ORIGIN),
        ),
        (
            "a user-info request from a page",
            hosted.under_domain("/oauth2/userInfo"),
            "GET",
            String::new(),
            Some(PAGE_ORIGIN),
            400,
            Some(PAGE_ORIGIN),
        ),
        (
            "a page of another address entirely",
            hosted.under_domain("/oauth2/token"),
            "POST",
            granted.clone(),
            Some("https://another.example.test:8443"),
            200,
            Some("https://another.example.test:8443"),
        ),
        (
            "a client that is no browser and states no origin",
            hosted.under_domain("/oauth2/token"),
            "POST",
            granted.clone(),
            None,
            200,
            None,
        ),
        (
            "a page served from no address at all",
            hosted.under_domain("/oauth2/token"),
            "POST",
            granted,
            Some("null"),
            200,
            None,
        ),
    ];

    for (case, path, method, body, origin, status, permitted) in rows {
        let mut headers: Vec<(&str, &str)> = vec![("content-type", FORM_MEDIA_TYPE)];
        if let Some(origin) = origin {
            headers.push(("origin", origin));
        }
        let answered = send(&router, method, &path, &headers, &body).await;
        assert_eq!(
            answered.status, status,
            "case {case:?}: expected HTTP {status}, got {answered:?}"
        );
        assert_eq!(
            answered.header(ALLOW_ORIGIN).as_deref(),
            permitted,
            "case {case:?}: expected the answer to permit {permitted:?} to read it, got \
             {answered:?}"
        );
        let credentialed = permitted.map(|_| ALLOW_CREDENTIALS_VALUE.to_string());
        assert_eq!(
            answered.header(ALLOW_CREDENTIALS),
            credentialed,
            "case {case:?}: expected the credentialed permission {credentialed:?}, got \
             {answered:?}"
        );
        let varies = permitted.map(|_| VARY_VALUE.to_string());
        assert_eq!(
            answered.header(VARY),
            varies,
            "case {case:?}: expected the answer to vary by {varies:?}, got {answered:?}"
        );
    }
}

/// The preflight of such a call is answered with the terms of the endpoint it precedes.
#[tokio::test]
async fn the_preflight_states_the_terms_of_the_endpoint_it_precedes() {
    let router = router();
    let hosted = hosted_pool(&router, "cors-preflight-pool", "cors-preflight-domain").await;

    // (case, the endpoint's path, the method asked about, the headers asked about, the
    //  methods the answer states, and the headers it must echo)
    type Row<'r> = (&'r str, String, &'r str, Option<&'r str>, &'r str, Option<&'r str>);
    let rows: Vec<Row<'_>> = vec![
        (
            "the token endpoint, asked about one header",
            hosted.under_domain("/oauth2/token"),
            "POST",
            Some("content-type"),
            "POST",
            Some("content-type"),
        ),
        (
            "the token endpoint, asked about two headers as the browser spelled them",
            hosted.under_domain("/oauth2/token"),
            "POST",
            Some("Content-Type,Authorization"),
            "POST",
            Some("Content-Type,Authorization"),
        ),
        (
            "the token endpoint, asked about no header at all",
            hosted.under_domain("/oauth2/token"),
            "POST",
            None,
            "POST",
            None,
        ),
        (
            "the revocation endpoint",
            hosted.under_domain("/oauth2/revoke"),
            "POST",
            Some("content-type"),
            "POST",
            Some("content-type"),
        ),
        (
            "the user-info endpoint, which answers either of its two methods",
            hosted.under_domain("/oauth2/userInfo"),
            "GET",
            Some("authorization"),
            "GET, POST",
            Some("authorization"),
        ),
        (
            "the token endpoint at the path the discovery document names",
            "/oauth2/token".to_string(),
            "POST",
            Some("content-type"),
            "POST",
            Some("content-type"),
        ),
    ];

    for (case, path, asked_method, asked_headers, methods, echoed) in rows {
        let mut headers: Vec<(&str, &str)> =
            vec![("origin", PAGE_ORIGIN), (REQUEST_METHOD, asked_method)];
        if let Some(asked_headers) = asked_headers {
            headers.push((REQUEST_HEADERS, asked_headers));
        }
        let answered = send(&router, "OPTIONS", &path, &headers, "").await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected the preflight to be answered 200, got {answered:?}"
        );
        assert_eq!(
            answered.header(ALLOW_ORIGIN).as_deref(),
            Some(PAGE_ORIGIN),
            "case {case:?}: expected the asking origin to be echoed, got {answered:?}"
        );
        assert_eq!(
            answered.header(ALLOW_CREDENTIALS).as_deref(),
            Some(ALLOW_CREDENTIALS_VALUE),
            "case {case:?}: expected the credentialed permission, got {answered:?}"
        );
        assert_eq!(
            answered.header(VARY).as_deref(),
            Some(VARY_VALUE),
            "case {case:?}: expected the answer to vary by the asked headers, got {answered:?}"
        );
        assert_eq!(
            answered.header(ALLOW_METHODS).as_deref(),
            Some(methods),
            "case {case:?}: expected the methods {methods:?} to be stated, got {answered:?}"
        );
        assert_eq!(
            answered.header(ALLOW_HEADERS).as_deref(),
            echoed,
            "case {case:?}: expected the asked headers {echoed:?} to be echoed, got {answered:?}"
        );
        assert_eq!(
            answered.header(MAX_AGE).as_deref(),
            Some("1800"),
            "case {case:?}: expected the cache lifetime to be stated, got {answered:?}"
        );
        assert!(
            answered.text().is_empty(),
            "case {case:?}: expected an empty body, got {answered:?}"
        );
    }

    // The boundary: an `OPTIONS` that asks about no method is no preflight, and an `OPTIONS`
    // that states no origin asks for a permission there is nobody to answer for — neither is
    // answered the terms above.
    for (case, headers) in [
        (
            "an OPTIONS asking about no method",
            vec![("origin", PAGE_ORIGIN)],
        ),
        (
            "an OPTIONS stating no origin",
            vec![(REQUEST_METHOD, "POST")],
        ),
    ] {
        let answered = send(
            &router,
            "OPTIONS",
            &hosted.under_domain("/oauth2/token"),
            &headers,
            "",
        )
        .await;
        assert_eq!(
            answered.header(ALLOW_METHODS),
            None,
            "case {case:?}: expected no preflight answer, got {answered:?}"
        );
    }
}
