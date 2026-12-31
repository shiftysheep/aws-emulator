// SPDX-License-Identifier: CC0-1.0

//! The address a portal GATED BY A USER POOL publishes is an address this emulator itself
//! serves, and the anonymous visitor that really dials it is sent to the pool's hosted
//! sign-in with that very address as the callback the grant comes back to.
//!
//! The rule, one level above the recorded case (one portal created with a `CognitoConfig`
//! whose published `portalDefaultDomainName` was then registered as the app client's
//! `CallbackURLs` and dialled anonymously):
//!
//! > `EndpointConfigurationResponse$PortalDefaultDomainName` is "the portal default domain
//! > name. This domain name is generated and managed by API Gateway", `@required` beside
//! > `PortalDomainHostedZoneId` and typed `__stringMin3Max256`
//! > (`smithy_query(query="shape", shape="EndpointConfigurationResponse")`): it is the ONE
//! > address a consumer of the portal is handed — and the callback an account registers on
//! > the pool's app client — so every reader of a portal publishes the `host:port` of a
//! > socket THIS emulator serves that portal's site on, whatever the portal's
//! > `Authorization` is, settled once by the create and reported unchanged by `GetPortal`;
//! > and a request really dialled at that address is answered BY this service — the refusal
//! > a site with nothing live earns while the portal publishes nothing, and, once its
//! > publication is live, the `302` to the hosted `/authorize` endpoint of the pool the
//! > portal names, carrying `redirect_uri` = `https://` and that same published value.
//!
//! The rows span what the rule generalises over: the endpoint the control-plane calls are
//! addressed at (a loopback literal with a port, the loopback NAME with a port, one of AWS's
//! own hosts), the Region they are signed for, the `EndpointConfiguration` alternative the
//! create names (API Gateway's own default domain and a domain the account brought with its
//! certificate) and the form the pool's hosted domain is written in (the prefix domain
//! Amazon Cognito generates and a custom hosted-UI domain). The recorded case is the first
//! row.
//!
//! Every probe here is a REAL connection to the address the portal published — nothing is
//! addressed through this emulator's front door — because a value that passes every
//! in-process check and is still not an address this machine serves is exactly the defect
//! this pins. Who is admitted once the pool has signed a visitor in is
//! `portal_cognito_sign_in`'s rule; nothing here is timed, every wait is for the CONDITION
//! the address reports.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call_at_host, emulator};
use crate::portal_cognito_sign_in::parameter;
use crate::portal_hosted_zone::hosted_zone_id;
use crate::portal_lifecycle::{
    assert_announced_default_domain, assert_dialable_domain, brought_domain_in,
    default_domain_name, portal_content,
};
use crate::published_invoke_socket_front_door::{request, Answered};

/// The statuses the published address answers with: the refusal a site with nothing live
/// earns, and the redirect that starts the authorization-code flow (RFC 6749 §4.1.2 answers
/// an authorization request with exactly this one).
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";
const FOUND: u16 = 302;

/// The path of the hosted authorization endpoint of a user pool, which is where the portal
/// sends a visitor that carries no session.
const AUTHORIZE_PATH: &str = "/authorize";

/// The parameters the authorization-code grant is requested with (RFC 6749 §4.1.1).
const CLIENT_ID: &str = "client_id";
const REDIRECT_URI: &str = "redirect_uri";
const RESPONSE_TYPE: &str = "response_type";
const STATE: &str = "state";

/// The `response_type` of that flow, the one a portal's app client is configured for.
const CODE: &str = "code";

/// How long a wait for a CONDITION the published address reports may run before a case gives
/// up. Generous on purpose: what is asserted is that the condition HOLDS, so a loaded host
/// only takes longer to show it.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking the published address again. It bounds nothing a case
/// asserts — [`CONDITION_DEADLINE`] is the only bound — and keeps a case that will never hold
/// from opening a connection per spin.
const PROBE_INTERVAL: Duration = Duration::from_millis(25);

