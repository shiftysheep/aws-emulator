// SPDX-License-Identifier: CC0-1.0

//! The value of the default domain a portal publishes, on every operation that reports a
//! portal.
//!
//! (What is asserted HERE is that every reader reports the one value the create settled, that
//! the value is the ADDRESS this emulator serves that portal's site at, and that this service
//! answers for the NAME announced beside it — both by recording that name engine-wide as an
//! address this emulator answers at and by serving the portal's site to a request that states
//! it; what the name is composed of is `portal_read_and_update_publish_a_domain_name`'s subject,
//! and that a consumer reaches the site through the published value is
//! `portal_default_domain_is_dialable`'s.)
//!
//! The rule, one level above the recorded cases that filed the issue (a `CreatePortal`, a
//! `GetPortal` and an `UpdatePortal` whose `endpointConfiguration.portalDefaultDomainName` was
//! asserted by shape rather than by value, and a published portal whose announced address no
//! client could reach):
//!
//! > `EndpointConfigurationResponse$PortalDefaultDomainName` is "the portal default domain
//! > name. This domain name is generated and managed by API Gateway", typed
//! > `__stringMin3Max256`
//! > (`smithy_query(query="shape",shape="EndpointConfigurationResponse")`), and it is the one
//! > domain a consumer of the portal addresses its site by, so this emulator fills it with the
//! > ADDRESS it serves that site at — the `host:port` of the socket the core opened for the
//! > portal — and never with a name no resolver of this machine answers for. It carries no
//! > scheme, no userinfo and no path, because what a consumer does with it is reach the site.
//! > The NAME API Gateway generates for the portal is announced BESIDE that address: this
//! > service claims it host-style and records it as an address this emulator answers at, and it
//! > is what the member falls back to for a portal this emulator could open no socket for.
//! > The published value is settled ONCE, by the create, so every
//! > operation that reports the portal reports that one value and no later caller's endpoint
//! > moves it; and this service ANSWERS for it, so a request addressed there is refused while
//! > the portal has nothing live and is served the portal's page once a publish has settled.
//! > The URL-typed members that send a client to the site (`Preview$PreviewUrl`, asserted by
//! > `announced_addresses_are_dialable` and `portal_published_address`) are built over that
//! > same address, with the scheme and path a URL needs.
//!
//! The rows span what the rule generalises over: the endpoint the create was addressed at
//! (this service's own AWS host, the emulator's own endpoint as an IP literal with and without
//! a port, a loopback name with a port), the Region the calls are signed for, the
//! `EndpointConfigurationRequest` alternative the portal is created with (API Gateway's
//! default domain and a domain the account brought with its certificate), and the patch an
//! `UpdatePortal` carries (content only, an endpoint configuration rewritten to the default
//! domain, and one that brings a domain of the account's own) — the patches being the paths
//! that rebuild the member.
//!
//! Nothing here depends on what the HOST grants this process at that instant. The socket the
//! core holds for the portal is read back from the service's OWN store to state that the
//! published value IS that authority — so the suite asserts neither the port number the
//! operating system happened to assign nor that a socket could be opened at all: a portal this
//! emulator could open no socket for publishes the name generated for it, which the second test
//! drives deliberately, on a runtime that can bind
//! nothing. Nothing is timed, and nothing reads the clock.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call_at_host, emulator_with_engine};
use crate::portal_data_plane::{
    fetch, fetch_path_until_served, refused, served, FORBIDDEN, FORBIDDEN_MESSAGE,
};
use crate::portal_lifecycle::{
    assert_announced_default_domain, assert_generated_domain_name, portal_content,
};

/// The service recorded as answering at an address this emulator published: this service's own
/// signing name, the key this emulator's front door routes a request to such an address by —
/// the crate's own constant, so the expectation reads the spelling the handlers record.
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::ARN_SERVICE;

/// One row: where the calls are addressed, the Region they are signed for, and the domain
/// configuration the portal is created with.
struct Row {
    case: &'static str,
    /// The `Host` every control-plane call of the row carries — the endpoint this client
    /// reached the emulator at.
    host: &'static str,
    region: &'static str,
    /// The request's `endpointConfiguration`.
    endpoint_configuration: fn(&str) -> Value,
}

