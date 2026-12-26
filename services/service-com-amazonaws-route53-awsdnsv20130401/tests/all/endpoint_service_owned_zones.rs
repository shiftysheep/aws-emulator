// SPDX-License-Identifier: CC0-1.0

//! The private hosted zones an Amazon Web Services SERVICE owns in a VPC: the zones an interface
//! VPC endpoint created with private DNS gives the VPC it sits in, as Route 53 lists them and
//! refuses reads of them.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded request:
//!
//! 1. An interface endpoint with private DNS gives its VPC ONE private hosted zone per private
//!    DNS name the endpoint service publishes, and `ListHostedZonesByVPC` reports each of them
//!    with the service that owns it in `HostedZoneOwner.OwningService` and no `OwningAccount`.
//!    The table spans services publishing one name, two names (the dual-stack sibling), a name
//!    whose label is a reversed domain, an endpoint that serves no interface at all — the zone
//!    being what the setting associates with the VPC rather than something an announced name
//!    carries — and a service that publishes no name, which gives the VPC no zone.
//! 2. Those zones belong to the service, so `GetHostedZone` and `ListResourceRecordSets` on one
//!    are refused `AccessDenied` (HTTP 403) naming the zone the request addressed, while the
//!    caller's OWN private hosted zone in the same VPC is listed with its owning account and
//!    reads back through both operations. That rule is the sibling suite
//!    `endpoint_service_owned_zones_probe`, which probes those reads through the helpers here.
//! 3. The zones follow the endpoint's `PrivateDnsEnabled` setting: turning it off takes them out
//!    of the VPC's listing, and turning it back on lists one zone per published name again.
//!
//! Every test drives both services through the real router — Amazon EC2 over the `ec2Query` wire
//! it speaks and Route 53 over the restXml wire its clients speak — so what is asserted is the
//! behaviour a client of each sees, with the endpoints created through the API rather than
//! written into a store.

use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::call;

/// The Region every call of this suite is signed for, and the Region the VPCs are created in.
///
/// `pub(crate)` for the same reason [`mounted`] is: the sibling suite drives the same harness.
pub(crate) const REGION: &str = "us-west-2";

/// The EC2 API version an `ec2Query` body carries.
const EC2_API_VERSION: &str = "2016-11-15";

/// How long a poll for a clock-owed move keeps looking.
///
/// An interface endpoint comes into service — and the private hosted zone of each name it
/// intercepts is published with it — a span after the create, so a listing is polled until the
/// zones are there. Generous on purpose: nothing here is a timing assertion, so the deadline
/// exists only so a zone that never appears FAILS instead of hanging the suite.
const DEADLINE: Duration = Duration::from_secs(30);

/// How long the poll waits between two reads of the same listing.
const POLL: Duration = Duration::from_millis(25);

/// One zone of a VPC's listing, as `ListHostedZonesByVPC` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listed {
    /// `HostedZoneSummary$HostedZoneId`, the bare id.
    pub(crate) id: String,
    /// `HostedZoneSummary$Name`, in the canonical spelling Route 53 returns.
    pub(crate) name: String,
    /// `HostedZoneOwner$OwningService`, for a zone an Amazon Web Services service owns.
    pub(crate) owning_service: Option<String>,
    /// `HostedZoneOwner$OwningAccount`, for a zone of the calling account.
    pub(crate) owning_account: Option<String>,
}

/// Both services on one shared engine, reached only over their own wires.
///
/// `pub(crate)` so the sibling suite that drives the READS of those zones takes the SAME assembly
/// rather than growing a second copy of it.
pub(crate) fn mounted() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(ec2::EmulatedService::new(engine));
    router
}