/// One row: where the control-plane calls are addressed, the Region they are signed for, the
/// `EndpointConfiguration` the create names and the hosted domain of the pool the portal is
/// gated by.
struct Row {
    case: &'static str,
    host: &'static str,
    region: &'static str,
    /// The `endpointConfiguration` the create carries, built for the row's Region.
    endpoint_configuration: fn(&str) -> Value,
    /// The pool's hosted domain, as `CognitoConfig$UserPoolDomain` carries it — a domain
    /// NAME, since a value written as a URL names no domain.
    user_pool_domain: &'static str,
    /// The app client the portal names, so the redirect of one row cannot be the redirect of
    /// another.
    app_client_id: &'static str,
}

/// API Gateway's own default domain: the `None` alternative of `EndpointConfigurationRequest`.
fn api_gateway_domain(_region: &str) -> Value {
    json!({ "none": {} })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded case: a portal on API Gateway's default domain, gated by a \
                   pool on its generated prefix domain",
            host: "127.0.0.1:9297",
            region: "us-west-2",
            endpoint_configuration: api_gateway_domain,
            // "A prefix value of myprefix for a user pool in the us-east-1 Region results in
            // a domain of myprefix.auth.us-east-1.amazoncognito.com"
            // (`CreateUserPoolDomain$Domain` in the user pools model).
            user_pool_domain: "portal-users.auth.us-west-2.amazoncognito.com",
            app_client_id: "1h57kf5cpq17m0eml12eqemjq1",
        },
        Row {
            case: "a portal created through the loopback NAME in another Region, gated by a \
                   pool on a custom hosted-UI domain",
            host: "localhost:41887",
            region: "eu-west-1",
            endpoint_configuration: api_gateway_domain,
            user_pool_domain: "auth.developer.example.com",
            app_client_id: "2m83pf9cqr28n1fnm23frfnkr2",
        },
        Row {
            case: "a portal that brought its own domain, created through one of AWS's own \
                   hosts",
            host: "apigateway.ap-southeast-2.amazonaws.com",
            region: "ap-southeast-2",
            endpoint_configuration: brought_domain_in,
            user_pool_domain: "developer-portal.auth.ap-southeast-2.amazoncognito.com",
            app_client_id: "3n94qg0drs39o2gon34gsgols3",
        },
    ]
}

/// One control-plane call of `row`, addressed at the endpoint that row's client reached.
async fn control(
    emulator: &MultiServiceRouter,
    row: &Row,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    call_at_host(emulator, row.host, row.region, method, path, body).await
}

/// The `Authorization` of `row`: the `CognitoConfig` alternative, every member of which is
/// required (`smithy_query(query="shape", shape="CognitoConfig")`).
fn cognito_authorization(row: &Row) -> Value {
    json!({
        "cognitoConfig": {
            "appClientId": row.app_client_id,
            "userPoolArn": format!(
                "arn:aws:cognito-idp:{}:000000000000:userpool/{}_portaL1",
                row.region, row.region
            ),
            "userPoolDomain": row.user_pool_domain
        }
    })
}

/// One REAL anonymous request to the address the portal published, stating that address as
/// its `Host` — the request a consumer of the portal makes.
async fn visit(case: &str, published: &str) -> Answered {
    request(case, published, "GET", "/", published, &[]).await
}

/// Wait until the published address stops answering the refusal a site with nothing live
/// earns: a publish only STARTS the build this service then carries out, so the wait is for
/// the CONDITION the address reports rather than for a span of time.
async fn until_live(case: &str, published: &str) -> Answered {
    let deadline = std::time::Instant::now() + CONDITION_DEADLINE;
    loop {
        let answer = visit(case, published).await;
        if answer.status != FORBIDDEN {
            return answer;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the published address {published:?} never served the portal's \
             publication, last answer {answer:?}"
        );
        tokio::time::sleep(PROBE_INTERVAL).await;
    }
}

/// The locator one answer redirects to, asserted to redirect at all.
fn location(case: &str, answer: &Answered) -> String {
    let location = answer.field("location").unwrap_or_default().to_string();
    assert!(
        !location.is_empty(),
        "case {case:?}: expected the answer to carry the locator it redirects to, got {answer:?}"
    );
    location
}

