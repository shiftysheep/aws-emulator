// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the SIGN-IN a portal gated by an Amazon Cognito user pool puts
//! in front of its published site, and for the one rule a write of that gate's
//! configuration is held to.
//!
//! The two rules these cases assert, each one level above the recorded case (one portal
//! created with a `CognitoConfig` whose `UserPoolDomain` carried an `https://` scheme, and
//! one published portal with a `CognitoConfig` visited anonymously):
//!
//! > 1. `CognitoConfig$UserPoolDomain` is a DOMAIN NAME, so a value carrying the `://` of a
//! >    URI scheme names no domain: every writer of a portal's `Authorization` —
//! >    `CreatePortal` and `UpdatePortal` — refuses it with `BadRequestException` (400) and
//! >    the fixed sentence AWS words that mistake with, and stores nothing, while the same
//! >    value written as a name is stored and read back unchanged.
//! > 2. A published portal is served to every visitor only where its `Authorization` says
//! >    so: "provide no authorization for your portal. This makes your portal publicly
//! >    accesible on the web" is the `None` alternative, so a portal configured with a user
//! >    pool serves its page to a visitor THAT POOL authenticated and to nobody else — an
//! >    anonymous visit is answered `302` to the pool's hosted authorize endpoint carrying
//! >    the authorization-code grant's own parameters (`client_id`, `redirect_uri` =  the
//! >    portal's own https URL, `response_type=code` and a `state` carrying that same URL),
//! >    the grant that flow comes back with admits the visitor on a session, and a visit
//! >    carrying no live session of that portal is sent through the flow again.
//!
//! The rows span what each rule generalises over: for the first, the form the user pool
//! domain is written in (the generated prefix domain and a custom hosted-UI domain, each as
//! a name and as a URL of three spellings) over both writers; for the second, how the visit
//! addresses the portal (the address the endpoint configuration publishes and the emulator's
//! own endpoint with the portal's id behind the reserved path marker), what the visitor
//! presents (nothing, a session of the portal, a session nothing issued, a grant the pool
//! issued, a grant nothing issued and a grant already spent), the portal's `Authorization`
//! alternative (a `CognitoConfig` and `None`), and the publication state the visit meets
//! (never published, published, and published then disabled).

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as user_pools;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::PORTAL_PREVIEW_SEGMENT as PREVIEW_SEGMENT;

use crate::api_lifecycle::{as_str, call_at_host, error_code};
use crate::http_api_jwt_scope_gate::cognito;
use crate::portal_data_plane::fetch;
use crate::portal_lifecycle::portal_content;
use crate::websocket_handshake_data_plane::{message, send, send_with_body, Answer};

/// The Region every call below is signed for: the one
/// [`crate::http_api_jwt_scope_gate::cognito`] — the helper this suite drives the user pool
/// through — signs its own calls for, so the pool and the portal live in one Region.
const REGION: &str = "us-east-1";

/// The prefix domain the pool's hosted authorization server is reached at: "a prefix value
/// of myprefix for a user pool in the us-east-1 Region results in a domain of
/// myprefix.auth.us-east-1.amazoncognito.com" (`CreateUserPoolDomain.Domain` in the user
/// pools model).
const DOMAIN_PREFIX: &str = "portal-users";

/// The emulator's own endpoint, the only address a client on this machine resolves: the host
/// the path-style addressing of a portal is read on.
const LOCAL_ENDPOINT: &str = "127.0.0.1:9297";

/// The user the pool's sign-in page authenticates, and the password it holds. Values written
/// for this test, in a pool that lives only in its own in-memory engine.
const USERNAME: &str = "dev-portal-visitor";
const PASSWORD: &str = "Passw0rd!2026";

/// The status and sentence a portal's domain refuses a visit with when it serves nothing at
/// all, and the status a redirect carries.
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";
const FOUND: u16 = 302;

