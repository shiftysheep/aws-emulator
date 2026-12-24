// SPDX-License-Identifier: CC0-1.0

//! "The DNS names for the service" (`ServiceDetail$BaseEndpointDnsNames`, xmlName
//! `baseEndpointDnsNameSet`) of the endpoint services Amazon Web Services offers in a Region, as
//! `DescribeVpcEndpointServices` reports them — driven over the wire the service speaks
//! (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML; README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rule: a base endpoint DNS name is a name a consumer RESOLVES AND DIALS — it writes a name
//! under this one in a `Host` header and uses it as a TLS server name — so the only value that
//! serves the service is an address this process answers on, which is the host this emulator is
//! reached at for the request being served (`crate::state::announced_endpoint_host`). A name in
//! the domain Amazon Web Services publishes the service under resolves nowhere near this emulator
//! or, worse, at genuine infrastructure, and a name this emulator composes UNDER its own address
//! is resolved by nothing on the machine it runs on — so neither is announced. The entries an
//! endpoint of this account reports are a different reading (`VpcEndpoint$DnsEntries`, whose
//! suite is `vpc_endpoint_announced_dns_entries.rs`): they name that ENDPOINT rather than the
//! service a consumer selects through this member.
//!
//! WHICH service and WHICH Region a row is for is carried where this API already carries that
//! identity: the row's own `serviceName`, `serviceId` and `serviceRegion`, and the service's
//! default public name (`ServiceDetail$PrivateDnsName`) — the name a private hosted zone answers
//! inside a VPC — is a different member, reported as the service publishes it.
//!
//! Every row is a distinct input along what that rule generalises over: how many components the
//! label has, which published name family it belongs to (`com.amazonaws`, `aws.api` with a global
//! scope, `api.aws`), whether the service's default public name is its label's host form, how
//! many endpoint types the name is published under and which, and which partition the asking
//! Region belongs to.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::indexed;
use super::wire::{Param, child, child_text, document, set_items};

/// The action every call below drives.
const ACTION: &str = "DescribeVpcEndpointServices";

/// The `ServiceType` member an interface endpoint service reports.
const INTERFACE: &str = "Interface";

/// The `ServiceType` member a gateway endpoint service reports.
const GATEWAY: &str = "Gateway";

/// The Regions the table is driven in: two commercial Regions of different naming, one of AWS
/// China and one of GovCloud, so neither the Region nor the partition it belongs to is fixed —
/// and the name announced is the address this process answers at either way, which is what the
/// rows below check.
const REGIONS: [&str; 4] = ["us-west-2", "eu-central-1", "cn-north-1", "us-gov-west-1"];

/// One row: an endpoint service of the published catalogue and the endpoint types it is reached
/// through.
struct Row {
    case: &'static str,
    /// The service's whole name, with `{region}` standing for the Region the call asks about —
    /// a service answered from one global estate carries its own scope instead.
    service_name: &'static str,
    /// The endpoint types the name is published under, in the order the report carries them.
    types: &'static [&'static str],
}

