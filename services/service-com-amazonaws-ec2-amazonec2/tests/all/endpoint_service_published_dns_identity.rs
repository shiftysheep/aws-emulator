// SPDX-License-Identifier: CC0-1.0

//! The DNS names an endpoint SERVICE publishes, whichever of the two sources the service came
//! from — one of the account's own stored service configurations, or a service of the Region's
//! published catalogue — driven over the wire the service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md "Wire
//! protocol").
//!
//! The rule: "the DNS names for the service" (`ServiceConfiguration$BaseEndpointDnsNames`,
//! `ServiceDetail$BaseEndpointDnsNames`) is answered by each view for what that view is FOR. The
//! OWNER's own views — the create and the configuration read — report the identity the create
//! minted for the service: the service under its Region in that Region's PrivateLink domain
//! (`<service>.<region>.vpce.<partition-suffix>`). The CATALOGUE a consumer selects the service
//! through reports the address that consumer RESOLVES AND DIALS, which is the host this emulator
//! is reached at (`endpoint_service_base_endpoint_dns_names.rs` owns that rule and says why).
//!
//! The names an ENDPOINT answers on are a different reading: `DnsEntry$DnsName` of an endpoint a
//! consumer created names THAT ENDPOINT under the service's endpoint domain — the suite that rule
//! belongs to is `vpc_endpoint_announced_dns_entries.rs`.
//!
//! Every row is a distinct input along what the rule generalises over: which Region hosts the
//! service, and which kind of load balancer is behind it — which decides the endpoint type it is
//! reached through, and so whether there is a PrivateLink name for it at all.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::indexed;
use super::wire::{Param, param};

/// The label Amazon Web Services publishes the PrivateLink endpoint names of a Region under,
/// between the Region's own label and the DNS suffix of its partition — the `vpce` of
/// `<service>.<region>.vpce.amazonaws.com`. Written out here, independently of the code that
/// builds the reported name.
const PRIVATE_LINK_LABEL: &str = "vpce";

/// The DNS suffix of the partition every Region of this table belongs to (Amazon Web Services
/// General Reference, "AWS service endpoints"). Written out here rather than read from the code.
const PARTITION_SUFFIX: &str = "amazonaws.com";

