// SPDX-License-Identifier: CC0-1.0

//! WHOSE resource answers at the address a Classic load balancer publishes.
//!
//! RULE: **nobody can read a service off an address — an address names no service
//! (`service_common::data_plane_addressing::names_a_service` answers `false` for every one
//! of them) — so the service that opened the listener records, under every address it
//! published for that resource, that IT answers there
//! (`service_common::published_data_planes`), and whatever has to decide whose resource an
//! address belongs to reads it back. For a Classic load balancer those addresses are the
//! value it publishes as its `DNSName` and the address the core says its own socket answers
//! at, and the service recorded for them is this service's `sigv4Name`
//! (`smithy_query(query="service_info")` reports `elasticloadbalancing`) — the same signing
//! name the Application/Network surface answers under, because an Elastic Load Balancing
//! address is one whichever API created the load balancer. An address this emulator
//! published nothing at resolves to no service, and an address whose load balancer has been
//! deleted resolves to none again.**
//!
//! Why it matters beyond this crate: a Route 53 alias target names "the Amazon Web Services
//! resource … that you want to route traffic to" by the hosted zone that resource lives in
//! plus its own name there, and the zone ids AWS publishes hold ONE service's resources
//! apiece — so a hosted zone whose records are Elastic Load Balancing's holds this load
//! balancer's published address exactly when this service is recorded as answering at it.
//! A publisher that records nothing leaves such an alias naming a resource of nobody.
//!
//! The rows span what the rule generalises over: the scheme (`internal`, `internet-facing`
//! and a request naming none, whose documented default is the public one), the shape of the
//! caller's `LoadBalancerName`, the Region the create is signed for, and both addresses of
//! each load balancer; beside them the addresses that resolve to nothing (another port of
//! the same host, a host nothing published) and the withdrawal a delete performs. No row
//! asserts a literal host or port: the core assigns the address.
//!
//! Every request goes through the awsQuery protocol on the multi-service router (see
//! `super::wire`), so what is asserted is the emulator's HTTP behaviour.

use service_common::published_data_planes::PublishedPlanes;
use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    assert_published_address, call, dialled_authority, emulator_with_engine, kid_text, param, parse,
};

/// The signing name every Elastic Load Balancing address is recorded under: this service's
/// own `sigv4Name`.
const SIGNING_NAME: &str = "elasticloadbalancing";

/// One row: what it exercises, the Region the create is signed for, the name it asks for and
/// the `Scheme` it names (`None` for a request that names none).
struct Row {
    what: &'static str,
    region: &'static str,
    name: &'static str,
    scheme: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        what: "an internal load balancer",
        region: "us-west-2",
        name: "announced-internal",
        scheme: Some("internal"),
    },
    Row {
        what: "an internet-facing load balancer",
        region: "us-west-2",
        name: "announced-public",
        scheme: Some("internet-facing"),
    },
    Row {
        what: "a create that names no scheme at all",
        region: "eu-central-1",
        name: "a",
        scheme: None,
    },
    Row {
        what: "the longest name AccessPointName allows, in another Region",
        region: "ap-southeast-2",
        name: "announced-load-balancer-name-32c",
        scheme: Some("internal"),
    },
];

/// Create the load balancer of `row` and answer the address it published as its `DNSName`.
async fn create(router: &MultiServiceRouter, row: &Row) -> String {
    let mut params = vec![
        param("LoadBalancerName", row.name),
        param("Listeners.member.1.Protocol", "HTTP"),
        param("Listeners.member.1.LoadBalancerPort", "80"),
        param("Listeners.member.1.InstancePort", "80"),
        param("AvailabilityZones.member.1", &format!("{}a", row.region)),
    ];
    if let Some(scheme) = row.scheme {
        params.push(param("Scheme", scheme));
    }
    let created = call(router, row.region, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateLoadBalancer must answer 200, got {}",
        row.what, created.body
    );
    let doc = parse(&created.body);
    kid_text(created.result(&doc), "DNSName").unwrap_or_else(|| {
        panic!(
            "case {:?}: the create must answer a DNSName, got {}",
            row.what, created.body
        )
    })
}

/// Another port of the socket the core bound, which nothing was published at.
fn another_port(authority: &str) -> String {
    let (host, port) = authority
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("a bound socket carries a port, got {authority:?}"));
    let port: u16 = port
        .parse()
        .unwrap_or_else(|_| panic!("a published port is a number, got {port:?}"));
    format!("{host}:{}", port.wrapping_add(1))
}

#[tokio::test]
async fn every_published_address_resolves_to_this_service() {
    let (router, engine) = emulator_with_engine();
    let planes = PublishedPlanes::of(&*engine).expect("the engine vends the published planes");

    for row in ROWS {
        let published = create(&router, row).await;
        // The value really is an address this emulator serves, which is what makes the
        // record about an address rather than about a name.
        assert_published_address(row.what, &published);
        let dialled = dialled_authority(&engine, row.region, row.name);

        // BOTH spellings resolve to this service: the one the control plane handed the
        // client, and the one the core says the socket answers at.
        for (which, authority) in [("the published DNSName", &published), ("the bound address", &dialled)] {
            let answered = planes.answering_service(authority);
            assert_eq!(
                answered.as_deref(),
                Some(SIGNING_NAME),
                "case {:?}: {which} must resolve to {SIGNING_NAME:?}, got {answered:?}",
                row.what
            );
        }

        // Asking again answers the same: a reading of the register moves nothing.
        assert_eq!(
            planes.answering_service(&published).as_deref(),
            Some(SIGNING_NAME),
            "case {:?}: reading the register must not change what it holds",
            row.what
        );

        // And the addresses nothing was published at resolve to nothing.
        for (which, authority) in [
            ("another port of the bound socket", another_port(&dialled)),
            (
                "a host nothing published",
                "nothing-published.localhost:9".to_string(),
            ),
        ] {
            let answered = planes.answering_service(&authority);
            assert_eq!(
                answered, None,
                "case {:?}: {which} must resolve to nothing, got {answered:?}",
                row.what
            );
        }
    }
}

#[tokio::test]
async fn deleting_a_load_balancer_withdraws_its_published_address() {
    let (router, engine) = emulator_with_engine();
    let planes = PublishedPlanes::of(&*engine).expect("the engine vends the published planes");
    let row = &ROWS[0];
    let published = create(&router, row).await;
    assert_eq!(
        planes.answering_service(&published).as_deref(),
        Some(SIGNING_NAME),
        "case {:?}: the address must resolve while the load balancer lives",
        row.what
    );

    let deleted = call(
        &router,
        row.region,
        "DeleteLoadBalancer",
        &[param("LoadBalancerName", row.name)],
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case {:?}: DeleteLoadBalancer must answer 200, got {}",
        row.what, deleted.body
    );
    let answered = planes.answering_service(&published);
    assert_eq!(
        answered, None,
        "case {:?}: a deleted load balancer's address must resolve to nothing, got \
         {answered:?}",
        row.what
    );
}
