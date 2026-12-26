// SPDX-License-Identifier: CC0-1.0

//! The DNS NAMES an interface VPC endpoint reports in its DNS entries, driven end to end over the
//! wire the service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered
//! with XML; README.md / OPERATIONS.md "Wire protocol").
//!
//! RULE: `DnsEntry$DnsName` is "the DNS name"
//! (`smithy_query(query="shape",shape="DnsEntry")`) of an entry a client RESOLVES — it feeds it
//! to a resolver, writes it in a `Host` header, uses it as a TLS server name and stores it as the
//! target of a record beside the `hostedZoneId` it was handed with it — so every entry of an
//! interface endpoint is a DNS HOST NAME and never an address. An endpoint reports, in this
//! order: ONE endpoint-wide regional name made of the endpoint's own id, a per-endpoint
//! discriminator and the domain the service's endpoint names sit in
//! (`<service labels>.<region>.vpce.<partition suffix>`, the host form of the endpoint service's
//! label); ONE name per Availability Zone it is served in, which is that same name with the zone
//! appended to its first label; and, when private DNS is on, ONE entry per name the endpoint
//! service publishes (`ServiceDetail$PrivateDnsNames`), carried exactly as the catalogue
//! publishes it, that being the name the endpoint's private hosted zone answers inside the VPC.
//!
//! The rows differ along what the rule generalises over: which endpoint service (a one-label
//! service name, a dotted one whose host form reverses it, one of the `api.aws` name family,
//! one that publishes no private DNS name at all), how many subnets the endpoint is placed in,
//! and whether private DNS was asked for. The second test adds the invariant that the names are
//! the ENDPOINT's and the SERVICE's own, so the address a caller happens to reach this emulator
//! at moves none of them.
//!
//! The last two tests read the entries where a CLIENT reads them: after waiting for the endpoint
//! to come into service, since a client polls `DescribeVpcEndpoints` for `available` before it
//! addresses the endpoint at all — the names it then holds are the ones the create answered, the
//! first of them still the endpoint's own — and across two endpoints of ONE service in ONE VPC,
//! which are told apart by exactly that first name.
//!
//! What the siblings cover: `create_vpc_endpoint.rs` pins the order and the hosted zones of the
//! entries, `endpoint_service_fips_private_dns_names.rs` the names the CATALOGUE publishes for a
//! service, `vpc_endpoint_private_dns_domains.rs` the one-hosted-zone-per-VPC-per-service rule,
//! and `vpc_endpoint_readiness_poll.rs` the readiness poll itself (the STATE it ends at, not the
//! names). This suite is about the NAME each entry carries and the number of entries.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, indexed};
use super::wire::{child, document, param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The Availability Zones the subnets below are created in, in the order they are used.
const ZONES: [&str; 2] = ["us-west-2a", "us-west-2b"];

/// The DNS label Amazon Web Services publishes the PrivateLink endpoint names of a Region under,
/// between the Region's own label and the DNS suffix of its partition — so an endpoint name of
/// the commercial partition ends in `.vpce.amazonaws.com`
/// (`ec2::state::private_link_dns_domain`).
const PRIVATE_LINK_DOMAIN: &str = "vpce.amazonaws.com";

/// How many characters the per-endpoint discriminator of an endpoint-specific name carries.
const DISCRIMINATOR_CHARS: usize = 8;

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The same call as [`ok`], presented as having reached this emulator at `reached` — the
/// address a forwarding front end states the client dialled, which is the only statement of it
/// that survives the hop (`service_common::data_plane_addressing::FORWARDED_HOST_HEADER`).
async fn ok_reached_at(
    case: &str,
    router: &MultiServiceRouter,
    reached: &str,
    action: &str,
    params: &[Param],
) -> String {
    let mut body = format!(
        "Action={action}&Version={version}",
        version = super::ec2_query::API_VERSION
    );
    for (name, value) in params {
        body.push('&');
        body.push_str(&super::ec2_query::form_encode(name));
        body.push('=');
        body.push_str(&super::ec2_query::form_encode(value));
    }
    let (status, _content_type, answered) = super::ec2_query::call_raw(
        router,
        REGION,
        &[("x-forwarded-host", reached)],
        &body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action} reached at {reached:?}, got {status} \
         with body {answered}"
    );
    answered
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// Every `dnsName` of a response's `dnsEntrySet`, read through the XML parser so one set's
/// entries are never read as another's.
fn dns_names(case: &str, body: &str) -> Vec<String> {
    entry_members(case, body, "dnsName")
}

/// Every `hostedZoneId` of a response's `dnsEntrySet`, in the same order.
fn hosted_zone_ids(case: &str, body: &str) -> Vec<String> {
    entry_members(case, body, "hostedZoneId")
}

/// The `member` of every `<item>` of the first `dnsEntrySet` a body carries.
fn entry_members(case: &str, body: &str, member: &str) -> Vec<String> {
    document(case, body)
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "dnsEntrySet")
        .map(|set| {
            set.children()
                .filter(|item| item.is_element() && item.tag_name().name() == "item")
                .filter_map(|item| child(item, member))
                .map(|found| found.text().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The VPC and the subnets one row's endpoint is created in.
struct Network {
    vpc_id: String,
    /// One subnet per entry of [`ZONES`], in that order.
    subnets: Vec<String>,
}

/// Build the network through the API, so every endpoint below is created against resources
/// this emulator really stores. `octet` keeps each row's range to itself, which is what keeps
/// one row's private hosted zone from claiming a domain another row's holds.
async fn network(case: &str, router: &MultiServiceRouter, octet: u8) -> Network {
    let body = ok(
        case,
        router,
        "CreateVpc",
        &[param("CidrBlock", &format!("10.{octet}.0.0/16"))],
    )
    .await;
    let vpc_id = member(case, &body, "vpcId");
    // "To use private DNS, the VPC must have DNS hostnames and DNS resolution enabled"
    // (`CreateVpcEndpointRequest$PrivateDnsEnabled`), and a VPC you create has hostnames off.
    ok(
        case,
        router,
        "ModifyVpcAttribute",
        &[
            param("VpcId", &vpc_id),
            param("EnableDnsHostnames.Value", "true"),
        ],
    )
    .await;
    let mut subnets = Vec::with_capacity(ZONES.len());
    for (index, zone) in ZONES.iter().enumerate() {
        let body = ok(
            case,
            router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", &format!("10.{octet}.{}.0/24", index + 1)),
                param("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(member(case, &body, "subnetId"));
    }
    Network { vpc_id, subnets }
}

/// The `CreateVpcEndpoint` parameters for an interface endpoint to `service_name` in the first
/// `subnets` subnets of `built`.
fn interface_params(built: &Network, service_name: &str, subnets: usize) -> Vec<Param> {
    let mut params = vec![
        param("VpcId", &built.vpc_id),
        param("ServiceName", service_name),
        param("VpcEndpointType", "Interface"),
    ];
    let named: Vec<&str> = built
        .subnets
        .iter()
        .take(subnets)
        .map(String::as_str)
        .collect();
    params.extend(indexed("SubnetId", &named));
    params
}

/// One row of the composition table.
#[derive(Clone, Copy)]
struct Row {
    case: &'static str,
    /// The endpoint service the endpoint is created to.
    service_name: &'static str,
    /// The host form of that service's label — its dotted components in reverse order, a service
    /// name being the reverse-domain spelling of the host its service answers on — which is the
    /// label the endpoint's own names sit under.
    service_labels: &'static str,
    /// How many subnets it is placed in, which is how many zonal entries it carries.
    subnets: usize,
    /// The names the endpoint's private hosted zones answer, in the order the endpoint reports
    /// an entry per name: the service's default public DNS name on each domain that service
    /// answers it — two for a service named under `amazonaws.com` (that name and its dual-stack
    /// `api.aws` sibling), one for a service whose own name is already under `api.aws`, and none
    /// for a service that publishes no default public name at all. Written out here rather than
    /// derived, so the suite pins the names and not the code that builds them; that they are a
    /// subset of what `DescribeVpcEndpointServices` reports for the same service
    /// (`ServiceDetail$PrivateDnsNames`, which carries the FIPS endpoint's names beside these) is
    /// asserted below.
    intercepted: &'static [&'static str],
}

/// The rows: a one-label service name, a dotted one whose host form reverses it, one of the
/// `api.aws` name family (whose default public name is already in that domain, so the endpoint
/// answers one name for it), and the AWS IoT Core data plane, which publishes no default public
/// DNS name at all. Two of them are placed in one subnet and two in two, since a zonal entry is
/// one per subnet.
const ROWS: [Row; 4] = [
    Row {
        case: "a one-label service name in one subnet",
        service_name: "com.amazonaws.us-west-2.ssm",
        service_labels: "ssm",
        subnets: 1,
        intercepted: &["ssm.us-west-2.amazonaws.com", "ssm.us-west-2.api.aws"],
    },
    Row {
        case: "a dotted service name in two subnets",
        service_name: "com.amazonaws.us-west-2.ecr.dkr",
        service_labels: "dkr.ecr",
        subnets: 2,
        intercepted: &[
            "dkr.ecr.us-west-2.amazonaws.com",
            "dkr.ecr.us-west-2.api.aws",
        ],
    },
    Row {
        case: "a service of the api.aws name family in one subnet",
        service_name: "api.aws.us-west-2.cassandra-streams",
        service_labels: "cassandra-streams",
        subnets: 1,
        intercepted: &["cassandra-streams.us-west-2.api.aws"],
    },
    Row {
        case: "a service that publishes no private DNS name, in two subnets",
        service_name: "com.amazonaws.us-west-2.iot.data",
        service_labels: "data.iot",
        subnets: 2,
        intercepted: &[],
    },
];

/// The names `DescribeVpcEndpointServices` reports as assigned to `service_name`
/// (`ServiceDetail$PrivateDnsNames`) — the names the SERVICE publishes, which is what the
/// endpoint's private hosted zones answer.
async fn published_names(
    case: &str,
    router: &MultiServiceRouter,
    service_name: &str,
) -> Vec<String> {
    let body = ok(
        case,
        router,
        "DescribeVpcEndpointServices",
        &indexed("ServiceName", &[service_name]),
    )
    .await;
    elements(&body, "privateDnsNameSet")
        .iter()
        .flat_map(|set| elements(set, "privateDnsName"))
        .collect()
}

/// The per-endpoint discriminator read out of `name`, the endpoint-wide REGIONAL name of
/// `endpoint_id` under `labels`: the first label is the endpoint's id, a `-` and that
/// discriminator, and the rest of the name is the domain the service's endpoint names sit in.
fn discriminator_of(case: &str, endpoint_id: &str, labels: &str, name: &str) -> String {
    let suffix = format!(".{labels}.{REGION}.{PRIVATE_LINK_DOMAIN}");
    let first_label = name.strip_suffix(&suffix).unwrap_or_else(|| {
        panic!("case {case:?}: expected the regional name {name:?} to end in {suffix:?}")
    });
    let discriminator = first_label
        .strip_prefix(&format!("{endpoint_id}-"))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the regional name {name:?} to open with the endpoint id \
                 {endpoint_id:?}"
            )
        });
    assert!(
        discriminator.len() == DISCRIMINATOR_CHARS
            && discriminator
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
        "case {case:?}: expected a {DISCRIMINATOR_CHARS}-character discriminator in the regional \
         name {name:?}, got {discriminator:?}"
    );
    discriminator.to_string()
}

/// Every entry the endpoint `endpoint_id` of `row` must report, in the order AWS reports them —
/// read against the regional entry the emulator answered, since the discriminator in it is minted
/// per endpoint and is not itself the requirement.
fn expected_names(case: &str, row: &Row, endpoint_id: &str, announced: &[String]) -> Vec<String> {
    let regional = announced
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a regional entry, got {announced:?}"));
    let discriminator = discriminator_of(case, endpoint_id, row.service_labels, regional);
    let name_of = |zone: Option<&str>| {
        format!(
            "{endpoint_id}-{discriminator}{zone}.{labels}.{REGION}.{PRIVATE_LINK_DOMAIN}",
            zone = zone.map(|zone| format!("-{zone}")).unwrap_or_default(),
            labels = row.service_labels,
        )
    };
    ::std::iter::once(name_of(None))
        .chain(ZONES.iter().take(row.subnets).map(|zone| name_of(Some(zone))))
        .chain(row.intercepted.iter().map(|name| (*name).to_string()))
        .collect()
}

/// RULE: an interface endpoint reports its own regional name, one name per zone it is served in
/// and one per name the service publishes — on the create and on the describe that reads the
/// record back — each of them a DNS host name rather than an address.
#[tokio::test]
async fn every_dns_entry_is_a_name_of_the_endpoint_or_of_its_service() {
    let router = super::ec2_query::emulator().0;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let built = network(case, &router, 160 + u8::try_from(index).unwrap_or_default()).await;
        let created = ok(
            case,
            &router,
            "CreateVpcEndpoint",
            &interface_params(&built, row.service_name, row.subnets),
        )
        .await;
        let endpoint_id = member(case, &created, "vpcEndpointId");
        let announced = dns_names(case, &created);

        // The composition: one regional entry, one per subnet, one per intercepted name.
        let expected = expected_names(case, row, &endpoint_id, &announced);
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the endpoint's regional name, one name per zone and one per \
             name the service publishes, got {announced:?}"
        );
        // Every one of them is a DNS host name: several labels, nothing but the characters a DNS
        // label takes, and never an address literal a resolver would have nothing to do with.
        for name in &announced {
            assert!(
                name.split('.').count() > 2
                    && name.split('.').all(|label| !label.is_empty()
                        && label.chars().all(|character| character.is_ascii_lowercase()
                            || character.is_ascii_digit()
                            || character == '-')),
                "case {case:?}: expected a DNS host name, got {name:?} among {announced:?}"
            );
            assert!(
                name.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: an entry may not be an address literal, got {name:?}"
            );
        }

        // The names the SERVICE publishes are the catalogue's, and the ones this endpoint
        // intercepts are among them: the catalogue publishes the FIPS endpoint's names beside
        // them, so there are at least as many of them as there are service entries here.
        let published = published_names(case, &router, row.service_name).await;
        for name in row.intercepted {
            assert!(
                published.iter().any(|reported| reported == name),
                "case {case:?}: expected the catalogue to publish the name {name:?} the endpoint \
                 answers on, got {published:?}"
            );
        }
        assert!(
            published.len() >= row.intercepted.len(),
            "case {case:?}: expected the catalogue to publish at least the {} name(s) the \
             endpoint intercepts, got {published:?}",
            row.intercepted.len()
        );

        // The hosted zones say which entries are the endpoint's own: one zone of the endpoint's
        // own answers its regional and zonal entries, and each intercepted name is reported as
        // not published yet while the endpoint is still being provisioned.
        let zones = hosted_zone_ids(case, &created);
        assert_eq!(
            zones.len(),
            announced.len(),
            "case {case:?}: expected a hosted zone per entry, got {zones:?}"
        );
        let own = row.subnets + 1;
        assert!(
            zones[..own].iter().all(|zone| zone == &zones[0]
                && zone.starts_with('Z')
                && zone != ec2::state::HOSTED_ZONE_ID_PENDING),
            "case {case:?}: expected the endpoint's own entries in one hosted zone of its own, \
             got {zones:?}"
        );
        assert!(
            zones[own..]
                .iter()
                .all(|zone| zone == ec2::state::HOSTED_ZONE_ID_PENDING),
            "case {case:?}: expected each intercepted name reported as unpublished, got \
             {zones:?}"
        );

        // The describe reports the record the create answered rather than a set assembled per
        // reply, so the read path reports the same names.
        let described = ok(
            case,
            &router,
            "DescribeVpcEndpoints",
            &indexed("VpcEndpointId", &[endpoint_id.as_str()]),
        )
        .await;
        assert_eq!(
            dns_names(case, &described),
            announced,
            "case {case:?}: the describe must report the same entries, got {described}"
        );
    }
}

