// SPDX-License-Identifier: CC0-1.0

//! A consumer handed NOTHING but `endpointConfiguration.portalDefaultDomainName` reaches the
//! portal's website at that address alone.
//!
//! The rule, one level above the recorded cases (a publish/disable probe and an end-to-end
//! portal-product publish flow, each of which read the member out of `CreatePortal`/`GetPortal`
//! and fetched `https://{value}/` without reading any other member):
//!
//! > `EndpointConfigurationResponse$PortalDefaultDomainName` is "the portal default domain name.
//! > This domain name is generated and managed by API Gateway", `@required` and typed
//! > `__stringMin3Max256`
//! > (`smithy_query(query="shape",shape="EndpointConfigurationResponse")`).
//! > The service MINTS it, and what a consumer does with it is DIAL it and fetch the site —
//! > so it is the address this emulator ANSWERS that portal's site at, and nothing
//! > else has to be read to reach the site. What is served there follows the portal's own
//! > publication and nothing else: refused while the portal has published nothing, the portal's
//! > own page once `PublishPortal` (POST `/v2/portals/{PortalId}/publish`, 202) has driven
//! > `PublishStatus` to `PUBLISHED`, and refused again — on every later probe — once
//! > `DisablePortal` (DELETE `/v2/portals/{PortalId}/publish`, 204) has driven it to `DISABLED`.
//!
//! What this pins that the suites beside it do not — `portal_default_domain_is_fetched_as_announced`
//! and `portal_default_domain_is_dialable` each take the address to dial from a URL-typed member
//! the portal also reports, so neither can tell an announced value that is served from one that
//! merely accompanies a served address: the client here reads that ONE member, checks it
//! against the socket the service holds for this portal — read out of the SHARED ENGINE, where
//! the handle keeping it open lives — and states THAT value as the `Host` of every probe. So a
//! case fails on the ADDRESS when no socket of this emulator answers that portal, and on the
//! ANSWER when the announced address is not one this service serves the portal's site at. Each
//! probe is a
//! REAL connection, never a call through this emulator's front door. The shared readings of the
//! member (its form, and the request a portal that brought its own domain is created with) are
//! this crate's own (`portal_lifecycle`), so this suite states only what is new.
//!
//! The rows span what the rule generalises over: the endpoint the control-plane client reached
//! this emulator at (a loopback literal with a port, the loopback name with a port, one of AWS's
//! own hosts), the Region the calls are signed for, and the `EndpointConfiguration` alternative
//! the create names (API Gateway's own default domain, and a domain the account brought with the
//! certificate that covers it). The recorded cases are the first row. Every row's
//! `Authorization` is the `None` alternative, the one that "makes your portal publicly accesible
//! on the web" — WHO a published site is served to is `portal_cognito_sign_in`'s rule.
//!
//! Nothing here is timed: a publish and a disable each only START the build the service then
//! carries out, so every wait is for the CONDITION the control plane reports or the address
//! answers, bounded only so a case that will never hold cannot hang the suite.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call_at_host, emulator_with_engine};
use crate::portal_lifecycle::{
    assert_announced_default_domain, brought_domain_in, default_domain_name, portal_content,
};
use crate::published_invoke_socket_front_door::{request, Answered};

/// The statuses the announced address answers with: the portal's own page, and the refusal a
/// site with nothing live earns.
const SERVED: u16 = 200;
const FORBIDDEN: u16 = 403;

/// The sentence this service's data planes word that refusal with.
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The terminal `PublishStatus` values a row waits for
/// (`smithy_query(query="shape",shape="PublishStatus")`).
const PUBLISHED: &str = "PUBLISHED";
const DISABLED: &str = "DISABLED";

/// How long a wait for a condition may run before a case gives up. Generous on purpose: what is
/// asserted is that the condition HOLDS, so a loaded host only takes longer to show it.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again. It bounds nothing a case asserts —
/// [`CONDITION_DEADLINE`] is the only bound.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How many times a row probes the announced address after the portal reports `DISABLED`: a
/// revocation of public access HOLDS, so every probe after it is refused, not just the first.
const PROBES_AFTER_DISABLE: usize = 3;

/// One row: the endpoint the row's control-plane calls are addressed at, the Region they are
/// signed for, and the `CreatePortal` request the portal is created with.
struct Row {
    case: &'static str,
    host: &'static str,
    region: &'static str,
    request: fn(&str) -> Value,
}

