// SPDX-License-Identifier: CC0-1.0

//! The value a Classic load balancer publishes as its `DNSName`, against the address the CREATE
//! REACHED this emulator at.
//!
//! RULE: **`CreateAccessPointOutput$DNSName` is "the DNS name of the load balancer", the ONE
//! address a Classic client is ever handed, and what that client DOES with it is open a
//! connection to it and send its traffic there — so what is published is an address that client
//! can REACH the load balancer at: for every load balancer this emulator opens a socket for, that
//! socket's own `host:port`, in the spelling the caller that was handed it can address (the
//! address the core says the socket is dialable at where its bind names one, and the address the
//! caller reached this emulator at, on that socket's own port, where the bind took every address
//! of the machine and names none), and never the port the control plane was reached at.**
//!
//! Why the address and not a name this service minted: nothing on the machine a client outside
//! this process runs on resolves a name this emulator composed, so a client handed one is pointed
//! at a host nothing answers on and the whole Classic data plane is unobservable through the only
//! value AWS gives a client. The NAME Elastic Load Balancing's own form gives the load balancer
//! is kept BESIDE the address — it is what `CanonicalHostedZoneName` reports and what every
//! resolver of this emulator answers with the load balancer's nodes — and
//! `published_dns_name_names_its_load_balancer.rs` is its form.
//!
//! The composition of the published address is the workspace's one reading of that question
//! (`service_common::data_plane_addressing::published_listener_authority`, whose own table spans
//! the bind forms); what this suite holds is that the SERVICE publishes through it, over the
//! wire, for every address a create can arrive at, and that a client dialling the published value
//! AS IT STANDS is answered by the load balancer that published it.
//!
//! The rows span what the rule generalises over: the address the create reached this emulator at
//! (none of its own, a loopback address, the loopback NAME, an address a front end states in
//! `X-Forwarded-Host`, and a host of somebody else's altogether) and the `Scheme` (absent, the
//! explicit `internet-facing`, the explicit `internal`), since a client of an internal load
//! balancer reaches this emulator at the same socket as any other. The core binds the socket it
//! opens here on ONE address, which is the bind form that names an address: under it the
//! published value is that socket's own whatever a request states, so no host a caller wrote
//! reaches a client as the load balancer's address. No row asserts a literal port — the core
//! assigns it — so what is under test is that the value is an address of this machine, that its
//! port is the socket's and not the control plane's, that a client dialling it is served, and
//! that a later read reports the very same value.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    assert_published_address, assert_published_address_reaches, call, call_reaching, dial_http,
    dialled_authority, emulator_with_ec2_served_at, kid_text, members, param, parse, published_name,
};

/// The Region every row signs for.
const REGION: &str = "us-west-2";

/// The port this emulator's own API is served on for the rows below — the port the published
/// value must NOT carry, because a load balancer answers on a socket of its own.
const CONTROL_PLANE_PORT: i32 = 9297;

/// The endpoint this emulator is served at, which is the position a running emulator is in.
const ENDPOINT: &str = "https://127.0.0.1:9297";

/// The status a load balancer with no registered instance it may send the request to answers,
/// from the Classic Load Balancer's own `HTTP 503: Service unavailable` — what every row below
/// reads as "this load balancer itself answered".
const NO_INSTANCE: u16 = 503;

/// One row: the case, the load balancer's name and scheme, the headers its create carries to say
/// where it reached this emulator, and a host the published value must never carry.
struct Row {
    case: &'static str,
    name: &'static str,
    /// `Scheme`, or `None` for a create that names none (the documented `internet-facing`).
    scheme: Option<&'static str>,
    headers: &'static [(&'static str, &'static str)],
    /// A host one of those headers states that the socket this emulator bound answers at NO
    /// address of — so under a bind that names one address (the core's here) the published value
    /// carries the socket's own host and never this one.
    never: Option<&'static str>,
}

/// The addresses a create can arrive at (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "a create that reached this emulator at no address of its own",
        name: "reached-none-clb",
        scheme: None,
        headers: &[],
        never: None,
    },
    Row {
        case: "a create that reached a loopback address of this emulator",
        name: "reached-loopback-clb",
        scheme: Some("internet-facing"),
        headers: &[("host", "127.0.0.1:9297")],
        never: None,
    },
    Row {
        case: "a create that reached this emulator by the loopback name",
        name: "reached-by-name-clb",
        scheme: Some("internal"),
        headers: &[("host", "localhost:9297")],
        never: None,
    },
    Row {
        case: "a create whose address a front end states",
        name: "reached-forwarded-clb",
        scheme: Some("internal"),
        headers: &[
            ("host", "127.0.0.1:9297"),
            ("x-forwarded-host", "localhost"),
            ("x-forwarded-port", "9297"),
        ],
        never: None,
    },
    Row {
        case: "a create carrying a host of somebody else's",
        name: "reached-elsewhere-clb",
        scheme: Some("internet-facing"),
        headers: &[("host", "clb.example.invalid:443")],
        never: Some("clb.example.invalid"),
    },
];