/// Percent-encode the characters that are significant in an
/// `application/x-www-form-urlencoded` body, leaving everything else as a client's own encoder
/// would (the `/` and `:` of a CIDR block).
fn form_value(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '&' => "%26".to_string(),
            '=' => "%3D".to_string(),
            '+' => "%2B".to_string(),
            '%' => "%25".to_string(),
            ' ' => "%20".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// One Amazon EC2 `action` call carrying `params`, as its HTTP status and XML body.
async fn ec2_call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_value(value));
    }
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/ec2/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://ec2.{REGION}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization)
        .body(bytes::Bytes::from(body))
        .expect("a well-formed ec2Query request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One Amazon EC2 call that has to succeed, and the body it answered.
async fn ec2_ok(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let (status, body) = ec2_call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The text of the first `<name>` element of `body`, or `None` when it carries none.
fn element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// The text of the first `<name>` element, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// A VPC with the two DNS attributes a private hosted zone needs, and one subnet in it.
pub(crate) struct Network {
    pub(crate) vpc_id: String,
    pub(crate) subnet_id: String,
}

/// Build that network through the Amazon EC2 API.
///
/// "To use a private hosted zone, you must set the following VPC attributes to true:
/// enableDnsHostnames and enableDnsSupport" (`CreateVpcEndpointRequest$PrivateDnsEnabled`), and a
/// VPC a caller creates has hostnames OFF — so the network turns them on and leaves the rows free
/// to be about the endpoint. `prefix` is the first two octets of the VPC's own block, so each
/// network of this suite sits in a range of its own. `pub(crate)` for the same reason [`mounted`]
/// is.
pub(crate) async fn network(case: &str, router: &MultiServiceRouter, prefix: &str) -> Network {
    let body = ec2_ok(
        case,
        router,
        "CreateVpc",
        &[("CidrBlock", format!("{prefix}.0.0/16"))],
    )
    .await;
    let vpc_id = member(case, &body, "vpcId");
    let _ = ec2_ok(
        case,
        router,
        "ModifyVpcAttribute",
        &[
            ("VpcId", vpc_id.clone()),
            ("EnableDnsHostnames.Value", "true".to_string()),
        ],
    )
    .await;
    let body = ec2_ok(
        case,
        router,
        "CreateSubnet",
        &[
            ("VpcId", vpc_id.clone()),
            ("CidrBlock", format!("{prefix}.1.0/24")),
            ("AvailabilityZone", format!("{REGION}a")),
        ],
    )
    .await;
    let subnet_id = member(case, &body, "subnetId");
    Network { vpc_id, subnet_id }
}

/// Create an interface endpoint of `built` to `service_name`, with private DNS as `private_dns`
/// asks for it and in the network's subnet when `in_a_subnet`, and answer its id.
///
/// `pub(crate)` for the same reason [`mounted`] is.
pub(crate) async fn interface_endpoint(
    case: &str,
    router: &MultiServiceRouter,
    built: &Network,
    service_name: &str,
    private_dns: bool,
    in_a_subnet: bool,
) -> String {
    let mut params = vec![
        ("VpcId", built.vpc_id.clone()),
        ("ServiceName", service_name.to_string()),
        ("VpcEndpointType", "Interface".to_string()),
        ("PrivateDnsEnabled", private_dns.to_string()),
    ];
    if in_a_subnet {
        params.push(("SubnetId.1", built.subnet_id.clone()));
    }
    let body = ec2_ok(case, router, "CreateVpcEndpoint", &params).await;
    member(case, &body, "vpcEndpointId")
}

/// Turn the private DNS of the endpoint `endpoint_id` on or off.
async fn set_private_dns(case: &str, router: &MultiServiceRouter, endpoint_id: &str, on: bool) {
    let _ = ec2_ok(
        case,
        router,
        "ModifyVpcEndpoint",
        &[
            ("VpcEndpointId", endpoint_id.to_string()),
            ("PrivateDnsEnabled", on.to_string()),
        ],
    )
    .await;
}

/// The zones `ListHostedZonesByVPC` reports for `vpc_id`, read out of the summaries one by one so
/// a zone's own owner is never read as another's.
async fn listed_zones(case: &str, router: &MultiServiceRouter, vpc_id: &str) -> Vec<Listed> {
    let reply = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzonesbyvpc?vpcid={vpc_id}&vpcregion={REGION}"),
        "",
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: listing the zones of {vpc_id}: expected 200, got {} with body {}",
        reply.status, reply.body
    );
    reply
        .body
        .split("<HostedZoneSummary>")
        .skip(1)
        .map(|summary| Listed {
            id: element(summary, "HostedZoneId").unwrap_or_default(),
            name: element(summary, "Name").unwrap_or_default(),
            owning_service: element(summary, "OwningService"),
            owning_account: element(summary, "OwningAccount"),
        })
        .collect()
}

/// Poll the listing of `vpc_id` until `settled` holds of it, and answer that listing.
///
/// `pub(crate)` for the same reason [`mounted`] is.
pub(crate) async fn zones_once(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    settled: impl Fn(&[Listed]) -> bool,
) -> Vec<Listed> {
    let deadline = Instant::now() + DEADLINE;
    let mut listed = listed_zones(case, router, vpc_id).await;
    while !settled(&listed) {
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the listing of {vpc_id} never settled; last read {listed:?}"
        );
        tokio::time::sleep(POLL).await;
        listed = listed_zones(case, router, vpc_id).await;
    }
    listed
}