/// A portal on API Gateway's own default domain: the alternative that brings nothing.
fn default_domain_portal(_region: &str) -> Value {
    json!({
        "authorization": { "none": {} },
        "endpointConfiguration": { "none": {} },
        "portalContent": portal_content("Announced Address Portal")
    })
}

/// A portal that brought a domain of its own with the certificate that covers it: the other
/// alternative of the endpoint union — the one this crate's suites share
/// (`portal_lifecycle::brought_domain_in`) — which changes nothing about the address this
/// emulator answers the portal's site at.
fn brought_domain_portal(region: &str) -> Value {
    json!({
        "authorization": { "none": {} },
        "endpointConfiguration": brought_domain_in(region),
        "portalContent": portal_content("Brought Domain Announced Address Portal")
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded probes: a portal on API Gateway's default domain, created \
                   through the emulator's loopback endpoint",
            host: "127.0.0.1:34933",
            region: "us-west-2",
            request: default_domain_portal,
        },
        Row {
            case: "a portal created through the loopback NAME in another Region",
            host: "localhost:38059",
            region: "eu-west-1",
            request: default_domain_portal,
        },
        Row {
            case: "a portal that brought its own domain, created through one of AWS's own hosts",
            host: "apigateway.ap-southeast-2.amazonaws.com",
            region: "ap-southeast-2",
            request: brought_domain_portal,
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

/// The `portalDefaultDomainName` one body reporting a portal announces, read through the
/// accessor every suite asserting on this member shares
/// (`portal_lifecycle::default_domain_name`) and asserted to be announced at all: the member is
/// `@required` on `EndpointConfigurationResponse`.
fn announced(case: &str, source: &str, body: &Value) -> String {
    let value = default_domain_name(case, body);
    assert!(
        !value.is_empty(),
        "case {case:?}: {source} must announce a portalDefaultDomainName, got {body}"
    );
    value
}

/// The `host:port` of the socket this emulator opened for the portal `portal_id`, read out of
/// the SHARED ENGINE's own store — where the handle that keeps that socket open is held.
///
/// It is what the announced value IS: the member publishes the portal's own endpoint, so the
/// address a consumer holding that value opens a connection to is the
/// socket the service holds for that portal.
fn served_portal_authority(engine: &Arc<engine::InMemoryEngine>, portal_id: &str) -> String {
    let state = service_com_amazonaws_apigatewayv2_apigatewayv2::state::service_state(&**engine)
        .expect("the engine carries this service's store");
    let store = state.lock();
    store
        .portal_transport
        .authority(portal_id)
        .unwrap_or_else(|| panic!("expected a socket to be open for portal {portal_id}"))
}

/// The address a consumer holding only `announced` OPENS A CONNECTION to.
///
/// The announced value IS the portal's own endpoint, so what a
/// consumer dials is read back as the socket the service
/// holds for this portal, out of its own store. An announced value that names another
/// portal, or a socket no portal of this account answers on, is the defect this suite exists
/// for. The form is asserted by the accessor this crate's suites share
/// (`portal_lifecycle::assert_announced_default_domain`): the `host:port` this emulator serves
/// that portal's site at.
fn dialled_address(
    case: &str,
    engine: &Arc<engine::InMemoryEngine>,
    portal_id: &str,
    announced: &str,
) -> String {
    assert_announced_default_domain(case, announced, portal_id);
    let authority = served_portal_authority(engine, portal_id);
    assert_eq!(
        announced, authority,
        "case {case:?}: expected portal {portal_id} to announce the address this emulator \
         serves its site at, got {announced:?}"
    );
    authority
}

/// `GET /` over a real connection to `dialled`, carrying the announced default domain as the
/// request's `Host` — the request a consumer of the member makes.
async fn probe(case: &str, dialled: &str, announced_host: &str) -> Answered {
    request(case, dialled, "GET", "/", announced_host, &[]).await
}

/// Probe the announced address until the answer satisfies `holds`, and answer what it then
/// answered.
///
/// The wait is for the CONDITION — a publish only STARTS the build the service carries out — so
/// a fast host and a loaded one observe the same outcome.
async fn probe_until(
    case: &str,
    dialled: &str,
    announced_host: &str,
    wanted: &str,
    holds: impl Fn(&Answered) -> bool,
) -> Answered {
    let deadline = std::time::Instant::now() + CONDITION_DEADLINE;
    loop {
        let answered = probe(case, dialled, announced_host).await;
        if holds(&answered) {
            return answered;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: {announced_host} never answered {wanted}, last answer {} {}",
            answered.status,
            answered.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `PublishStatus` the portal reports now, read through `GetPortal` — the reader a consumer
/// of the portal has.
async fn publish_status(
    emulator: &MultiServiceRouter,
    row: &Row,
    portal_id: &str,
) -> (String, Value) {
    let case = row.case;
    let (status, read) =
        control(emulator, row, "GET", &format!("/v2/portals/{portal_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetPortal, got {status} {read}"
    );
    (as_str(&read, "publishStatus"), read)
}

/// Wait until `GetPortal` reports `wanted` as the portal's `PublishStatus`, and answer the body
/// that reported it.
async fn until_publish_status(
    emulator: &MultiServiceRouter,
    row: &Row,
    portal_id: &str,
    wanted: &str,
) -> Value {
    let case = row.case;
    let deadline = std::time::Instant::now() + CONDITION_DEADLINE;
    loop {
        let (reported, read) = publish_status(emulator, row, portal_id).await;
        if reported == wanted {
            return read;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: {portal_id} never reported {wanted}, last read {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Assert one answer is the refusal a site with nothing live earns — and never the front door's
/// answer for a request no service claimed, which would mean nothing served the address at all.
fn assert_refused(case: &str, answered: &Answered) {
    assert_eq!(
        answered.status, FORBIDDEN,
        "case {case:?}: expected {FORBIDDEN} from the announced address, got {} {}",
        answered.status, answered.body
    );
    assert_eq!(
        answered.message(),
        FORBIDDEN_MESSAGE,
        "case {case:?}: expected the sentence this service refuses an unserved site with, got {}",
        answered.body
    );
}

/// RULE: the announced default domain is an address this emulator serves the portal's site at, so
/// a consumer that read that ONE member and dialled it is refused while the portal has published
/// nothing, served the portal's own page once the publish has settled, and refused again on every
/// probe once `DisablePortal` has revoked it.
#[tokio::test(flavor = "multi_thread")]
async fn the_one_announced_address_serves_the_site_only_while_the_portal_is_published() {
    for row in rows() {
        let case = row.case;
        let (emulator, engine) = emulator_with_engine();

        let (status, created) = control(
            &emulator,
            &row,
            "POST",
            "/v2/portals",
            Some((row.request)(row.region)),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreatePortal, got {status} {created}"
        );
        let portal_id = as_str(&created, "portalId");
        let published = announced(case, "CreatePortal", &created);

        // The reader a consumer that did not make the create has announces the SAME address, so
        // what is probed below is the one address every client of this portal is handed; and a
        // portal nothing has published reports itself disabled.
        let (reported, read) = publish_status(&emulator, &row, &portal_id).await;
        assert_eq!(
            announced(case, "GetPortal", &read),
            published,
            "case {case:?}: expected GetPortal to announce the created portal's address, got {read}"
        );
        assert_eq!(
            reported, DISABLED,
            "case {case:?}: expected a portal nothing has published to report {DISABLED}, got \
             {read}"
        );

        // Nothing but that member is read from here on: the address it names is the socket this
        // emulator holds for the portal, and it answers the refusal a site with nothing live
        // earns — an answer OF this service rather than silence.
        let dialled = dialled_address(case, &engine, &portal_id, &published);
        assert_refused(
            &format!("{case}: before the first publish"),
            &probe(case, &dialled, &published).await,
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

        // Once the publish has settled, that same address serves the page built for THIS portal.
        until_publish_status(&emulator, &row, &portal_id, PUBLISHED).await;
        let answered = probe_until(case, &dialled, &published, "the portal's page", |answered| {
            answered.status == SERVED
        })
        .await;
        assert!(
            answered
                .body
                .contains(&format!("data-portal-id=\"{portal_id}\"")),
            "case {case:?}: the page served for {published} must name the portal it was built \
             for, got {}",
            answered.body
        );

        let (status, body) = control(
            &emulator,
            &row,
            "DELETE",
            &format!("/v2/portals/{portal_id}/publish"),
            None,
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected 204 from DisablePortal, got {status} {body}"
        );

        // A revocation of public access holds from the instant it is accepted, and keeps
        // holding: the probe straight after the disable, and every probe once the portal reports
        // DISABLED, is refused rather than served.
        assert_refused(
            &format!("{case}: straight after the disable"),
            &probe(case, &dialled, &published).await,
        );
        until_publish_status(&emulator, &row, &portal_id, DISABLED).await;
        for attempt in 0..PROBES_AFTER_DISABLE {
            assert_refused(
                &format!("{case}: probe {attempt} after the portal reported {DISABLED}"),
                &probe(case, &dialled, &published).await,
            );
        }
    }
}
