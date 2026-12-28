// SPDX-License-Identifier: CC0-1.0

//! The ZONE the value `CreateLoadBalancer` announces sits in, against the host the create
//! addressed this emulator by.
//!
//! The rule under test: **a member that announces where a client reaches a load balancer's data
//! plane carries a host THIS emulator answers on — `LoadBalancer$DNSName` the `host:port` of the
//! socket this emulator opened for that load balancer, and the host NAME Elastic Load Balancing's
//! own form gives it, kept beside that address, a name in the zone a resolver answers with the
//! interface the core bound its listeners on. Neither value is ever a host under a zone AWS
//! publishes its OWN endpoints in, however the create addressed this emulator — including when it
//! addressed it by one of those very hosts, which is how every SDK addresses the service.**
//!
//! The grounds. `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! (`smithy_query(query="doc",shape="LoadBalancer",member="DNSName")`): the one address a client
//! is handed, which it resolves, dials, writes into an alias target and concatenates into a URL.
//! A host under a zone AWS serves resolves nowhere near this process or, worse, at genuine
//! Elastic Load Balancing infrastructure, so a client handed one leaves the emulated environment
//! carrying the credentials it holds and reaches none of this emulator's listeners.
//!
//! What this suite adds beside its siblings — `load_balancer_dns_name_form`, which tables the FORM
//! of the two values per family, scheme and Region, `published_dns_name_is_a_host_name`, which
//! reads the pair together on one load balancer, and
//! `published_address_against_the_reached_address`, which tables the ADDRESS against the address
//! the create arrived at — is the ZONE question alone, driven over every host AWS publishes its
//! endpoints at: the create arrives addressed at each suffix the shared catalog names, and both
//! announced values are judged against it. A zone read off the host a caller STATED would fail
//! these rows and pass every sibling's.
//!
//! The rows differ along what the rule generalises over: the host the create reached this emulator
//! by — each partition suffix of
//! `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, a loopback address, a host
//! of somebody else's and a create stating no host at all — and, beside it, the FAMILY and SCHEME
//! the load balancer is created with, since the name its form gives it differs by both. No row
//! asserts a literal host, port or generated id: the core assigns the address and the service
//! mints the id.
//!
//! The wire harness (`emulator`, `action`, `p`, `call_reaching`) is `provisioning_loop`'s and the
//! readings of a published address and of the name beside it (`is_reachable_authority`,
//! `published_host`) are `load_balancer_dns_name_form`'s; nothing here restates them.

use service_common::data_plane_addressing::{
    addressed_port, addresses_an_aws_endpoint, names_the_loopback_interface,
    AWS_ENDPOINT_DNS_SUFFIXES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::load_balancer_dns_name_form::{is_reachable_authority, published_host};
use crate::provisioning_loop::{action, call_reaching, emulator, p, Reply};

/// The Region every row signs for.
const REGION: &str = "us-west-2";

/// One row: the case, the load balancer's `Name`, the `Type` and `Scheme` it is created with
/// (`None` for a family that carries no scheme), and the headers that say which host the create
/// addressed this emulator by.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    headers: &'static [(&'static str, &'static str)],
}

/// Every host AWS publishes its endpoints at, each crossed with a family and a scheme — plus the
/// hosts that are NOT AWS's, so the rule is read as "a host of this emulator's" and not as "the
/// AWS host, rewritten".
///
/// The four AWS suffixes are
/// `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`' own entries
/// (`.amazonaws.com`, `.amazonaws.com.cn`, `.api.aws`, `.on.aws`), one row each, and the table
/// below is held to that catalog by [`every_aws_suffix_has_a_row`].
const ROWS: &[Row] = &[
    Row {
        case: "a create stating no host of its own",
        name: "zone-no-host",
        lb_type: "application",
        scheme: Some("internet-facing"),
        headers: &[],
    },
    Row {
        case: "a create addressed at the commercial partition's endpoint host",
        name: "zone-commercial",
        lb_type: "application",
        scheme: Some("internal"),
        headers: &[("host", "elasticloadbalancing.us-west-2.amazonaws.com")],
    },
    Row {
        case: "a create addressed at the China partition's endpoint host",
        name: "zone-china",
        lb_type: "network",
        scheme: Some("internal"),
        headers: &[("host", "elasticloadbalancing.cn-north-1.amazonaws.com.cn")],
    },
    Row {
        case: "a create addressed at a dual-stack endpoint host",
        name: "zone-dualstack",
        lb_type: "network",
        scheme: Some("internet-facing"),
        headers: &[("host", "elasticloadbalancing.us-west-2.api.aws")],
    },
    Row {
        case: "a create addressed at a service-assigned endpoint host",
        name: "zone-assigned",
        lb_type: "gateway",
        scheme: None,
        headers: &[("host", "probe.lambda-url.us-west-2.on.aws")],
    },
    Row {
        case: "a create whose front end states an endpoint host of AWS's",
        name: "zone-forwarded",
        lb_type: "application",
        scheme: Some("internal"),
        headers: &[
            ("host", "127.0.0.1:9297"),
            ("x-forwarded-host", "elasticloadbalancing.eu-west-1.amazonaws.com"),
        ],
    },
    Row {
        case: "a create addressed at a loopback address of this emulator",
        name: "zone-loopback",
        lb_type: "application",
        scheme: Some("internet-facing"),
        headers: &[("host", "127.0.0.1:9297")],
    },
    Row {
        case: "a create addressed at a host of somebody else's",
        name: "zone-elsewhere",
        lb_type: "network",
        scheme: Some("internal"),
        headers: &[("host", "lb.example.invalid:443")],
    },
];