/// API Gateway's own generated domain: the alternative that brings nothing.
fn default_domain(_region: &str) -> Value {
    json!({ "none": {} })
}

/// A domain the account brought with the certificate it is served under: the other
/// alternative, whose two `AcmManaged` members are both required.
fn brought_domain(region: &str) -> Value {
    json!({
        "acmManaged": {
            "domainName": "developers.example.com",
            "certificateArn": format!(
                "arn:aws:acm:{region}:000000000000:certificate/\
                 11111111-2222-3333-4444-555555555555"
            )
        }
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a client configured with the emulator's loopback endpoint, default domain",
            host: "127.0.0.1:43511",
            region: "us-west-2",
            endpoint_configuration: default_domain,
        },
        Row {
            case: "the same endpoint named by its loopback NAME, and a brought domain",
            host: "localhost:9297",
            region: "eu-west-1",
            endpoint_configuration: brought_domain,
        },
        Row {
            case: "the emulator's own endpoint as an IP literal with no port",
            host: "127.0.0.1",
            region: "ap-southeast-2",
            endpoint_configuration: default_domain,
        },
        Row {
            case: "a client that resolves AWS's own hosts: this service's endpoint host",
            host: "apigateway.eu-north-1.amazonaws.com",
            region: "eu-north-1",
            endpoint_configuration: brought_domain,
        },
    ]
}

/// The `portalDefaultDomainName` a body reporting a portal carries.
fn published_name(case: &str, source: &str, body: &Value) -> String {
    let endpoint = body
        .get("endpointConfiguration")
        .cloned()
        .unwrap_or(Value::Null);
    let name = as_str(&endpoint, "portalDefaultDomainName");
    assert!(
        !name.is_empty(),
        "case {case:?}: {source} must report a portalDefaultDomainName, got {body}"
    );
    name
}

/// The `host:port` of the socket this emulator opened for the portal `portal_id`, read out of
/// the SHARED ENGINE's own store — where the handle that keeps that socket open is held — and
/// `None` for a portal this emulator could open NO socket for.
///
/// It is the ADDRESS the settled value IS, read here so the suite can state that the member
/// carries the address this emulator really answers that portal at rather than a value composed
/// beside it (`crate::portal_published_address` reads it the same way, for a case that dials
/// it).
fn served_portal_authority(
    engine: &Arc<engine::InMemoryEngine>,
    portal_id: &str,
) -> Option<String> {
    let state = service_com_amazonaws_apigatewayv2_apigatewayv2::state::service_state(&**engine)
        .expect("the engine carries this service's store");
    let store = state.lock();
    store.portal_transport.authority(portal_id)
}

/// Assert `published` is the address this emulator SERVES the portal `portal_id`'s site at —
/// the socket the core opened for it, read back from the service's own state — and, for a
/// portal this emulator could open no socket for, the NAME generated for that portal in
/// `region`.
///
/// This is the precise defect the suite exists for, stated as an equality against the service's
/// own state: the value names the portal's own endpoint, so one endpoint serving two portals
/// publishes two addresses, the control-plane endpoint a client is configured with is no
/// portal's domain, and the `host:port` the socket landed on is the value of the member rather
/// than a name that merely stands for it.
fn assert_published_is_the_served_address(
    case: &str,
    engine: &Arc<engine::InMemoryEngine>,
    portal_id: &str,
    region: &str,
    published: &str,
) {
    match served_portal_authority(engine, portal_id) {
        Some(authority) => {
            assert_announced_default_domain(case, published, portal_id);
            assert_eq!(
                published, authority,
                "case {case:?}: expected the address this emulator serves portal {portal_id}'s \
                 site at, got {published:?}"
            );
        }
        // No socket could be opened for this portal, so there is no address of this process to
        // publish and the generated name is what the member falls back to.
        None => assert_generated_domain_name(case, published, portal_id, region),
    }
}

