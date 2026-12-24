// SPDX-License-Identifier: CC0-1.0

//! Where the FIPS endpoint of a published endpoint service appears, driven over the wire the
//! service actually speaks: `ec2Query` (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: "the private DNS names assigned to the VPC endpoint service"
//! (`smithy_query(query="doc",shape="ServiceDetail",member="PrivateDnsNames")`) is EVERY name
//! the service answers its API on, which is its own default public name in each DOMAIN it is
//! named in — a service named under `<host>.<region>.amazonaws.com` answers the same API on its
//! dual-stack `<host>.<region>.api.aws` name when Amazon Web Services publishes a dual-stack
//! endpoint for it, while a service whose own name is already under that domain has the one
//! domain.
//!
//! A FIPS endpoint is NOT one of those names: a service that answers one publishes it as an
//! endpoint SERVICE of its own — `com.amazonaws.<region>.<service>-fips`, a row of the catalogue
//! beside the plain service's — and that row reports that endpoint's host as its own name. So no
//! service's name set carries a name derived from another service's.
//!
//! The same DERIVATION answers what an interface endpoint with private DNS on intercepts for
//! its service, a private hosted zone carrying "a record set for the default public DNS name
//! for the service" (`CreateVpcEndpointRequest$PrivateDnsEnabled`) — so the second test drives
//! the create and counts the entries the endpoint carries for the service rather than writing
//! the names down twice. The NAME each entry carries is
//! `vpc_endpoint_announced_dns_entries.rs`'s rule.
//!
//! The rows span what the rule generalises over: a one-component label, a DOTTED label whose
//! host form reverses its components, a label that already names a FIPS endpoint, a service of
//! the `api.aws` name family, and a service that publishes no default public name at all.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, indexed};
use super::wire::param;

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// One row: a published endpoint service and the names it must report as assigned to it, in
/// order, with `{region}` standing for the Region the call is made in.
struct Row {
    case: &'static str,
    service_name: &'static str,
    published: &'static [&'static str],
    /// How many of those names ONE ENDPOINT's private hosted zones answer: the service's
    /// DEFAULT public name on each domain it answers it — two for a service named under
    /// `amazonaws.com` that also answers its dual-stack name, one for a service whose own name
    /// is already under `api.aws`.
    intercepted: usize,
}

/// The services under test, with the names each publishes.
const ROWS: [Row; 5] = [
    Row {
        case: "a one-component label",
        service_name: "com.amazonaws.{region}.sqs",
        published: &["sqs.{region}.amazonaws.com", "sqs.{region}.api.aws"],
        intercepted: 2,
    },
    Row {
        // `com.amazonaws.<region>.codeartifact.repositories` is the service reached at
        // `repositories.codeartifact.<region>.…`: its host form reverses the dotted label, and
        // the set it publishes is that host in each domain it is named in.
        case: "a dotted label, whose host form reverses it",
        service_name: "com.amazonaws.{region}.codeartifact.repositories",
        published: &[
            "repositories.codeartifact.{region}.amazonaws.com",
            "repositories.codeartifact.{region}.api.aws",
        ],
        intercepted: 2,
    },
    Row {
        // The FIPS endpoint of AWS KMS is published as an endpoint service of its own, and the
        // name IT publishes is its own label's host form — the one place a `-fips` host is
        // reported, rather than beside the plain service's name.
        case: "a label that already names a FIPS endpoint",
        service_name: "com.amazonaws.{region}.kms-fips",
        published: &["kms-fips.{region}.amazonaws.com", "kms-fips.{region}.api.aws"],
        intercepted: 2,
    },
    Row {
        case: "a service of the api.aws name family",
        service_name: "api.aws.{region}.cassandra-streams",
        published: &["cassandra-streams.{region}.api.aws"],
        intercepted: 1,
    },
    Row {
        // A gateway service is reached through its prefix list in a route table: it publishes
        // no default public name, so it reports no name set at all.
        case: "a service that publishes no default public name",
        service_name: "com.amazonaws.{region}.dynamodb",
        published: &[],
        intercepted: 0,
    },
];

/// `value` with `{region}` replaced by the Region under test.
fn in_region(value: &str) -> String {
    value.replace("{region}", REGION)
}