/// RULE: the names are the ENDPOINT's and the SERVICE's own, so the address the CALLER reached
/// this emulator at moves none of them — a create answered through one front end and a describe
/// read through another report one set of names.
#[tokio::test]
async fn the_reported_names_do_not_follow_the_address_the_caller_reached() {
    let router = super::ec2_query::emulator().0;

    // (case, the address a front end states the client dialled)
    let rows: [(&str, &str); 6] = [
        ("a loopback literal with a port", "127.0.0.1:9297"),
        ("the loopback name with a port", "localhost:39355"),
        ("the loopback name with no port", "localhost"),
        ("a bracketed IPv6 literal", "[::1]:9297"),
        ("a routable address", "198.51.100.7:8443"),
        // A caller that resolves AWS's own hostnames reached no endpoint of this emulator.
        ("a host of AWS's own", "ec2.us-west-2.amazonaws.com"),
    ];
    let row = &ROWS[0];
    for (index, (case, reached)) in rows.into_iter().enumerate() {
        // One network per row, each with a range of its own: a VPC holds one private hosted
        // zone per endpoint service, so no row's endpoint can take the domain another's holds.
        let built = network(case, &router, 170 + u8::try_from(index).unwrap_or_default()).await;
        let created = ok_reached_at(
            case,
            &router,
            reached,
            "CreateVpcEndpoint",
            &interface_params(&built, row.service_name, row.subnets),
        )
        .await;
        let endpoint_id = member(case, &created, "vpcEndpointId");
        let announced = dns_names(case, &created);
        let expected = expected_names(case, row, &endpoint_id, &announced);
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the endpoint's own names for a caller that reached \
             {reached:?}, got {announced:?}"
        );
        for name in &announced {
            let host = reached.rsplit_once(':').map_or(reached, |(host, _)| host);
            assert!(
                name != host && !name.ends_with(&format!(".{host}")),
                "case {case:?}: no entry may be the address {reached:?} the caller reached or a \
                 name composed under it, got {announced:?}"
            );
        }
        // The read path answers the same names however it is reached.
        let described = ok_reached_at(
            case,
            &router,
            "198.51.100.9:8443",
            "DescribeVpcEndpoints",
            &indexed("VpcEndpointId", &[endpoint_id.as_str()]),
        )
        .await;
        assert_eq!(
            dns_names(case, &described),
            announced,
            "case {case:?}: the describe must report the same names however it is reached, got \
             {described}"
        );
    }
}