/// Create the load balancer `row` describes and answer the value it published as its `DNSName`.
async fn create(router: &MultiServiceRouter, row: &Row) -> String {
    let mut params = vec![
        param("LoadBalancerName", row.name),
        param("Listeners.member.1.Protocol", "HTTP"),
        param("Listeners.member.1.LoadBalancerPort", "80"),
        param("Listeners.member.1.InstancePort", "80"),
        param("AvailabilityZones.member.1", &format!("{REGION}a")),
    ];
    if let Some(scheme) = row.scheme {
        params.push(param("Scheme", scheme));
    }
    let created = call_reaching(router, REGION, row.headers, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateLoadBalancer must answer 200, got {}",
        row.case, created.body
    );
    let doc = parse(&created.body);
    kid_text(created.result(&doc), "DNSName").unwrap_or_else(|| {
        panic!(
            "case {:?}: the create must answer a DNSName, got {}",
            row.case, created.body
        )
    })
}

/// What `DescribeLoadBalancers` reports as `DNSName` for one row's load balancer.
async fn described(router: &MultiServiceRouter, row: &Row) -> Option<String> {
    let read = call(
        router,
        REGION,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", row.name)],
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {:?}: DescribeLoadBalancers must answer 200, got {}",
        row.case, read.body
    );
    let doc = parse(&read.body);
    members(read.result(&doc), "LoadBalancerDescriptions")
        .into_iter()
        .find(|description| kid_text(description, "LoadBalancerName").as_deref() == Some(row.name))
        .and_then(|description| kid_text(description, "DNSName"))
}

/// RULE: see the module docs — whatever address a create reached this emulator at, the value it
/// publishes is the `host:port` of that load balancer's own socket, a client that dials that
/// value as it stands is answered by that load balancer, and a later read reports the very same
/// value.
#[tokio::test]
async fn the_published_dns_name_is_an_address_the_client_can_reach() {
    let (router, engine) = emulator_with_ec2_served_at(ENDPOINT);
    let mut published_values: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.case;
        let published = create(&router, row).await;

        // An address this emulator answers on: no scheme, no path, one case, never a zone AWS
        // serves — and the socket opened for THIS load balancer.
        let socket = dialled_authority(&engine, REGION, row.name);
        assert_published_address_reaches(case, &published, &socket);

        // The port is the socket's own, never the one the control plane was reached at.
        let port = service_common::data_plane_addressing::addressed_port(Some(&published));
        assert!(
            port.is_some_and(|port| port != CONTROL_PLANE_PORT),
            "case {case:?}: the published value carries the socket's own port, not the control \
             plane's, got {published:?}"
        );
        // And the host is this machine's, never a host the caller wrote.
        if let Some(never) = row.never {
            assert!(
                !published.contains(never),
                "case {case:?}: no host a caller stated may be published, got {published:?}"
            );
        }

        // A client that was handed the value DIALS it as it stands and is answered by the load
        // balancer that published it: nothing is registered, so what it answers is its own "no
        // instance to send this to", which a host nothing serves could not answer at all.
        let dialled = dial_http(&published, &published, "/", None).await;
        assert_eq!(
            dialled.status, NO_INSTANCE,
            "case {case:?}: the published address {published:?} must be answered by the load \
             balancer that published it, got {}",
            dialled.status
        );

        // The NAME minted for the load balancer is kept BESIDE the address, not in it.
        let minted = published_name(&engine, REGION, row.name);
        assert_ne!(
            minted, published,
            "case {case:?}: the minted name is kept beside the published address"
        );

        // And a client that kept nothing of the create reads the same address back.
        let reported = described(&router, row).await;
        assert_eq!(
            reported.as_deref(),
            Some(published.as_str()),
            "case {case:?}: a describe must report the address the create published, got \
             {reported:?}"
        );
        published_values.push(published);
    }

    // The address names ONE load balancer, so no two of them share it.
    let distinct: std::collections::BTreeSet<&String> = published_values.iter().collect();
    assert_eq!(
        distinct.len(),
        ROWS.len(),
        "each load balancer must publish an address of its own, got {published_values:?}"
    );
}

/// RULE, the unserved half: an emulator served on no endpoint of its own still publishes the
/// socket it opened for the load balancer — that socket is an address of this machine whether or
/// not the emulator's own API is served on a port, so the client that was handed it can reach it.
#[tokio::test]
async fn an_emulator_served_on_no_endpoint_publishes_the_socket_it_opened() {
    const CASE: &str = "an emulator served on no endpoint of its own";
    const NAME: &str = "unserved-endpoint-clb";

    let (router, engine) = super::wire::emulator_with_ec2();
    let row = Row {
        case: CASE,
        name: NAME,
        scheme: Some("internal"),
        headers: &[],
        never: None,
    };
    let published = create(&router, &row).await;
    assert_published_address(CASE, &published);
    assert_eq!(
        published,
        dialled_authority(&engine, REGION, NAME),
        "case {CASE:?}: the published value is the socket opened for the load balancer"
    );
    let dialled = dial_http(&published, &published, "/", None).await;
    assert_eq!(
        dialled.status, NO_INSTANCE,
        "case {CASE:?}: the published address {published:?} must be answered by the load \
         balancer that published it, got {}",
        dialled.status
    );
}
