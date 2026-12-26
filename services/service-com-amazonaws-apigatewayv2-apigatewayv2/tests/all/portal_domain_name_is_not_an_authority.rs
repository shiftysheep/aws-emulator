// SPDX-License-Identifier: CC0-1.0

//! The FORM of the default domain a portal publishes, on every operation that reports a
//! portal.
//!
//! (What is asserted HERE is that every reader reports the one value the create settled, and
//! that this service answers for it; the FORM that value takes — the address this emulator
//! answers the portal's site at — is `portal_read_and_update_publish_a_domain_name`'s subject,
//! and that a consumer reaches the site by dialling it is
//! `portal_default_domain_is_dialable`'s.)
//!
//! The rule, one level above the recorded cases that filed the issue (a `CreatePortal`, a
//! `GetPortal` and an `UpdatePortal` whose `endpointConfiguration.portalDefaultDomainName` was
//! asserted by shape rather than by value):
//!
//! > `EndpointConfigurationResponse$PortalDefaultDomainName` is "the portal default domain
//! > name. This domain name is generated and managed by API Gateway", typed
//! > `__stringMin3Max256`
//! > (`smithy_query(query="shape",shape="EndpointConfigurationResponse")`), and it is the one
//! > host a consumer of the portal addresses its site by, so this emulator fills it with the
//! > ADDRESS it answers that portal's site at — the `host:port` of the listener it opened for
//! > the portal. It carries no
//! > scheme and no path, because a client writes it in a `Host` header and dials it.
//! > The value is settled ONCE, by the create, so every
//! > operation that reports the portal reports that one value and no later caller's endpoint
//! > moves it; and this service ANSWERS for it, so a request addressed there is refused while
//! > the portal has nothing live and is served the portal's page once a publish has settled.
//! > The URL-typed members that send a client to the site (`Preview$PreviewUrl`, asserted by
//! > `announced_addresses_are_dialable` and `portal_published_address`) carry that same address
//! > with the scheme and path a URL needs.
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
//! Nothing here depends on what the HOST grants this process at that instant. The settled value
//! is read back from the service's OWN store — the socket the core holds for that portal — so
//! the suite asserts neither the port number the operating system happened to assign (a port a
//! client may equally have chosen for the endpoint it reached this emulator at) nor that another
//! socket could be opened at all: a portal this emulator could open no socket for settles the
//! generated name instead, which the second test drives deliberately, on a runtime that can bind
//! nothing. Nothing is timed, and nothing reads the clock.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call_at_host, emulator, emulator_with_engine};
use crate::portal_data_plane::{
    fetch, fetch_path_until_served, refused, served, FORBIDDEN, FORBIDDEN_MESSAGE,
};
use crate::portal_lifecycle::{
    assert_announced_default_domain, assert_generated_domain_name, portal_content,
};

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
/// It is what the settled value has to BE: the member names the address this emulator ANSWERS
/// the portal's site at, so the value every reader reports and the socket the service holds for
/// that portal are ONE address (`crate::portal_consumer_dials_the_announced_domain_alone` reads
/// it the same way, for a case that dials it).
fn served_portal_authority(
    engine: &Arc<engine::InMemoryEngine>,
    portal_id: &str,
) -> Option<String> {
    let state = service_com_amazonaws_apigatewayv2_apigatewayv2::state::service_state(&**engine)
        .expect("the engine carries this service's store");
    let store = state.lock();
    store.portal_transport.authority(portal_id)
}

/// Assert `published` is the address this emulator SERVES the portal `portal_id` at, WHOLE:
/// the authority of the socket the core opened for that portal, and — for a portal this
/// emulator could open no socket for, where there is no address of that portal's own — the name
/// generated for it.
///
/// This is the precise defect the suite exists for, stated as an equality against the service's
/// own state rather than as an inequality against the authority the CALL reached: the value is
/// the portal's OWN address, so one endpoint serving two portals publishes two addresses, and
/// the control-plane endpoint a client is configured with is no portal's site. Asserted as an
/// equality because an inequality against the endpoint the call reached would also hold for a
/// value built from it, and would fail for a socket the operating system happened to assign the
/// port that client had chosen.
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
                "case {case:?}: expected the address this emulator serves portal {portal_id} \
                 at, got {published:?}"
            );
        }
        // No socket of this portal's own: the one host that names THAT portal, whole.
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
        // The precise defect this suite pins: the value is the portal's OWN address, never
        // the authority the CALL happened to reach this emulator at — two portals created
        // through one endpoint publish two addresses, and the control-plane endpoint is not a
        // portal's site.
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
            "case {case:?}: expected each portal published at its own address, got \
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
                "case {case:?}: {what} must carry the published address over, got {patched}"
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

/// RULE's other half: the value the portal publishes is one THIS service answers for — a
/// client that addresses it is refused while the portal has nothing live and is served the
/// portal's page once a publish has settled.
#[tokio::test]
async fn the_published_address_is_one_this_service_answers_for() {
    for row in rows() {
        let case = row.case;
        let emulator = emulator();
        let (portal_id, created) = portal_of_row(&emulator, &row).await;
        let published = published_name(case, "CreatePortal", &created);

        // Nothing is published yet: the address is claimed by this service and answers the
        // refusal a site with nothing live earns, rather than a routing failure.
        let page = fetch(&emulator, &published, "/").await;
        refused(
            &format!("{case}: {published} before the publish"),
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
        // served at the address the service published.
        let page = fetch_path_until_served(&emulator, case, &published, "/").await;
        served(case, &page, &portal_id);
    }
}