/// Create the load balancer `row` describes, addressed as `row` says, and answer the reply.
async fn create(router: &MultiServiceRouter, row: &Row) -> Reply {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    if let Some(scheme) = row.scheme {
        form.push(p("Scheme", scheme));
    }
    if row.lb_type == "gateway" {
        // A Gateway Load Balancer carries IPv4 addresses alone.
        form.push(p("IpAddressType", "ipv4"));
    }
    for index in 1..=2 {
        form.push(p(
            &format!("Subnets.member.{index}"),
            &format!("subnet-{index}{index}{index}{index}{index}{index}{index}{index}"),
        ));
    }
    let reply = call_reaching(router, REGION, row.headers, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected the create to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
}

/// Judge one value against the zones AWS publishes its own endpoints in.
fn assert_no_aws_zone(case: &str, what: &str, value: &str) {
    for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !value.to_ascii_lowercase().ends_with(suffix),
            "case {case:?}: expected {what} to name no endpoint zone of AWS's, got one under \
             {suffix:?}: {value:?}"
        );
    }
    assert!(
        !addresses_an_aws_endpoint(value),
        "case {case:?}: expected {what} to name no endpoint of AWS's, got {value:?}"
    );
}

/// RULE: see the module docs — whatever host a create addressed this emulator by, the load
/// balancer announces the `host:port` of a socket this emulator answers on and is given a name in
/// the zone a resolver answers with the interface the core bound, and neither value sits in a zone
/// AWS publishes its own endpoints in.
#[tokio::test]
async fn the_announced_values_sit_in_no_zone_aws_serves() {
    let (router, engine) = emulator();
    // The register of the addresses this emulator SERVES for a client of its own: the announced
    // address has to be held there under the very spelling it was handed out in, which is what
    // makes it an address rather than a value of the right shape.
    let planes = ::service_common::dialable_data_planes::DialablePlanes::of(&*engine)
        .expect("the engine must hold the register of planes");

    for row in ROWS {
        let case = row.case;
        let created = create(&router, row).await;
        let published = created
            .text("DNSName")
            .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", created.body));
        let arn = created
            .text("LoadBalancerArn")
            .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", created.body));

        // The MEMBER: an address a client dials as it stands, on an interface this emulator's
        // listeners are bound on.
        assert!(
            is_reachable_authority(&published),
            "case {case:?}: expected an address a client out of this process reaches as it \
             stands, got {published:?}"
        );
        assert_no_aws_zone(case, "the announced address", &published);
        assert_eq!(
            planes.served_by(&published).as_deref(),
            Some("elasticloadbalancing"),
            "case {case:?}: expected {published:?} to be an address this emulator serves for \
             Elastic Load Balancing"
        );

        // The NAME kept beside it: a name, with no port, in the zone a resolver answers with the
        // interface the core bound — never a zone AWS serves, and never the host the create
        // merely stated.
        let name = published_host(&engine, &published);
        assert_no_aws_zone(case, "the name beside it", &name);
        assert!(
            addressed_port(Some(name.as_str())).is_none(),
            "case {case:?}: expected the name beside the address to carry no port, got {name:?}"
        );
        assert!(
            names_the_loopback_interface(&name),
            "case {case:?}: expected a name a resolver answers with the interface this emulator \
             is reached at, got {name:?}"
        );

        // And a later read reports the very value the create announced: it is stored, not
        // recomposed per read, so a client that reads it back is handed what the create handed
        // out.
        let mut form = action("DescribeLoadBalancers");
        form.push(p("LoadBalancerArns.member.1", &arn));
        let read = call_reaching(&router, REGION, row.headers, &form).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from the read, got {} body {}",
            read.status, read.body
        );
        assert_eq!(
            read.text("DNSName").as_deref(),
            Some(published.as_str()),
            "case {case:?}: a read must report the value the create announced, got body {}",
            read.body
        );
    }
}

/// RULE: the table above covers every host AWS publishes its endpoints at, so a suffix added to
/// the shared catalog is a row this suite is missing rather than a case nothing drives.
#[test]
fn every_aws_suffix_has_a_row() {
    for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
        let covered = ROWS.iter().any(|row| {
            row.headers
                .iter()
                .any(|(_, value)| value.to_ascii_lowercase().ends_with(suffix))
        });
        assert!(
            covered,
            "case {suffix:?}: expected a row whose create is addressed at a host under it, the \
             table covers {:?}",
            ROWS.iter().map(|row| row.case).collect::<Vec<_>>()
        );
    }
}