/// Create one portal for `row` and answer `(portal id, the created body)`.
async fn portal_of_row(emulator: &MultiServiceRouter, row: &Row) -> (String, Value) {
    let (status, created) = call_at_host(
        emulator,
        row.host,
        row.region,
        "POST",
        "/v2/portals",
        Some(json!({
            "authorization": { "none": {} },
            "endpointConfiguration": (row.endpoint_configuration)(row.region),
            "portalContent": portal_content("Domain Form Portal")
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {:?}: expected 201 from CreatePortal, got {status} {created}",
        row.case
    );
    (as_str(&created, "portalId"), created)
}

/// The patches an `UpdatePortal` of a row carries, each named for the failure message: the
/// member is the service's, so none of them moves it.
fn patches(region: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "a patch that touches only the portal's content",
            json!({ "portalContent": portal_content("Renamed Domain Form Portal") }),
        ),
        (
            "a patch that rewrites the endpoint configuration to the default domain",
            json!({
                "endpointConfiguration": { "none": {} },
                "portalContent": portal_content("Default Domain Again")
            }),
        ),
        (
            "a patch that brings a domain of the account's own",
            json!({ "endpointConfiguration": brought_domain(region) }),
        ),
    ]
}

/// RULE: every reader of a portal reports the one default domain this service settled for it,
/// whatever endpoint the calls are addressed at and whatever a patch rewrites around it.
#[tokio::test]
async fn every_portal_reader_reports_the_announced_default_domain() {
    for row in rows() {
        let (emulator, engine) = emulator_with_engine();
        every_reader_reports_the_settled_address(&emulator, &engine, &row).await;
    }
}

/// The same RULE on an emulator that can open NO socket for a portal — the runtime driven here
/// has no IO driver, which is what a host that embeds this emulator may hand a request, so
/// nothing can be bound at all: every reader still reports the ONE value the create settled,
/// which is then the name generated for that portal.
///
/// It is what makes the equality above independent of the host: the branch a loaded host can
/// force is driven deliberately here rather than observed by accident there. Nothing is timed —
/// the runtime only decides whether a socket can exist.
#[test]
fn every_portal_reader_reports_the_settled_name_without_a_socket() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime with no IO driver");
    runtime.block_on(async {
        for row in rows() {
            let (emulator, engine) = emulator_with_engine();
            every_reader_reports_the_settled_address(&emulator, &engine, &row).await;
        }
    });
}

/// Drive every reader of one row's portal and assert each reports the one value the create
/// settled — the body both tests above share, so the rule is asserted the same way whether or
/// not this emulator could open a socket for the portal.
async fn every_reader_reports_the_settled_address(
    emulator: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
) {
    let case = row.case;
    {
        let (portal_id, created) = portal_of_row(emulator, row).await;
        let published = published_name(case, "CreatePortal", &created);
        // The precise defect this suite pins: the value is the ADDRESS this emulator serves
        // that portal's site at — not the endpoint the CALL happened to reach this emulator
        // at, and not a name no client of this machine resolves.
        assert_published_is_the_served_address(
            &format!("{case}: CreatePortal"),
            engine,
            &portal_id,
            row.region,
            &published,
        );
        let (other_id, other_created) = portal_of_row(emulator, row).await;
        let other_published = published_name(case, "CreatePortal", &other_created);
        assert_ne!(
            published, other_published,
            "case {case:?}: expected each portal its own published address, got \
             {published:?} for {portal_id} and {other_id}"
        );

        // The reader a client that did not make the create uses reports the same value.
        let (status, read) = call_at_host(
            emulator,
            row.host,
            row.region,
            "GET",
            &format!("/v2/portals/{portal_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetPortal, got {status} {read}"
        );
        assert_eq!(
            published_name(case, "GetPortal", &read),
            published,
            "case {case:?}: expected GetPortal to report the settled value, got {read}"
        );

        // So does the mutation response of every patch, which is what a client that updates
        // and re-reads in one round trip stores.
        for (what, patch) in patches(row.region) {
            let (status, patched) = call_at_host(
                emulator,
                row.host,
                row.region,
                "PATCH",
                &format!("/v2/portals/{portal_id}"),
                Some(patch),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from UpdatePortal with {what}, got {status} \
                 {patched}"
            );
            let patched_name = published_name(case, "UpdatePortal", &patched);
            assert_eq!(
                patched_name, published,
                "case {case:?}: {what} must carry the published value over, got {patched}"
            );
            assert_published_is_the_served_address(
                &format!("{case}: UpdatePortal with {what}"),
                engine,
                &portal_id,
                row.region,
                &patched_name,
            );
        }

        // And the summary the collection reports, read after those patches.
        let (status, listed) =
            call_at_host(emulator, row.host, row.region, "GET", "/v2/portals", None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from ListPortals, got {status} {listed}"
        );
        let summary = listed
            .get("items")
            .and_then(Value::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| as_str(item, "portalId") == portal_id)
                    .cloned()
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: ListPortals must report the portal, got {listed}")
            });
        assert_eq!(
            published_name(case, "ListPortals", &summary),
            published,
            "case {case:?}: expected the settled value in the portal's summary, got {listed}"
        );

        // A read addressed at ANOTHER endpoint reports it too: the value was settled by the
        // create and is not the reading request's to move.
        let (status, elsewhere) = call_at_host(
            emulator,
            "127.0.0.1:34257",
            row.region,
            "GET",
            &format!("/v2/portals/{portal_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetPortal elsewhere, got {status} {elsewhere}"
        );
        assert_eq!(
            published_name(case, "GetPortal elsewhere", &elsewhere),
            published,
            "case {case:?}: the endpoint a later caller reaches this emulator at must not \
             move the value, got {elsewhere}"
        );
    }
}