/// RULE: an endpoint created WITHOUT a private hosted zone intercepts no name of the service at
/// all, so it carries only its own regional and zonal names — and turning private DNS off again
/// takes the service's names away.
#[tokio::test]
async fn an_endpoint_without_private_dns_carries_only_its_own_entries() {
    let router = super::ec2_query::emulator().0;
    let case = "private DNS off";
    let built = network(case, &router, 180).await;
    let row = &ROWS[0];

    let mut params = interface_params(&built, row.service_name, 2);
    params.push(param("PrivateDnsEnabled", "false"));
    let created = ok(case, &router, "CreateVpcEndpoint", &params).await;
    let endpoint_id = member(case, &created, "vpcEndpointId");
    let announced = dns_names(case, &created);
    let own = Row { subnets: 2, intercepted: &[], ..*row };
    assert_eq!(
        announced,
        expected_names(case, &own, &endpoint_id, &announced),
        "case {case:?}: expected the regional name and one per subnet, got {announced:?}"
    );

    // Turning it on adds one entry per intercepted name, and turning it off takes them away
    // again: the endpoint's own names are the same either way.
    for (step, asked, intercepted) in [
        ("private DNS turned on", "true", row.intercepted),
        ("private DNS turned off", "false", &[] as &[&str]),
    ] {
        ok(
            step,
            &router,
            "ModifyVpcEndpoint",
            &[
                param("VpcEndpointId", &endpoint_id),
                param("PrivateDnsEnabled", asked),
            ],
        )
        .await;
        let described = ok(
            step,
            &router,
            "DescribeVpcEndpoints",
            &indexed("VpcEndpointId", &[endpoint_id.as_str()]),
        )
        .await;
        let announced = dns_names(step, &described);
        let expected = Row { subnets: 2, intercepted, ..*row };
        assert_eq!(
            announced,
            expected_names(step, &expected, &endpoint_id, &announced),
            "case {step:?}: expected the endpoint's own names and one per intercepted name, got \
             {announced:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The names a client reads once it has waited for the endpoint
// ---------------------------------------------------------------------------

/// How long a poll below keeps looking for the move the clock owes a created endpoint before it
/// gives up: far longer than the span this service gives one (`ec2::state::TRANSITION_DELAY`), so
/// a loaded machine only polls more often, while a state the loop never sees still ends the test
/// instead of hanging.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long one look of that poll waits before looking again, as a client's own readiness waiter
/// does.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// Look at `endpoint_id` AGAIN until `DescribeVpcEndpoints` reports it in service, and answer the
/// body that read it.
///
/// A wait on the CONDITION rather than on a span: nothing here is asserted about how long the move
/// took, only that the endpoint a client waited for reports what it reports.
async fn polled_until_in_service(
    case: &str,
    router: &MultiServiceRouter,
    endpoint_id: &str,
) -> String {
    let available = ec2::state::VPC_ENDPOINT_STATE_AVAILABLE;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let body = ok(
            case,
            router,
            "DescribeVpcEndpoints",
            &indexed("VpcEndpointId", &[endpoint_id]),
        )
        .await;
        let state = member(case, &body, "state");
        if state == available {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {endpoint_id:?} to reach {available:?}, last read {state:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Every entry of `announced` is a DNS HOST NAME: several labels, nothing but the characters a DNS
/// label takes, and never an address literal, which a client that resolves the value, writes it in
/// a `Host` header or stores it as the target of a record would have nothing to do with.
fn assert_every_entry_is_a_host_name(case: &str, announced: &[String]) {
    assert!(
        !announced.is_empty(),
        "case {case:?}: expected an interface endpoint to announce at least its regional name"
    );
    for name in announced {
        assert!(
            name.split('.').count() > 2
                && name.split('.').all(|label| !label.is_empty()
                    && label.chars().all(|character| character.is_ascii_lowercase()
                        || character.is_ascii_digit()
                        || character == '-')),
            "case {case:?}: expected a DNS host name, got {name:?} among {announced:?}"
        );
        assert!(
            name.parse::<::std::net::IpAddr>().is_err(),
            "case {case:?}: an entry may not be an address literal, got {name:?}"
        );
    }
}

/// The FIRST entry of `announced`, checked to be a name of the endpoint `endpoint_id`: its first
/// label opens with the endpoint's own id and a hyphen, which is how a client tells an endpoint's
/// own name from the service's public name and from a sibling endpoint's, and how it reads the
/// endpoint id back out of a name.
fn first_entry_naming(case: &str, endpoint_id: &str, announced: &[String]) -> String {
    let host = announced
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a first DNS entry, got {announced:?}"));
    assert!(
        host.starts_with(&format!("{endpoint_id}-")),
        "case {case:?}: expected the first DNS entry to name the endpoint {endpoint_id:?}, got \
         {host:?}"
    );
    host.clone()
}

/// RULE: the entries are the ENDPOINT's own names, so an endpoint a client WAITED for announces
/// exactly the names the create answered — the first of them still its endpoint-specific regional
/// name, under the service's endpoint domain — while the hosted zone of each name the service
/// publishes, which the create reported as not published yet, is a zone of its own by then.
///
/// This is the state a client reads the names in: it polls `DescribeVpcEndpoints` for `available`
/// before it addresses the endpoint at all. The rows are the composition table's, so they differ
/// along the same things: which endpoint service, how many subnets, and how many names the service
/// publishes.
#[tokio::test]
async fn the_entries_name_the_endpoint_once_the_clock_has_put_it_in_service() {
    let router = super::ec2_query::emulator().0;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let built = network(case, &router, 190 + u8::try_from(index).unwrap_or_default()).await;
        let created = ok(
            case,
            &router,
            "CreateVpcEndpoint",
            &interface_params(&built, row.service_name, row.subnets),
        )
        .await;
        let endpoint_id = member(case, &created, "vpcEndpointId");
        let announced = dns_names(case, &created);
        assert_every_entry_is_a_host_name(case, &announced);
        let on_create = first_entry_naming(case, &endpoint_id, &announced);

        let settled = polled_until_in_service(case, &router, &endpoint_id).await;
        let reported = dns_names(case, &settled);
        assert_every_entry_is_a_host_name(case, &reported);
        assert_eq!(
            reported, announced,
            "case {case:?}: expected the endpoint in service to announce the names the create \
             answered, got {reported:?}"
        );
        assert_eq!(
            first_entry_naming(case, &endpoint_id, &reported),
            on_create,
            "case {case:?}: expected the first entry to stay the endpoint's own regional name"
        );
        assert_eq!(
            reported,
            expected_names(case, row, &endpoint_id, &reported),
            "case {case:?}: expected the endpoint's regional name, one name per zone and one per \
             name the service publishes, got {reported:?}"
        );

        // An endpoint in service HAS the private hosted zone that answers each name the service
        // publishes, so no entry is still reported as unpublished — the NAMES being the same ones
        // all the same, which is what the equality above pins.
        let zones = hosted_zone_ids(case, &settled);
        assert_eq!(
            zones.len(),
            reported.len(),
            "case {case:?}: expected a hosted zone per entry, got {zones:?}"
        );
        assert!(
            zones
                .iter()
                .all(|zone| zone.starts_with('Z') && zone != ec2::state::HOSTED_ZONE_ID_PENDING),
            "case {case:?}: expected every entry of an endpoint in service to carry a published \
             hosted zone, got {zones:?}"
        );
    }
}

/// RULE: the first entry names the endpoint it belongs to, so two endpoints of ONE service in ONE
/// VPC are told apart by it — each opens with its own id, neither announces a name of the other's,
/// and the labels after the first are the service's endpoint domain, which they share.
///
/// The rows differ along how many subnets each sibling is placed in, a zonal name being one per
/// subnet, and the siblings are created without a private hosted zone, which is the one thing a
/// VPC holds at most one of per service.
#[tokio::test]
async fn sibling_endpoints_of_one_service_are_told_apart_by_their_first_entry() {
    let router = super::ec2_query::emulator().0;
    let case = "two endpoints of one service in one VPC";
    let row = &ROWS[0];
    let built = network(case, &router, 200).await;

    let mut siblings: Vec<(String, Vec<String>)> = Vec::new();
    for subnets in [1_usize, 2] {
        let mut params = interface_params(&built, row.service_name, subnets);
        params.push(param("PrivateDnsEnabled", "false"));
        let created = ok(case, &router, "CreateVpcEndpoint", &params).await;
        let endpoint_id = member(case, &created, "vpcEndpointId");
        let settled = polled_until_in_service(case, &router, &endpoint_id).await;
        let announced = dns_names(case, &settled);
        assert_every_entry_is_a_host_name(case, &announced);
        // Its own names and nothing of the service's: private DNS was not asked for.
        assert_eq!(
            announced,
            expected_names(
                case,
                &Row { subnets, intercepted: &[], ..*row },
                &endpoint_id,
                &announced
            ),
            "case {case:?}: expected {endpoint_id:?} to announce its regional name and one per \
             subnet, got {announced:?}"
        );
        first_entry_naming(case, &endpoint_id, &announced);
        siblings.push((endpoint_id, announced));
    }

    let (first_id, first_names) = &siblings[0];
    let (second_id, second_names) = &siblings[1];
    assert_ne!(
        first_names.first(),
        second_names.first(),
        "case {case:?}: expected two endpoints of one service to announce different names, got \
         {first_names:?} and {second_names:?}"
    );
    // Neither endpoint answers on a name that names the other, so a client holding one name
    // attributes it to exactly one endpoint.
    for (held_id, held, other_id) in [
        (first_id, first_names, second_id),
        (second_id, second_names, first_id),
    ] {
        for name in held {
            assert!(
                name.starts_with(&format!("{held_id}-")) && !name.contains(other_id.as_str()),
                "case {case:?}: expected every name of {held_id:?} to name it and not \
                 {other_id:?}, got {name:?}"
            );
        }
    }
    // What they SHARE is the domain the service's endpoint names sit in: only the first label
    // tells them apart.
    let domain_of = |name: &String| {
        name.split_once('.')
            .map(|(_, domain)| domain.to_string())
            .unwrap_or_default()
    };
    assert_eq!(
        first_names.first().map(domain_of),
        second_names.first().map(domain_of),
        "case {case:?}: expected both endpoints' names under one service domain, got \
         {first_names:?} and {second_names:?}"
    );
}