/// RULE: the address a Cognito-gated portal publishes is one THIS emulator serves — reported
/// unchanged by `GetPortal` — and an anonymous visitor that dials it is refused while the
/// portal publishes nothing and redirected to the pool's hosted sign-in, with that same
/// address as the `redirect_uri`, once its publication is live.
#[tokio::test(flavor = "multi_thread")]
async fn a_cognito_gated_portal_publishes_an_address_this_emulator_redirects_a_visitor_at() {
    for row in rows() {
        let case = row.case;
        let emulator = emulator();

        let (status, created) = control(
            &emulator,
            &row,
            "POST",
            "/v2/portals",
            Some(json!({
                "authorization": cognito_authorization(&row),
                "endpointConfiguration": (row.endpoint_configuration)(row.region),
                "portalContent": portal_content("Cognito Gated Portal")
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreatePortal, got {status} {created}"
        );
        let portal_id = as_str(&created, "portalId");
        let published = default_domain_name(case, &created);

        // What the create published is an address of this emulator's OWN: the `host:port` of
        // a socket a client of this machine dials, written with no scheme and no path.
        assert_announced_default_domain(case, &published, &portal_id);
        let port = assert_dialable_domain(
            &format!("{case}: the address CreatePortal published"),
            &published,
        );
        assert!(
            port > 0,
            "case {case:?}: expected the published address {published:?} to name a port"
        );
        let zone = hosted_zone_id(case, &created);

        // The reader a consumer that did not make the create has reports the very same
        // address and the very same hosted zone beside it: the pair is settled once, by the
        // create, so the callback an account registers on the app client stays the address
        // the portal is served at.
        let (status, read) =
            control(&emulator, &row, "GET", &format!("/v2/portals/{portal_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetPortal, got {status} {read}"
        );
        assert_eq!(
            default_domain_name(case, &read),
            published,
            "case {case:?}: expected GetPortal to publish the created portal's address, got \
             {read}"
        );
        assert_eq!(
            hosted_zone_id(case, &read),
            zone,
            "case {case:?}: expected GetPortal to report the hosted zone the create settled, \
             got {read}"
        );

        // A real connection to that address is answered BY this service even before anything
        // is published there — the refusal a site with nothing live earns, never the front
        // door's answer for a request no service claimed.
        let answer = visit(&format!("{case}: before the first publish"), &published).await;
        assert_eq!(
            answer.status, FORBIDDEN,
            "case {case:?}: expected {FORBIDDEN} from the published address before a publish, \
             got {answer:?}"
        );
        assert_eq!(
            answer.message(),
            FORBIDDEN_MESSAGE,
            "case {case:?}: expected the sentence this service refuses an unserved site with, \
             got {answer:?}"
        );

        let (status, body) = control(
            &emulator,
            &row,
            "POST",
            &format!("/v2/portals/{portal_id}/publish"),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from PublishPortal, got {status} {body}"
        );

        // Once the publication is live, the anonymous visitor is sent to the hosted sign-in
        // of the pool the portal names, with the portal's own published URL as the address
        // the grant comes back to.
        let answer = until_live(case, &published).await;
        assert_eq!(
            answer.status, FOUND,
            "case {case:?}: expected {FOUND} for an anonymous visit to a gated portal, got \
             {answer:?}"
        );
        let location = location(case, &answer);
        let (endpoint, _) = location
            .split_once('?')
            .unwrap_or_else(|| panic!("case {case:?}: no query in {location:?}"));
        assert_eq!(
            endpoint,
            format!("https://{}{AUTHORIZE_PATH}", row.user_pool_domain),
            "case {case:?}: expected the hosted authorize endpoint of the pool the portal \
             names, got {location:?}"
        );
        assert_eq!(
            parameter(&location, CLIENT_ID),
            row.app_client_id,
            "case {case:?}: expected the portal's own app client, got {location:?}"
        );
        assert_eq!(
            parameter(&location, RESPONSE_TYPE),
            CODE,
            "case {case:?}: expected the authorization-code flow, got {location:?}"
        );
        assert_eq!(
            parameter(&location, REDIRECT_URI),
            format!("https://{published}"),
            "case {case:?}: expected the portal's own published URL as the callback, got \
             {location:?}"
        );
        assert!(
            !parameter(&location, STATE).is_empty(),
            "case {case:?}: expected the flow to carry a state of the portal's own, got \
             {location:?}"
        );
    }
}