/// The error both writers of a portal refuse an invalid request with, and the fixed sentence
/// this one carries — spelled out here as AWS words it, so a wording that drifts in the
/// service fails the case rather than following it.
const BAD_REQUEST: u16 = 400;
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const SCHEME_REFUSAL: &str = "Invalid Cognito user pool domain, do not include http(s)://";

/// How long a wait for a CONDITION may take before a case gives up: far beyond the span a
/// portal's build is owed, so a loaded host reaches the same outcome as an idle one.
const CONDITION_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// This service and Amazon Cognito user pools on ONE engine: the pool that authenticates a
/// portal's visitor is that service's resource, so the gate is driven end to end against the
/// authorization server that issued the grant rather than against a value written here.
fn emulator_with_user_pools() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(user_pools::EmulatedService::new(Arc::clone(&engine)));
    router
}

/// The host the pool's hosted authorization server is reached at.
fn pool_domain() -> String {
    format!("{DOMAIN_PREFIX}.auth.{REGION}.amazoncognito.com")
}

/// One control-plane call against this service, signed for [`REGION`].
async fn control(
    emulator: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    call_at_host(
        emulator,
        &format!("apigateway.{REGION}.amazonaws.com"),
        REGION,
        method,
        uri,
        body,
    )
    .await
}

/// A `CognitoConfig` naming `user_pool_domain`, as a writer of a portal carries it. Every
/// member is required (`smithy_query(query="shape", shape="CognitoConfig")`).
fn cognito_authorization(pool_id: &str, client_id: &str, user_pool_domain: &str) -> Value {
    json!({
        "cognitoConfig": {
            "appClientId": client_id,
            "userPoolArn": format!("arn:aws:cognito-idp:{REGION}:000000000000:userpool/{pool_id}"),
            "userPoolDomain": user_pool_domain
        }
    })
}

/// What a client needs to address one created portal.
#[derive(Clone)]
struct Portal {
    portal_id: String,
    /// The address the endpoint configuration publishes, which is the one address a consumer
    /// of the portal is handed.
    default_domain: String,
}

impl Portal {
    /// The portal's own https URL: the address the grant of its sign-in comes back to.
    fn url(&self) -> String {
        format!("https://{}", self.default_domain)
    }
}