/// The rows, none of them a service the recordings this suite's rule came from named: a
/// one-component label, a dotted label, a label whose default public name is NOT its own host form
/// (Amazon Kinesis Data Streams answers `com.amazonaws.<region>.kinesis-streams` on
/// `kinesis.<region>.amazonaws.com`), the one label reachable through BOTH kinds of endpoint, a
/// gateway-only label, a service of the `aws.api` family answered from one global estate, and one
/// of the `api.aws` family.
const ROWS: [Row; 7] = [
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
        case: "a label whose default public name is another host",
        service_name: "com.amazonaws.{region}.kinesis-streams",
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

/// Every reported endpoint service as the pair this suite is about: the `ServiceType` members it
/// reports, and its `baseEndpointDnsNameSet` entries — read through the XML parser so one set's
/// items are never read as another's.
fn reported(case: &str, body: &str) -> Vec<(Vec<String>, Vec<String>)> {
    let parsed = document(case, body);
    let Some(set) = child(parsed.root_element(), "serviceDetailSet") else {
        return Vec::new();
    };
    set.children()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .map(|item| {
            let types = set_items(item, "serviceType")
                .into_iter()
                .filter_map(|entry| child_text(entry, "serviceType"))
                .collect();
            let base_names = set_items(item, "baseEndpointDnsNameSet")
                .into_iter()
                .map(|entry| entry.text().unwrap_or_default().to_string())
                .collect();
            (types, base_names)
        })
        .collect()
}

/// One `DescribeVpcEndpointServices` call signed for `region` that has to succeed, and the body it
/// answered.
async fn ok(case: &str, router: &MultiServiceRouter, region: &str, params: &[Param]) -> String {
    let (status, body) = super::ec2_query::call(router, region, ACTION, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    body
}

/// The base endpoint DNS name of each endpoint service published under one name is the host this
/// emulator is reached at — whatever the service's label, the way it is reached and the partition
/// of the Region asked about.
#[tokio::test]
async fn a_base_endpoint_dns_name_is_the_host_this_emulator_is_reached_at() {
    let router = super::ec2_query::emulator().0;
    let announced = super::ec2_query::announced_zone();

    for region in REGIONS {
        for row in &ROWS {
            let name = service_name(row, region);
            let case = format!("{} ({name} asked about in {region})", row.case);
            let body = ok(&case, &router, region, &indexed("ServiceName", &[&name])).await;
            let services = reported(&case, &body);
            // An endpoint service is one (name, endpoint type) pair, so a label reachable both
            // ways carries one row for each.
            assert_eq!(
                services.len(),
                row.types.len(),
                "case {case:?}: expected one endpoint service per type {:?}, got {services:?}",
                row.types
            );
            for ((types, base_names), endpoint_type) in services.iter().zip(row.types) {
                let case = format!("{case} ({endpoint_type})");
                assert_eq!(
                    types.as_slice(),
                    [(*endpoint_type).to_string()].as_slice(),
                    "case {case:?}: a row reports the one type it is reached through, got \
                     {types:?}"
                );
                let expected = vec![announced.to_string()];
                assert_eq!(
                    base_names, &expected,
                    "case {case:?}: expected the base endpoint DNS names {expected:?}, got \
                     {base_names:?}"
                );
            }
        }
    }
}

/// The services whose FIPS 140 endpoint Amazon Web Services publishes as an endpoint service of
/// its own, by the two labels each is published under — the plain API and the FIPS one, whose own
/// label already names that endpoint.
const FIPS_SIBLINGS: [(&str, &str); 3] = [
    ("kms", "kms-fips"),
    ("elasticfilesystem", "elasticfilesystem-fips"),
    ("healthlake", "healthlake-fips"),
];

/// A query naming a service AND the FIPS endpoint published beside it reports one row for each,
/// in name order, each announcing the host this emulator is reached at.
#[tokio::test]
async fn a_query_naming_a_service_and_its_fips_endpoint_reports_a_row_for_each() {
    let router = super::ec2_query::emulator().0;
    let announced = super::ec2_query::announced_zone();
    let region = REGIONS[0];

    for (plain, fips) in FIPS_SIBLINGS {
        let names = [
            format!("com.amazonaws.{region}.{plain}"),
            format!("com.amazonaws.{region}.{fips}"),
        ];
        let case = format!("{plain} and {fips} named together in {region}");
        let asked: Vec<&str> = names.iter().map(String::as_str).collect();
        let body = ok(&case, &router, region, &indexed("ServiceName", &asked)).await;
        let services = reported(&case, &body);
        // Each name carries one interface endpoint service, so the query reports two rows —
        // in the order the catalogue walks, which is by name.
        let expected: Vec<Vec<String>> = vec![vec![announced.to_string()]; 2];
        let reported_base_names: Vec<Vec<String>> = services
            .iter()
            .map(|(_, base_names)| base_names.clone())
            .collect();
        assert_eq!(
            reported_base_names, expected,
            "case {case:?}: expected one row per name with the base endpoint DNS names \
             {expected:?}, got {reported_base_names:?}"
        );
    }
}

/// Every name the whole catalogue of a Region reports is the address this process answers at, and
/// never a name in a zone Amazon Web Services serves — which resolves nowhere near this emulator
/// or at genuine infrastructure. A page of the catalogue rather than a name-scoped query, so
/// nothing of the rule above rests on the request naming the service.
#[tokio::test]
async fn every_catalogued_base_endpoint_dns_name_is_the_address_this_process_answers_at() {
    let router = super::ec2_query::emulator().0;
    let announced = super::ec2_query::announced_zone();

    for region in REGIONS {
        let case = format!("the catalogue of {region}");
        let mut seen = 0usize;
        for (types, base_names) in reported(&case, &ok(&case, &router, region, &[]).await) {
            for base_name in &base_names {
                seen += 1;
                assert_eq!(
                    base_name, announced,
                    "case {case:?}: expected a {types:?} service's base endpoint DNS name to be \
                     the host this emulator is reached at {announced:?}, got {base_name:?}"
                );
            }
        }
        assert!(
            seen > 1,
            "case {case:?}: expected the catalogue to report base endpoint DNS names, got {seen}"
        );
    }
}
