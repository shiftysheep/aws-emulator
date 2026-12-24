// SPDX-License-Identifier: CC0-1.0

//! Every DNS name ONE row of `DescribeVpcEndpointServices` carries is a name the endpoint
//! SERVICE is published under — driven over the wire the service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md "Wire
//! protocol").
//!
//! THE RULE: the DNS members of a `ServiceDetail` are each the name that SERVES what they
//! answer for — "The DNS names for the service" (`ServiceDetail$BaseEndpointDnsNames`), "The
//! private DNS name for the service" (`$PrivateDnsName`) and "The private DNS names assigned to
//! the VPC endpoint service" (`$PrivateDnsNames`), as
//! `smithy_query(query="shape",shape="ServiceDetail")` gives them. The base name is what a
//! consumer RESOLVES AND DIALS — it writes a name under it in a `Host` header — so it is the host
//! this emulator is reached at (`endpoint_service_base_endpoint_dns_names.rs` owns that rule and
//! says why). The default public name and the names assigned beside it are the service's
//! published DNS IDENTITY, the names a private hosted zone answers inside a VPC, so each carries
//! a DNS domain Amazon Web Services publishes its services in and never a label of a zone this
//! emulator invented, which matches no DNS contract a consumer could hold the service to.
//!
//! The names an ENDPOINT answers on are a different reading: the entries an endpoint a consumer
//! created reports (`DnsEntry$DnsName`) name THAT ENDPOINT under the service's endpoint domain,
//! or are the service's own published names — the suites that rule belongs to are
//! `vpc_endpoint_announced_dns_entries.rs` and
//! `endpoint_service_published_dns_identity.rs`.
//!
//! Each row of the table below differs along what the rule generalises over: the published name
//! FAMILY the service belongs to (`com.amazonaws`, `aws.api` answered from one global estate,
//! `api.aws`), how many components its label has, the endpoint TYPES it is reachable through
//! (interface, gateway, both), and — through the Regions each row is driven in — the PARTITION
//! whose DNS suffix the published name carries.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::indexed;
use super::wire::{child, child_text, document, set_items};

/// The action every call below drives.
const ACTION: &str = "DescribeVpcEndpointServices";

/// The `ServiceType` member an interface endpoint service reports.
const INTERFACE: &str = "Interface";

/// The `ServiceType` member a gateway endpoint service reports.
const GATEWAY: &str = "Gateway";

/// The `api.aws` domain Amazon Web Services publishes the APIs of the `aws.api` and `api.aws`
/// endpoint-service families in, which is where those services' default public names sit.
const API_DOMAIN: &str = "api.aws";

/// Every DNS domain Amazon Web Services publishes service endpoints in: the `dnsSuffix` of each
/// partition of the AWS SDK partition metadata (Amazon Web Services General Reference, "AWS
/// service endpoints": `aws` and `aws-us-gov` `amazonaws.com`, `aws-cn` `amazonaws.com.cn`,
/// `aws-iso` `c2s.ic.gov`, `aws-iso-b` `sc2s.sgov.gov`, `aws-iso-e` `cloud.adc-e.uk`, `aws-iso-f`
/// `csp.hci.ic.gov`) and the `api.aws` domain above. A published DNS name sits in one of them.
const PUBLISHED_DOMAINS: [&str; 7] = [
    "amazonaws.com",
    "amazonaws.com.cn",
    "c2s.ic.gov",
    "sc2s.sgov.gov",
    "cloud.adc-e.uk",
    "csp.hci.ic.gov",
    API_DOMAIN,
];

/// The Regions the table is driven in, each with the DNS suffix its partition publishes
/// endpoints under (the table above): two commercial Regions of different naming, one of AWS
/// China and one of GovCloud, so the suffix a published name carries is the asking Region's own
/// rather than one literal.
const REGIONS: [(&str, &str); 4] = [
    ("us-west-2", "amazonaws.com"),
    ("eu-central-1", "amazonaws.com"),
    ("cn-north-1", "amazonaws.com.cn"),
    ("us-gov-west-1", "amazonaws.com"),
];

/// One row: an endpoint service of the published catalogue.
struct Row {
    case: &'static str,
    /// The service's whole name, with `{region}` standing for the Region the call asks about —
    /// a service answered from one global estate carries its own scope instead.
    service_name: &'static str,
    /// The endpoint types the name is published under, in the order the report carries them.
    types: &'static [&'static str],
}

/// The rows: a one-component `com.amazonaws` label, a dotted one (so the reversal shows), the one
/// label reachable through BOTH kinds of endpoint, a gateway-only label, a service of the
/// `aws.api` family answered from one global estate, and one of the `api.aws` family — the family
/// the recordings this rule came from named.
const ROWS: [Row; 6] = [
    Row {
        case: "a one-component label",
        service_name: "com.amazonaws.{region}.logs",
        types: &[INTERFACE],
    },
    Row {
        case: "the Docker registry label, reversed",
        service_name: "com.amazonaws.{region}.ecr.dkr",
        types: &[INTERFACE],
    },
    Row {
        case: "the one label reachable through either kind of endpoint",
        service_name: "com.amazonaws.{region}.s3",
        types: &[GATEWAY, INTERFACE],
    },
    Row {
        case: "a gateway-only label",
        service_name: "com.amazonaws.{region}.dynamodb",
        types: &[GATEWAY],
    },
    Row {
        case: "a service of the aws.api family, answered from one global estate",
        service_name: "aws.api.global.codecatalyst",
        types: &[INTERFACE],
    },
    Row {
        case: "a service of the api.aws family",
        service_name: "api.aws.{region}.cassandra-streams",
        types: &[INTERFACE],
    },
];