/// The names `DescribeVpcEndpointServices` reports as assigned to `service_name`, in the order
/// it reports them — read out of each `privateDnsNameSet` so the service's own
/// `privateDnsName` member is never mistaken for one of them.
async fn published_names(
    case: &str,
    router: &MultiServiceRouter,
    service_name: &str,
) -> Vec<String> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeVpcEndpointServices",
        &indexed("ServiceName", &[service_name]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for {service_name}, got {status} with body {body}"
    );
    elements(&body, "privateDnsNameSet")
        .iter()
        .flat_map(|set| elements(set, "privateDnsName"))
        .collect()
}

/// Rule: the catalog reports every name the service answers on — its own host in each domain it
/// is named in, and no name belonging to another endpoint service, a FIPS endpoint's included.
#[tokio::test]
async fn the_catalog_reports_the_names_the_service_itself_answers_on() {
    let router = super::ec2_query::emulator().0;

    for row in &ROWS {
        let service_name = in_region(row.service_name);
        let case = format!("{} ({service_name})", row.case);
        let expected: Vec<String> = row.published.iter().map(|name| in_region(name)).collect();
        let reported = published_names(&case, &router, &service_name).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the assigned names {expected:?}, got {reported:?}"
        );
        // A service whose own label does not name a FIPS endpoint publishes no FIPS host at all:
        // that endpoint, where it exists, is a catalogue row of its own.
        if !service_name.contains("-fips") {
            for name in &reported {
                assert!(
                    !name.contains("-fips"),
                    "case {case:?}: a service that is not itself a FIPS endpoint must publish no \
                     FIPS host, got {reported:?}"
                );
            }
        }
    }
}

/// Rule: an interface endpoint with private DNS on intercepts the service's DEFAULT public name
/// on each domain it answers it — one entry per such name beside the endpoint's own regional and
/// zonal entries.
#[tokio::test]
async fn an_interface_endpoint_intercepts_the_services_default_name_on_each_domain() {
    let router = super::ec2_query::emulator().0;
    let case = "the network";

    let (status, body) = call(
        &router,
        REGION,
        "CreateVpc",
        &[param("CidrBlock", "10.93.0.0/16")],
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: expected a VPC, got {body}");
    let vpc_id = element(&body, "vpcId").expect("the created VPC carries an id");
    // A VPC you create has DNS hostnames off, and a private hosted zone needs them on.
    let (status, body) = call(
        &router,
        REGION,
        "ModifyVpcAttribute",
        &[
            param("VpcId", &vpc_id),
            param("EnableDnsHostnames.Value", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the attribute set, got {body}"
    );
    let (status, body) = call(
        &router,
        REGION,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", "10.93.1.0/24"),
            param("AvailabilityZone", &format!("{REGION}a")),
        ],
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: expected a subnet, got {body}");
    let subnet_id = element(&body, "subnetId").expect("the created subnet carries an id");

    // Every row whose service publishes names at all, each reached through an interface
    // endpoint of its own in the one network.
    for row in ROWS.iter().filter(|row| !row.published.is_empty()) {
        let service_name = in_region(row.service_name);
        let case = format!("an endpoint to {service_name}");
        let published = published_names(&case, &router, &service_name).await;
        let (status, body) = call(
            &router,
            REGION,
            "CreateVpcEndpoint",
            &[
                param("VpcId", &vpc_id),
                param("ServiceName", &service_name),
                param("VpcEndpointType", "Interface"),
                param("PrivateDnsEnabled", "true"),
                param("SubnetId.1", &subnet_id),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the endpoint to be created, got {status} with {body}"
        );
        let endpoint_id = element(&body, "vpcEndpointId").expect("the endpoint carries an id");
        let answered = elements(&body, "dnsName");
        // One regional entry, one for the endpoint's one subnet, and one per name its private
        // hosted zones answer — each of those carried exactly as the catalogue publishes it, a
        // private hosted zone answering the service's own name
        // (`vpc_endpoint_announced_dns_entries.rs` owns the name each entry carries).
        let expected_entries = 2 + row.intercepted;
        assert_eq!(
            answered.len(),
            expected_entries,
            "case {case:?}: expected {expected_entries} DNS entries for the {} name(s) this \
             endpoint intercepts of {published:?}, got {answered:?}",
            row.intercepted
        );
        assert_eq!(
            answered[2..],
            published[..],
            "case {case:?}: expected the endpoint to answer on every name the catalogue publishes \
             for the service, got {answered:?}"
        );
        assert!(
            !endpoint_id.is_empty(),
            "case {case:?}: expected the created endpoint to carry an id, got {body}"
        );
    }
}