/// RULE's other half: the NAME announced beside the published address is one THIS service
/// answers for — it is recorded engine-wide as an address this emulator answers at, which is
/// where a resolver of this emulator reads what an alias or a `CNAME` pointed at the name
/// resolves to, and a client that addresses it is refused while the portal has nothing live and
/// is served the portal's page once a publish has settled.
#[tokio::test]
async fn the_generated_name_is_recorded_and_answered_for_by_this_service() {
    for row in rows() {
        let case = row.case;
        let (emulator, engine) = emulator_with_engine();
        let (portal_id, created) = portal_of_row(&emulator, &row).await;
        let published = published_name(case, "CreatePortal", &created);
        assert_published_is_the_served_address(
            &format!("{case}: CreatePortal"),
            &engine,
            &portal_id,
            row.region,
            &published,
        );
        // The name this service generated for the portal, composed here from the portal's own
        // id and Region — the same reading `assert_generated_domain_name` asserts — because no
        // response member reports it beside the address the portal publishes.
        let generated = format!(
            "{}{portal_id}.{}.{}.{}",
            crate::portal_lifecycle::PORTAL_DOMAIN_ID_PREFIX,
            crate::portal_lifecycle::PORTAL_DOMAIN_LABEL,
            row.region,
            crate::portal_lifecycle::PORTAL_DOMAIN_ZONE
        );
        assert_generated_domain_name(case, &generated, &portal_id, row.region);

        // Both the published ADDRESS and the generated NAME are recorded as addresses this
        // emulator answers at, which is what routes a client in this process — or a record a
        // caller pointed at either — to this service rather than nowhere.
        let planes = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced addresses");
        for announced in [published.as_str(), generated.as_str()] {
            let answering = planes.answering_service(announced);
            assert_eq!(
                answering.as_deref(),
                Some(SERVED_BY),
                "case {case:?}: expected {announced:?} to be recorded as an address this \
                 emulator answers at, got {answering:?}"
            );
        }

        // Nothing is published yet: the generated name is claimed by this service and answers
        // the refusal a site with nothing live earns, rather than a routing failure.
        let page = fetch(&emulator, &generated, "/").await;
        refused(
            &format!("{case}: {generated} before the publish"),
            &page,
            FORBIDDEN,
            FORBIDDEN_MESSAGE,
        );

        let (status, body) = call_at_host(
            &emulator,
            row.host,
            row.region,
            "POST",
            &format!("/v2/portals/{portal_id}/publish"),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from PublishPortal, got {status} {body}"
        );

        // A publish only STARTS the build, so the wait is for the CONDITION: the page being
        // served to a request that states the name announced for the portal.
        let page = fetch_path_until_served(&emulator, case, &generated, "/").await;
        served(case, &page, &portal_id);
    }
}