/// Create one portal with `authorization` and answer how a client addresses it.
async fn portal(emulator: &MultiServiceRouter, case: &str, authorization: Value) -> Portal {
    let (status, created) = control(
        emulator,
        "POST",
        "/v2/portals",
        Some(json!({
            "authorization": authorization,
            "endpointConfiguration": { "none": {} },
            "portalContent": portal_content("Gated Developer Portal")
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreatePortal must answer 201, got {status} {created}"
    );
    let endpoint = created
        .get("endpointConfiguration")
        .cloned()
        .unwrap_or(Value::Null);
    Portal {
        portal_id: as_str(&created, "portalId"),
        default_domain: as_str(&endpoint, "portalDefaultDomainName"),
    }
}

/// Publish `portal` and wait until its domain answers something other than the refusal a
/// portal with no live publication earns — a publish only STARTS the build the service then
/// carries out, so the wait is for the CONDITION rather than for a fixed time.
async fn published(emulator: &MultiServiceRouter, case: &str, portal: &Portal) {
    let (status, body) = control(
        emulator,
        "POST",
        &format!("/v2/portals/{}/publish", portal.portal_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: PublishPortal must answer 202, got {status} {body}"
    );
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let answer = fetch(emulator, &portal.default_domain, "/").await;
        if answer.status != FORBIDDEN {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the portal's domain never served its publication, last answer {}",
            answer.summary()
        );
        tokio::task::yield_now().await;
    }
}

/// Disable `portal`'s publication and wait until its domain serves nothing again.
async fn disabled(emulator: &MultiServiceRouter, case: &str, portal: &Portal, cookie: &str) {
    let (status, body) = control(
        emulator,
        "DELETE",
        &format!("/v2/portals/{}/publish", portal.portal_id),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: DisablePortal must answer 204, got {status} {body}"
    );
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let answer = visit(emulator, &portal.default_domain, "/", Some(cookie)).await;
        if answer.status == FORBIDDEN {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the portal's domain never stopped serving, last answer {}",
            answer.summary()
        );
        tokio::task::yield_now().await;
    }
}

/// One visit to a portal's site, carrying the session cookie `session` where it carries one.
async fn visit(
    emulator: &MultiServiceRouter,
    host: &str,
    path: &str,
    session: Option<&str>,
) -> Answer {
    match session {
        Some(cookie) => send(emulator, host, "GET", path, &[("cookie", cookie)]).await,
        None => fetch(emulator, host, path).await,
    }
}

/// The `location` an answer carries, asserted to carry one at all.
fn location(case: &str, answer: &Answer) -> String {
    answer
        .location
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Location, got {}", answer.summary()))
}

/// The host a client dials and the path and query it asks for, out of one absolute https
/// locator.
///
/// The authority ends at the first `/` or `?`, so a locator whose path is empty and whose
/// query is not — which is what a redirect back to a bare origin is — is read as the root
/// carrying that query rather than as a host carrying it.
fn addressed(case: &str, locator: &str) -> (String, String) {
    let rest = locator.strip_prefix("https://").unwrap_or_else(|| {
        panic!("case {case:?}: expected an https locator, got {locator:?}")
    });
    match rest.find(['/', '?']) {
        Some(boundary) if rest[boundary..].starts_with('/') => {
            (rest[..boundary].to_string(), rest[boundary..].to_string())
        }
        Some(boundary) => (
            rest[..boundary].to_string(),
            format!("/{}", &rest[boundary..]),
        ),
        None => (rest.to_string(), "/".to_string()),
    }
}

/// The parameters a locator's query states, in the order it states them, decoded as
/// `application/x-www-form-urlencoded` by the maintained reader for that grammar.
///
/// `pub(crate)` with [`parameter`] below: every suite of this crate that reads the
/// authorization request a portal sends a visitor on reads its query through this one pair
/// (`crate::portal_cognito_default_domain_is_served`), so two readings of that grammar cannot
/// drift apart.
pub(crate) fn stated(locator: &str) -> Vec<(String, String)> {
    let query = locator.split_once('?').map(|(_, query)| query).unwrap_or("");
    ::url::form_urlencoded::parse(query.as_bytes())
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

/// One parameter of a locator's query, or the empty string for one it does not state.
pub(crate) fn parameter(locator: &str, name: &str) -> String {
    stated(locator)
        .into_iter()
        .find(|(stated, _)| stated == name)
        .map(|(_, value)| value)
        .unwrap_or_default()
}

/// Follow one absolute locator with a `GET`, the way a browser follows a redirect.
async fn follow(emulator: &MultiServiceRouter, case: &str, locator: &str) -> Answer {
    let (host, path) = addressed(case, locator);
    send(emulator, &host, "GET", &path, &[]).await
}

/// The value of the hidden input `name` in `document`: what the pool's sign-in form echoes
/// back when it is submitted.
fn hidden_input(case: &str, document: &str, name: &str) -> String {
    let marker = format!("name=\"{name}\" value=\"");
    let start = document.find(&marker).unwrap_or_else(|| {
        panic!("case {case:?}: the sign-in page carried no {name:?} input, got {document:?}")
    });
    let rest = &document[start + marker.len()..];
    let end = rest.find('"').unwrap_or_else(|| {
        panic!("case {case:?}: the {name:?} input carried no value, got {document:?}")
    });
    rest[..end].to_string()
}

/// Submit `fields` as a form to one absolute locator, the way a browser submits the pool's
/// sign-in page.
async fn submit(
    emulator: &MultiServiceRouter,
    case: &str,
    locator: &str,
    fields: &[(&str, &str)],
) -> Answer {
    let (host, path) = addressed(case, locator);
    let mut encoded = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in fields {
        encoded.append_pair(name, value);
    }
    send_with_body(
        emulator,
        &host,
        "POST",
        &path,
        &[("content-type", "application/x-www-form-urlencoded")],
        encoded.finish().into_bytes(),
    )
    .await
}

/// The pool, its hosted domain, an app client configured for the authorization-code flow and
/// one confirmed user holding [`PASSWORD`]: everything the portal's gate resolves, created
/// through the service that OWNS user pools.
async fn hosted_pool(emulator: &MultiServiceRouter) -> (String, String) {
    let pool = cognito(
        emulator,
        "CreateUserPool",
        json!({ "PoolName": "portal-gate-pool" }),
    )
    .await;
    let pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an Id, got {pool}"))
        .to_string();
    cognito(
        emulator,
        "CreateUserPoolDomain",
        json!({ "UserPoolId": pool_id, "Domain": DOMAIN_PREFIX }),
    )
    .await;
    // The callback is set once the portal's own URL is known, which is what the portal is
    // created with below; until then the client registers an address of its own.
    let created = cognito(
        emulator,
        "CreateUserPoolClient",
        json!({
            "UserPoolId": pool_id,
            "ClientName": "the-portals-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            "CallbackURLs": ["https://portal.example.com"],
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid"],
            "AllowedOAuthFlowsUserPoolClient": true,
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a ClientId, got {created}"))
        .to_string();
    cognito(
        emulator,
        "AdminCreateUser",
        json!({
            "UserPoolId": pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    cognito(
        emulator,
        "AdminSetUserPassword",
        json!({
            "UserPoolId": pool_id,
            "Username": USERNAME,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    (pool_id, client_id)
}

/// Register `callback` as the one callback the app client sends a visitor back to: "the
/// `redirect_uri` ... must be one of the callback URLs of your app client", so the portal's
/// own URL has to be one of them once the portal exists.
async fn registers_callback(
    emulator: &MultiServiceRouter,
    pool_id: &str,
    client_id: &str,
    callback: &str,
) {
    cognito(
        emulator,
        "UpdateUserPoolClient",
        json!({
            "UserPoolId": pool_id,
            "ClientId": client_id,
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            "CallbackURLs": [callback],
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid"],
            "AllowedOAuthFlowsUserPoolClient": true,
        }),
    )
    .await;
}

/// One row of the write rule: the form a user pool domain is written in, and whether a write
/// may store it.
struct DomainRow {
    case: &'static str,
    user_pool_domain: &'static str,
    stored: bool,
}

/// Every form the rule generalises over. The accepted values are domain NAMES — the prefix
/// domain Amazon Cognito generates and a custom hosted-UI domain — and the refused ones are
/// those same names written as URLs, in the spellings a client ported from AWS writes.
///
/// Every value is at least 20 characters, the lower bound of the member's own
/// `@length(20..2048)`, so each row is refused (or stored) for its FORM rather than for its
/// length.
fn domain_rows() -> &'static [DomainRow] {
    &[
        DomainRow {
            case: "the prefix domain Amazon Cognito generates, as a name",
            user_pool_domain: "portal-users.auth.us-east-1.amazoncognito.com",
            stored: true,
        },
        DomainRow {
            case: "a custom hosted-UI domain, as a name",
            user_pool_domain: "auth.developer.example.com",
            stored: true,
        },
        DomainRow {
            case: "the prefix domain written as an https URL",
            user_pool_domain: "https://portal-users.auth.us-east-1.amazoncognito.com",
            stored: false,
        },
        DomainRow {
            case: "a custom domain written as an http URL",
            user_pool_domain: "http://auth.developer.example.com",
            stored: false,
        },
        DomainRow {
            case: "a URL whose scheme is written in another case",
            user_pool_domain: "HTTPS://auth.developer.example.com",
            stored: false,
        },
        DomainRow {
            case: "a URL carrying a port and a path",
            user_pool_domain: "https://auth.developer.example.com:443/login",
            stored: false,
        },
    ]
}

/// RULE 1: a user pool domain written as a URL is refused by BOTH writers of a portal's
/// authorization, with the fixed sentence AWS words that mistake with, and nothing is
/// stored; the same name without a scheme is stored and read back unchanged.
#[tokio::test]
async fn a_user_pool_domain_written_as_a_url_is_refused_by_every_writer_of_a_portal() {
    let emulator = emulator_with_user_pools();
    let (pool_id, client_id) = hosted_pool(&emulator).await;
    // The portal every PATCH row is applied to, created with a name the create accepts: a
    // refused patch has to leave exactly this authorization in place.
    let accepted = cognito_authorization(&pool_id, &client_id, &pool_domain());
    let patched = portal(&emulator, "the portal every patch is applied to", accepted.clone()).await;

    for row in domain_rows() {
        let case = row.case;
        let authorization = cognito_authorization(&pool_id, &client_id, row.user_pool_domain);

        // CreatePortal.
        let (status, created) = control(
            &emulator,
            "POST",
            "/v2/portals",
            Some(json!({
                "authorization": authorization,
                "endpointConfiguration": { "none": {} },
                "portalContent": portal_content("Gated Developer Portal")
            })),
        )
        .await;
        if row.stored {
            assert_eq!(
                status, 201,
                "case {case:?}: CreatePortal must store a domain name, got {status} {created}"
            );
            let portal_id = as_str(&created, "portalId");
            let (read_status, read) = control(
                &emulator,
                "GET",
                &format!("/v2/portals/{portal_id}"),
                None,
            )
            .await;
            assert_eq!(
                read_status, 200,
                "case {case:?}: GetPortal must answer 200, got {read_status} {read}"
            );
            assert_eq!(
                read.get("authorization"),
                Some(&authorization),
                "case {case:?}: GetPortal must read the stored authorization back unchanged, \
                 got {read}"
            );
        } else {
            assert_eq!(
                status, BAD_REQUEST,
                "case {case:?}: CreatePortal must refuse a URL, got {status} {created}"
            );
            assert_eq!(
                error_code(&created),
                BAD_REQUEST_EXCEPTION,
                "case {case:?}: expected {BAD_REQUEST_EXCEPTION}, got {created}"
            );
            assert_eq!(
                as_str(&created, "message"),
                SCHEME_REFUSAL,
                "case {case:?}: expected the fixed refusal sentence, got {created}"
            );
        }

        // UpdatePortal, over a portal that already holds an accepted authorization.
        let (status, updated) = control(
            &emulator,
            "PATCH",
            &format!("/v2/portals/{}", patched.portal_id),
            Some(json!({ "authorization": authorization })),
        )
        .await;
        if row.stored {
            assert_eq!(
                status, 200,
                "case {case:?}: UpdatePortal must store a domain name, got {status} {updated}"
            );
            assert_eq!(
                updated.get("authorization"),
                Some(&authorization),
                "case {case:?}: UpdatePortal must answer with the stored authorization, got \
                 {updated}"
            );
            // Put the accepted authorization back, so each row starts from the same record.
            let (restored, body) = control(
                &emulator,
                "PATCH",
                &format!("/v2/portals/{}", patched.portal_id),
                Some(json!({ "authorization": accepted })),
            )
            .await;
            assert_eq!(
                restored, 200,
                "case {case:?}: restoring the authorization must answer 200, got {restored} \
                 {body}"
            );
        } else {
            assert_eq!(
                status, BAD_REQUEST,
                "case {case:?}: UpdatePortal must refuse a URL, got {status} {updated}"
            );
            assert_eq!(
                as_str(&updated, "message"),
                SCHEME_REFUSAL,
                "case {case:?}: expected the fixed refusal sentence, got {updated}"
            );
            let (read_status, read) = control(
                &emulator,
                "GET",
                &format!("/v2/portals/{}", patched.portal_id),
                None,
            )
            .await;
            assert_eq!(
                read_status, 200,
                "case {case:?}: GetPortal must answer 200, got {read_status} {read}"
            );
            assert_eq!(
                read.get("authorization"),
                Some(&accepted),
                "case {case:?}: a refused patch must store nothing, got {read}"
            );
        }
    }
}

/// RULE 2: the published site of a portal gated by a user pool is served only to a visitor
/// that pool signed in — and the whole flow that admits one runs against the pool itself.
#[tokio::test]
async fn a_published_portal_gated_by_a_user_pool_serves_only_a_visitor_the_pool_signed_in() {
    let emulator = emulator_with_user_pools();
    let (pool_id, client_id) = hosted_pool(&emulator).await;

    // Two portals in one account, differing only in the `Authorization` alternative they
    // carry: the gated one, and the one that "makes your portal publicly accesible on the
    // web".
    let gated = portal(
        &emulator,
        "the gated portal",
        cognito_authorization(&pool_id, &client_id, &pool_domain()),
    )
    .await;
    let open = portal(&emulator, "the public portal", json!({ "none": {} })).await;
    registers_callback(&emulator, &pool_id, &client_id, &gated.url()).await;

    // Nothing is published yet, so neither portal's domain serves anything — the gate is in
    // front of a LIVE publication, and a portal without one has no page to gate.
    let before = fetch(&emulator, &gated.default_domain, "/").await;
    assert_eq!(
        before.status, FORBIDDEN,
        "before the publish: expected {FORBIDDEN}, got {}",
        before.summary()
    );
    assert_eq!(
        message(&before),
        FORBIDDEN_MESSAGE,
        "before the publish: expected the sentence a portal with nothing live refuses with, \
         got {}",
        before.summary()
    );

    published(&emulator, "the gated portal", &gated).await;
    published(&emulator, "the public portal", &open).await;

    // The public portal is served to the very same anonymous visitor: the gate is the
    // portal's `Authorization`, not the publication.
    let public_page = fetch(&emulator, &open.default_domain, "/").await;
    assert_eq!(
        public_page.status, 200,
        "the public portal must serve its page to an anonymous visitor, got {}",
        public_page.summary()
    );
    assert!(
        public_page
            .text
            .contains(&format!("data-portal-id=\"{}\"", open.portal_id)),
        "the public portal must serve its own page, got {}",
        public_page.summary()
    );

    // An anonymous visit to the GATED portal, on each address a client reaches it at, is
    // sent to the pool's hosted authorize endpoint carrying the code grant's parameters.
    let addressings: [(&str, String, String); 2] = [
        (
            "the address the endpoint configuration publishes",
            gated.default_domain.clone(),
            "/".to_string(),
        ),
        (
            "the emulator's own endpoint with the portal id in the path",
            LOCAL_ENDPOINT.to_string(),
            format!("/_aws/portal/{}/", gated.portal_id),
        ),
    ];
    let mut started = String::new();
    for (case, host, path) in &addressings {
        let answer = visit(&emulator, host, path, None).await;
        assert_eq!(
            answer.status, FOUND,
            "case {case:?}: an anonymous visit must be redirected to sign in, got {}",
            answer.summary()
        );
        let locator = location(case, &answer);
        let (redirect_host, redirect_path) = addressed(case, &locator);
        assert_eq!(
            redirect_host,
            pool_domain(),
            "case {case:?}: expected the pool's hosted domain, got {locator:?}"
        );
        assert_eq!(
            redirect_path.split('?').next().unwrap_or_default(),
            "/authorize",
            "case {case:?}: expected the pool's authorize endpoint, got {locator:?}"
        );
        let named: Vec<String> = stated(&locator)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            named,
            vec!["client_id", "redirect_uri", "response_type", "state"],
            "case {case:?}: expected exactly the code grant's parameters, got {locator:?}"
        );
        assert_eq!(
            parameter(&locator, "client_id"),
            client_id,
            "case {case:?}: expected the portal's app client, got {locator:?}"
        );
        assert_eq!(
            parameter(&locator, "response_type"),
            "code",
            "case {case:?}: expected the authorization-code flow, got {locator:?}"
        );
        assert_eq!(
            parameter(&locator, "redirect_uri"),
            gated.url(),
            "case {case:?}: expected the portal's own URL, got {locator:?}"
        );
        // The `state` is the portal's own, and it carries that same URL: a client reading
        // the redirect learns where the grant comes back to.
        let state = parameter(&locator, "state");
        let decoded = {
            use ::base64::Engine as _;
            let bytes = ::base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(&state)
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the state must be base64url, got {state:?} ({error})")
                });
            serde_json::from_slice::<Value>(&bytes).unwrap_or_else(|error| {
                panic!("case {case:?}: the state must be JSON, got {state:?} ({error})")
            })
        };
        assert_eq!(
            decoded.get("redirect_uri").and_then(Value::as_str),
            Some(gated.url().as_str()),
            "case {case:?}: the state must carry the portal's own URL, got {decoded}"
        );
        started = locator;
    }

    // Follow the flow the portal started, at the pool's own hosted pages — the Location the
    // portal answered, VERBATIM, because an address a client is sent to has to be one this
    // emulator serves: the authorization endpoint carries the request to the sign-in page,
    // and the credential completes it.
    let case = "the flow the portal started";
    let to_sign_in = follow(&emulator, case, &started).await;
    assert_eq!(
        to_sign_in.status, FOUND,
        "case {case:?}: the pool must carry the request to its sign-in page, got {}",
        to_sign_in.summary()
    );
    // The sign-in page itself, which is what a browser renders before it submits the form: the
    // credential is submitted echoing the anti-forgery token that page carries.
    let sign_in_page = follow(&emulator, case, &location(case, &to_sign_in)).await;
    assert_eq!(
        sign_in_page.status, 200,
        "case {case:?}: the pool must serve its sign-in page, got {}",
        sign_in_page.summary()
    );
    let form_token = hidden_input(case, &sign_in_page.text, "_csrf");
    let signed_in = submit(
        &emulator,
        case,
        &location(case, &to_sign_in),
        &[
            ("username", USERNAME),
            ("password", PASSWORD),
            ("signInSubmitButton", "Sign in"),
            ("_csrf", &form_token),
        ],
    )
    .await;
    assert_eq!(
        signed_in.status, FOUND,
        "case {case:?}: a completed sign-in must redirect to the portal, got {}",
        signed_in.summary()
    );
    let callback = location(case, &signed_in);
    let code = parameter(&callback, "code");
    assert!(
        !code.is_empty(),
        "case {case:?}: the pool must hand the portal a grant, got {callback:?}"
    );

    // A grant NOTHING issued admits nobody, and the portal keeps serving nobody.
    let forged = format!(
        "https://{}/?code=notagrantatall&state={}",
        gated.default_domain,
        parameter(&started, "state")
    );
    let refused = follow(&emulator, "a grant nothing issued", &forged).await;
    assert_eq!(
        refused.status, FORBIDDEN,
        "a grant nothing issued must admit nobody, got {}",
        refused.summary()
    );

    // The grant the pool issued admits the visitor: the portal records a session, hands it
    // over as a cookie, and sends the browser to its own URL.
    let admitted = follow(&emulator, case, &callback).await;
    assert_eq!(
        admitted.status, FOUND,
        "case {case:?}: the portal must admit the visitor and send it to its own URL, got {}",
        admitted.summary()
    );
    assert_eq!(
        location(case, &admitted),
        gated.url(),
        "case {case:?}: expected the portal's own URL, got {}",
        admitted.summary()
    );
    let set = admitted
        .all_headers("set-cookie")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a session cookie, got {}", admitted.summary()));
    for protection in ["HttpOnly", "Secure", "SameSite=Lax"] {
        assert!(
            set.contains(protection),
            "case {case:?}: the session cookie must carry {protection}, got {set:?}"
        );
    }
    let cookie = set
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();

    // That session is what the page is served to, on either addressing.
    for (case, host, path) in &addressings {
        let page = visit(&emulator, host, path, Some(&cookie)).await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: the signed-in visitor must be served the page, got {}",
            page.summary()
        );
        assert!(
            page.text
                .contains(&format!("data-portal-id=\"{}\"", gated.portal_id)),
            "case {case:?}: expected the gated portal's own page, got {}",
            page.summary()
        );
    }

    // The PREVIEW renders the portal's content too, so the same gate is in front of it: the
    // admitted visitor is served it once the build is ready, and an anonymous visit to the
    // same address is sent through the sign-in.
    let case = "the gated portal's preview";
    let (status, body) = control(
        &emulator,
        "POST",
        &format!("/v2/portals/{}/{PREVIEW_SEGMENT}", gated.portal_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: PreviewPortal must answer 202, got {status} {body}"
    );
    let preview_path = format!("/{PREVIEW_SEGMENT}");
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let page = visit(
            &emulator,
            &gated.default_domain,
            &preview_path,
            Some(&cookie),
        )
        .await;
        if page.status == 200 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the preview was never served to the admitted visitor, last \
             answer {}",
            page.summary()
        );
        tokio::task::yield_now().await;
    }
    let anonymous_preview = visit(&emulator, &gated.default_domain, &preview_path, None).await;
    assert_eq!(
        anonymous_preview.status, FOUND,
        "case {case:?}: an anonymous visit to the preview must be sent to sign in, got {}",
        anonymous_preview.summary()
    );

    // And nothing else is: a session nothing issued, and the grant that has already been
    // spent, each send the visitor back through the flow or admit nobody.
    let forged_session = visit(
        &emulator,
        &gated.default_domain,
        "/",
        Some("apigw-portal-session=0000000000000000"),
    )
    .await;
    assert_eq!(
        forged_session.status, FOUND,
        "a session nothing issued must not be admitted, got {}",
        forged_session.summary()
    );
    let replayed = follow(&emulator, "a grant already spent", &callback).await;
    assert_eq!(
        replayed.status, FORBIDDEN,
        "a grant may be exchanged once, got {}",
        replayed.summary()
    );

    // A session is a session of the portal's CURRENT configuration: repointing the portal at
    // another app client of the same pool stops admitting the visitor that signed in under
    // the superseded one, and sends it through the flow the portal names now.
    let case = "a session of a superseded configuration";
    let other_client = cognito(
        &emulator,
        "CreateUserPoolClient",
        json!({
            "UserPoolId": pool_id,
            "ClientName": "another-portals-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            "CallbackURLs": [gated.url()],
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid"],
            "AllowedOAuthFlowsUserPoolClient": true,
        }),
    )
    .await;
    let other_client_id = other_client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ClientId, got {other_client}"))
        .to_string();
    let (status, patched) = control(
        &emulator,
        "PATCH",
        &format!("/v2/portals/{}", gated.portal_id),
        Some(json!({
            "authorization": cognito_authorization(&pool_id, &other_client_id, &pool_domain())
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdatePortal must answer 200, got {status} {patched}"
    );
    let superseded = visit(&emulator, &gated.default_domain, "/", Some(&cookie)).await;
    assert_eq!(
        superseded.status, FOUND,
        "case {case:?}: the superseded session must not be admitted, got {}",
        superseded.summary()
    );
    assert_eq!(
        parameter(&location(case, &superseded), "client_id"),
        other_client_id,
        "case {case:?}: the visitor must be sent through the app client the portal names \
         now, got {}",
        superseded.summary()
    );

    // A session is no way around the publication: once `DisablePortal` has taken the site
    // down, the admitted visitor is served nothing either.
    disabled(&emulator, "the gated portal", &gated, &cookie).await;
    let page = visit(&emulator, &gated.default_domain, "/", Some(&cookie)).await;
    assert_eq!(
        page.status, FORBIDDEN,
        "a disabled portal must serve nothing to an admitted visitor, got {}",
        page.summary()
    );
}