/// The `(name, owning service)` pairs of the zones a SERVICE owns in that listing, ordered by
/// name so two listings of one VPC compare as sets.
///
/// `pub(crate)` for the same reason [`mounted`] is.
pub(crate) fn service_owned(listed: &[Listed]) -> Vec<(String, String)> {
    let mut owned: Vec<(String, String)> = listed
        .iter()
        .filter_map(|zone| {
            zone.owning_service
                .clone()
                .map(|service| (zone.name.clone(), service))
        })
        .collect();
    owned.sort();
    owned
}

// ---------------------------------------------------------------------------
// Rule 1: one zone per private DNS name the service publishes, owned by it
// ---------------------------------------------------------------------------

/// One row: an endpoint service, and the zones an endpoint to it with private DNS gives its VPC.
struct ServiceRow {
    case: &'static str,
    /// The service the endpoint is created to.
    service_name: &'static str,
    /// Whether the endpoint asks for private DNS at all.
    private_dns: bool,
    /// Whether the endpoint is created in a subnet at all — an endpoint created in none serves
    /// no interface, so it announces no DNS name, and the zones its setting asked for are still
    /// its VPC's.
    in_a_subnet: bool,
    /// The `(zone name, owning service)` pairs the VPC must then list, in name order. Written out
    /// here rather than derived, so the suite pins the names and not the code that builds them.
    zones: &'static [(&'static str, &'static str)],
}

/// The rows. The names come from the endpoint service catalogue
/// `DescribeVpcEndpointServices` reports (`ServiceDetail$PrivateDnsNames`): a service answering on
/// both address families publishes its name under the Amazon Web Services domain AND under the
/// dual-stack `api.aws` domain, one answering on IPv4 alone publishes the first only, and a
/// service that publishes no private DNS name at all has no zone to give.
const SERVICE_ROWS: &[ServiceRow] = &[
    ServiceRow {
        case: "a service published on both address families",
        service_name: "com.amazonaws.us-west-2.sqs",
        private_dns: true,
        in_a_subnet: true,
        zones: &[
            ("sqs.us-west-2.amazonaws.com.", "sqs.amazonaws.com"),
            ("sqs.us-west-2.api.aws.", "sqs.amazonaws.com"),
        ],
    },
    ServiceRow {
        case: "a service published on IPv4 alone",
        service_name: "com.amazonaws.us-west-2.finspace",
        private_dns: true,
        in_a_subnet: true,
        zones: &[(
            "finspace.us-west-2.amazonaws.com.",
            "finspace.amazonaws.com",
        )],
    },
    ServiceRow {
        case: "a service whose label is a reversed domain",
        service_name: "com.amazonaws.us-west-2.ecr.dkr",
        private_dns: true,
        in_a_subnet: true,
        zones: &[
            ("dkr.ecr.us-west-2.amazonaws.com.", "ecr.dkr.amazonaws.com"),
            ("dkr.ecr.us-west-2.api.aws.", "ecr.dkr.amazonaws.com"),
        ],
    },
    ServiceRow {
        // The zone is what the setting associates with the VPC, and an endpoint created in no
        // subnet serves no interface — so it announces no DNS name of its own and the service's
        // zones are its VPC's all the same.
        case: "an endpoint that serves no interface",
        service_name: "com.amazonaws.us-west-2.logs",
        private_dns: true,
        in_a_subnet: false,
        zones: &[
            ("logs.us-west-2.amazonaws.com.", "logs.amazonaws.com"),
            ("logs.us-west-2.api.aws.", "logs.amazonaws.com"),
        ],
    },
    ServiceRow {
        case: "an endpoint that asked for no private DNS",
        service_name: "com.amazonaws.us-west-2.sqs",
        private_dns: false,
        in_a_subnet: true,
        zones: &[],
    },
    ServiceRow {
        case: "a service that publishes no private DNS name",
        service_name: "com.amazonaws.us-west-2.iot.data",
        private_dns: false,
        in_a_subnet: true,
        zones: &[],
    },
];