/// This row's service name as the Region `region` carries it.
fn service_name(row: &Row, region: &str) -> String {
    row.service_name.replace("{region}", region)
}

/// The DNS members of one reported endpoint service: the endpoint types it reports, its base
/// endpoint DNS names, its default public name and every name assigned to it.
struct Reported {
    types: Vec<String>,
    base_names: Vec<String>,
    private_dns_name: Option<String>,
    private_dns_names: Vec<String>,
}

/// Every reported endpoint service of a body, read through the XML parser so one set's items are
/// never read as another's.
fn reported(case: &str, body: &str) -> Vec<Reported> {
    let parsed = document(case, body);
    let Some(set) = child(parsed.root_element(), "serviceDetailSet") else {
        return Vec::new();
    };
    set.children()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .map(|item| Reported {
            types: set_items(item, "serviceType")
                .into_iter()
                .filter_map(|entry| child_text(entry, "serviceType"))
                .collect(),
            base_names: set_items(item, "baseEndpointDnsNameSet")
                .into_iter()
                .map(|entry| entry.text().unwrap_or_default().to_string())
                .collect(),
            private_dns_name: child_text(item, "privateDnsName"),
            private_dns_names: set_items(item, "privateDnsNameSet")
                .into_iter()
                .filter_map(|entry| child_text(entry, "privateDnsName"))
                .collect(),
        })
        .collect()
}

/// One `DescribeVpcEndpointServices` call naming `name` that has to succeed, and the body it
/// answered.
async fn ok(case: &str, router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let (status, body) =
        super::ec2_query::call(router, region, ACTION, &indexed("ServiceName", &[name])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    body
}

/// Every DNS name a catalogue row carries is the name that serves it: the base name a consumer
/// resolves and dials is the host this emulator is reached at, and the default public name and
/// the names assigned beside it are the service's own published identity, in one of the domains
/// Amazon Web Services publishes its services in — never in a zone of this emulator's own.
#[tokio::test]
async fn a_catalogue_rows_dns_names_are_the_ones_the_service_publishes() {
    let router = super::ec2_query::emulator().0;
    let announced_zone = super::ec2_query::announced_zone();
    // The member is an interface endpoint's own, so the table has to exercise it somewhere: a
    // suite that never saw one would pass on an empty catalogue.
    let mut private_names_seen = 0usize;

    for (region, _suffix) in REGIONS {
        for row in &ROWS {
            let name = service_name(row, region);
            let case = format!("{} ({name} asked about in {region})", row.case);
            let services = reported(&case, &ok(&case, &router, region, &name).await);
            // An endpoint service is one (name, endpoint type) pair, so a label reachable both
            // ways carries one row for each.
            assert_eq!(
                services.len(),
                row.types.len(),
                "case {case:?}: expected one endpoint service per type {:?}, got {}",
                row.types,
                services.len()
            );
            for (service, endpoint_type) in services.iter().zip(row.types) {
                let case = format!("{case} ({endpoint_type})");
                assert_eq!(
                    service.types.as_slice(),
                    [(*endpoint_type).to_string()].as_slice(),
                    "case {case:?}: a row reports the one type it is reached through, got {:?}",
                    service.types
                );
                // The base name is a name a consumer RESOLVES AND DIALS, so it is the host
                // this emulator is reached at rather than a name in a zone Amazon Web Services
                // serves (`endpoint_service_base_endpoint_dns_names.rs` owns that rule).
                let expected_base = announced_zone.to_string();
                assert_eq!(
                    service.base_names,
                    vec![expected_base.clone()],
                    "case {case:?}: expected the base endpoint DNS name {expected_base:?}, got \
                     {:?}",
                    service.base_names
                );
                // The default public name and every name assigned beside it: a published name of
                // the service, in one of the domains Amazon Web Services publishes services in.
                // A gateway endpoint service publishes none at all, a private hosted zone being
                // an interface endpoint's option.
                if *endpoint_type == GATEWAY {
                    assert_eq!(
                        service.private_dns_name, None,
                        "case {case:?}: a gateway endpoint service publishes no default public \
                         DNS name, got {:?}",
                        service.private_dns_name
                    );
                }
                for published in service
                    .private_dns_name
                    .iter()
                    .chain(service.private_dns_names.iter())
                {
                    private_names_seen += 1;
                    assert!(
                        PUBLISHED_DOMAINS
                            .iter()
                            .any(|domain| published.ends_with(&format!(".{domain}"))),
                        "case {case:?}: expected a name in a domain Amazon Web Services \
                         publishes its services in {PUBLISHED_DOMAINS:?}, got {published:?}"
                    );
                }
                // And no name of this emulator's own invention among the names the SERVICE
                // publishes: its default public name and the names assigned beside it are its
                // DNS identity, which a consumer validates a name against.
                for published in service
                    .private_dns_name
                    .iter()
                    .chain(service.private_dns_names.iter())
                {
                    assert!(
                        !published.ends_with(announced_zone)
                            && !published.ends_with(".localhost"),
                        "case {case:?}: a published DNS name may not sit in a zone this \
                         emulator invented, got {published:?}"
                    );
                }
                // Every name the service is assigned includes its default public name, which is
                // the one a private hosted zone answers inside a VPC.
                if let Some(default_name) = service.private_dns_name.as_ref() {
                    assert!(
                        service.private_dns_names.contains(default_name),
                        "case {case:?}: expected the assigned names to carry the default public \
                         name {default_name:?}, got {:?}",
                        service.private_dns_names
                    );
                }
            }
        }
    }
    assert!(
        private_names_seen > 0,
        "the table must exercise the private DNS names of an interface endpoint service, saw \
         {private_names_seen}"
    );
}