/// One `action` call signed for `region` that has to succeed, and the body it answered.
async fn ok(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = super::ec2_query::call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case and showing the body.
fn member(case: &str, body: &str, name: &str) -> String {
    super::ec2_query::element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The text of every `<item>` of the first set element named `set`, read through the shared tree
/// reader ([`super::wire::set_items`]) so the items of ONE set are never read as another's.
fn set_items(case: &str, body: &str, set: &str) -> Vec<String> {
    let document = super::wire::document(case, body);
    document
        .descendants()
        .find(|node| node.is_element() && super::wire::child(*node, set).is_some())
        .map(|parent| {
            super::wire::set_items(parent, set)
                .into_iter()
                .map(|item| item.text().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The ARN of the load balancer `name` of `kind` in `region` — `net` for a Network Load Balancer
/// and `gwy` for a Gateway Load Balancer, the resource paths Elastic Load Balancing gives each.
/// A load balancer is a resource of another service, so what this crate stores is the ARN the
/// request named.
fn load_balancer_arn(region: &str, kind: &str, name: &str) -> String {
    format!(
        "arn:aws:elasticloadbalancing:{region}:{account}:loadbalancer/{kind}/{name}/0123456789abcdef",
        account = engine::emulator_account_id(),
    )
}

/// One row: a service the account publishes in `region` behind one load balancer of `kind`.
struct Row {
    case: &'static str,
    /// The Region the create is signed for, which is the Region that hosts the service.
    region: &'static str,
    /// The load balancer path the service is published behind.
    kind: &'static str,
    /// The request member naming that load balancer.
    member: &'static str,
    /// Whether the service is reached through a PrivateLink interface endpoint, and so has a base
    /// endpoint DNS name at all: a service behind a Gateway Load Balancer is reached as a route
    /// target instead, so there is no PrivateLink name for it.
    private_link: bool,
}

/// The rows: a service behind a Network Load Balancer in each of two Regions — so nothing of the
/// reported name is tied to one Region — and one behind a Gateway Load Balancer, which publishes
/// no such name at all.
const ROWS: [Row; 3] = [
    Row {
        case: "a service behind a Network Load Balancer",
        region: "us-west-2",
        kind: "net",
        member: "NetworkLoadBalancerArn.1",
        private_link: true,
    },
    Row {
        case: "the same, in another Region",
        region: "eu-central-1",
        kind: "net",
        member: "NetworkLoadBalancerArn.1",
        private_link: true,
    },
    Row {
        case: "a service behind a Gateway Load Balancer",
        region: "us-west-2",
        kind: "gwy",
        member: "GatewayLoadBalancerArn.1",
        private_link: false,
    },
];

/// The create mints the service's published base endpoint DNS name, and the configuration read
/// and the catalogue read of that same service both report that one string.
#[tokio::test]
async fn the_two_reads_of_one_service_report_its_published_base_endpoint_dns_name() {
    let router = super::ec2_query::emulator().0;

    for row in &ROWS {
        let case = row.case;
        let arn = load_balancer_arn(row.region, row.kind, "published-identity");
        let created = ok(
            case,
            &router,
            row.region,
            "CreateVpcEndpointServiceConfiguration",
            &[param(row.member, &arn)],
        )
        .await;
        let service_id = member(case, &created, "serviceId");
        let service_name = member(case, &created, "serviceName");

        // The name the OWNER's own record carries: the service's id under its Region, in that
        // Region's PrivateLink domain — and none at all for a service reached as a route target.
        let expected: Vec<String> = if row.private_link {
            vec![format!(
                "{service_id}.{region}.{PRIVATE_LINK_LABEL}.{PARTITION_SUFFIX}",
                region = row.region
            )]
        } else {
            Vec::new()
        };
        assert_eq!(
            set_items(case, &created, "baseEndpointDnsNameSet"),
            expected,
            "case {case:?}: expected the create to mint the published base endpoint DNS names \
             {expected:?}, got {created}"
        );

        // The stored configuration reports the string the create minted.
        let configuration = ok(
            case,
            &router,
            row.region,
            "DescribeVpcEndpointServiceConfigurations",
            &indexed("ServiceId", &[service_id.as_str()]),
        )
        .await;
        assert_eq!(
            set_items(case, &configuration, "baseEndpointDnsNameSet"),
            expected,
            "case {case:?}: expected the configuration read to report {expected:?}, got \
             {configuration}"
        );

        // The catalogue read a CONSUMER selects the service through answers the other question:
        // the address it resolves and dials, which is the host this emulator is reached at
        // (`endpoint_service_base_endpoint_dns_names.rs` owns that rule).
        let catalogue = ok(
            case,
            &router,
            row.region,
            "DescribeVpcEndpointServices",
            &indexed("ServiceName", &[service_name.as_str()]),
        )
        .await;
        let announced = vec![super::ec2_query::announced_zone().to_string()];
        assert_eq!(
            set_items(case, &catalogue, "baseEndpointDnsNameSet"),
            announced,
            "case {case:?}: expected the catalogue read to report {announced:?}, got {catalogue}"
        );
    }
}

/// A consumer's endpoint to a published service answers on an address of this emulator's, and the
/// catalogue reports that same address as the service's base endpoint DNS name: both are names a
/// client RESOLVES AND DIALS.
#[tokio::test]
async fn an_endpoints_entries_are_not_the_services_published_base_name() {
    let router = super::ec2_query::emulator().0;
    let case = "an interface endpoint to a published service";
    let region = ROWS[0].region;
    let service_name = format!("com.amazonaws.{region}.logs");

    let catalogue = ok(
        case,
        &router,
        region,
        "DescribeVpcEndpointServices",
        &indexed("ServiceName", &[service_name.as_str()]),
    )
    .await;
    let base_names = set_items(case, &catalogue, "baseEndpointDnsNameSet");
    assert_eq!(
        base_names,
        vec![super::ec2_query::announced_zone().to_string()],
        "case {case:?}: expected the host this emulator is reached at as the base endpoint DNS \
         name, got {catalogue}"
    );

    let vpc = ok(
        case,
        &router,
        region,
        "CreateVpc",
        &[param("CidrBlock", "10.61.0.0/16")],
    )
    .await;
    let vpc_id = member(case, &vpc, "vpcId");
    let subnet = ok(
        case,
        &router,
        region,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", "10.61.1.0/24"),
            param("AvailabilityZone", &format!("{region}a")),
        ],
    )
    .await;
    let subnet_id = member(case, &subnet, "subnetId");
    let endpoint = ok(
        case,
        &router,
        region,
        "CreateVpcEndpoint",
        &[
            param("VpcId", &vpc_id),
            param("ServiceName", &service_name),
            param("VpcEndpointType", "Interface"),
            param("SubnetId.1", &subnet_id),
            // This row is about the address the endpoint answers ON; the service's own public
            // name is served by a private hosted zone, which a VPC a caller creates has the DNS
            // hostnames for turned off.
            param("PrivateDnsEnabled", "false"),
        ],
    )
    .await;

    let endpoint_id = member(case, &endpoint, "vpcEndpointId");
    let dns_names = super::ec2_query::elements(&endpoint, "dnsName");
    assert!(
        !dns_names.is_empty(),
        "case {case:?}: an interface endpoint answers on entries of its own, got {endpoint}"
    );
    // The entries are names of the ENDPOINT — its id, a per-endpoint discriminator and the domain
    // the service's endpoint names sit in — and so none of them is the base endpoint DNS name the
    // catalogue reports for the service, which names the service rather than one endpoint to it
    // (`vpc_endpoint_announced_dns_entries.rs` owns the name each entry carries).
    for dns_name in &dns_names {
        assert!(
            dns_name.starts_with(&format!("{endpoint_id}-"))
                && dns_name.ends_with(&format!(".logs.{region}.vpce.amazonaws.com")),
            "case {case:?}: expected a name of the endpoint {endpoint_id}, got {dns_name:?}"
        );
        assert_ne!(
            dns_name, &base_names[0],
            "case {case:?}: an entry names the endpoint, not the service's base endpoint DNS \
             name {:?}",
            base_names[0]
        );
    }
}