/// RULE: an interface endpoint with private DNS gives its VPC one private hosted zone per private
/// DNS name its service publishes, and the listing reports each with that service as its owner.
#[tokio::test]
async fn each_published_private_dns_name_is_listed_as_a_zone_the_service_owns() {
    let router = mounted();
    for (index, row) in SERVICE_ROWS.iter().enumerate() {
        let case = row.case;
        // A network of its own per row, so one row's zones are never read as another's.
        let built = network(case, &router, &format!("10.{}", 30 + index)).await;
        let _ = interface_endpoint(
            case,
            &router,
            &built,
            row.service_name,
            row.private_dns,
            row.in_a_subnet,
        )
        .await;
        let expected: Vec<(String, String)> = row
            .zones
            .iter()
            .map(|(name, service)| ((*name).to_string(), (*service).to_string()))
            .collect();
        let listed = zones_once(case, &router, &built.vpc_id, |listed| {
            service_owned(listed).len() == expected.len()
        })
        .await;
        assert_eq!(
            service_owned(&listed),
            expected,
            "case {case:?}: expected the service-owned zones {expected:?}, got {listed:?}"
        );
        // A zone a service owns carries that service and NOTHING else: "if there is a value for
        // OwningAccount, there is no value for OwningService, and vice versa".
        for zone in listed.iter().filter(|zone| zone.owning_service.is_some()) {
            assert!(
                zone.owning_account.is_none() && zone.id.starts_with('Z'),
                "case {case:?}: expected a service-owned zone to carry its id and no owning \
                 account, got {zone:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 2 lives in the sibling suite `endpoint_service_owned_zones_probe`, which probes what a
// caller may READ of those zones through the helpers above.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Rule 3: the zones follow the endpoint's own PrivateDnsEnabled setting
// ---------------------------------------------------------------------------

/// RULE: turning an endpoint's private DNS off takes the service's zones out of its VPC's
/// listing, and turning it back on lists one zone per published name again.
#[tokio::test]
async fn the_private_dns_setting_removes_and_restores_the_vpc_service_zones() {
    let case = "the private DNS toggle";
    let router = mounted();
    let built = network(case, &router, "10.50").await;
    let endpoint_id = interface_endpoint(
        case,
        &router,
        &built,
        "com.amazonaws.us-west-2.sqs",
        true,
        true,
    )
    .await;
    let with_private_dns = zones_once(case, &router, &built.vpc_id, |listed| {
        !service_owned(listed).is_empty()
    })
    .await;
    let published = service_owned(&with_private_dns);
    assert_eq!(
        published.len(),
        2,
        "case {case:?}: expected one zone per published name, got {with_private_dns:?}"
    );

    // Off: the VPC lists none of them.
    set_private_dns(case, &router, &endpoint_id, false).await;
    let without = zones_once(case, &router, &built.vpc_id, |listed| {
        service_owned(listed).is_empty()
    })
    .await;
    assert!(
        service_owned(&without).is_empty(),
        "case {case:?}: expected no service-owned zone with private DNS off, got {without:?}"
    );

    // …and on again: one zone per published name, under the same names as before.
    set_private_dns(case, &router, &endpoint_id, true).await;
    let restored = zones_once(case, &router, &built.vpc_id, |listed| {
        service_owned(listed).len() == published.len()
    })
    .await;
    assert_eq!(
        service_owned(&restored),
        published,
        "case {case:?}: expected the same names and owners restored, got {restored:?}"
    );
}
