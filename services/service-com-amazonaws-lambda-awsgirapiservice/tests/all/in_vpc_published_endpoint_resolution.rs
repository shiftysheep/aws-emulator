// SPDX-License-Identifier: CC0-1.0

//! A record of a caller's OWN, pointed at an endpoint this emulator published, resolved the only
//! way such a record can be: from inside the VPC its private hosted zone is associated with, by a
//! handler that asks that VPC's own Amazon-provided resolver.
//!
//! RULE: a resolver answering inside a VPC FOLLOWS a chain past the zone that holds it — a private
//! hosted zone holding a `CNAME` whose canonical name it does not hold answers the alias alone,
//! and the resolver "returns the CNAME and then resolves the name it points at" — and a canonical
//! name that is an ENDPOINT this emulator published for a resource's data plane resolves to the
//! addresses that endpoint is reached at FROM INSIDE THAT VPC — a globally routable address for an
//! endpoint this emulator serves on the loopback interface the core binds its listeners on, never a
//! loopback address, which in any VPC is the querying client's own machine. Inside a VPC holding an
//! AVAILABLE interface VPC endpoint
//! created with private DNS to the service answering at that endpoint, those addresses are the
//! endpoint network interfaces' own: "the private hosted zone contains a record set for the
//! default public DNS name for the service for the Region"
//! (`CreateVpcEndpointRequest$PrivateDnsEnabled`), so traffic a client sends that service inside
//! the VPC stays private. A canonical name nothing of this emulator published resolves to nothing
//! at all, and a name the zone holds a record set at is answered out of the zone as it always was.
//!
//! The endpoint the rows below point at is a REGIONAL custom domain name's: what API Gateway
//! publishes for one is the value "you set up this association by adding a DNS record that points
//! the custom domain name to this regional domain name" (`DomainName$regionalDomainName`), which
//! is exactly the record this suite writes, and the name kept beside that value is announced for
//! the same endpoint — so both forms of the published endpoint are asked for here.
//!
//! Five crates have to agree for that to hold: Amazon EC2 owns the VPC, its subnets, the interface
//! Lambda attaches the function through and the interface endpoint's own interfaces; Route 53 owns
//! the private hosted zone and its records; Route 53 Resolver owns the in-VPC DNS data plane;
//! API Gateway owns the custom domain name and the endpoint it published; and Lambda runs the
//! handler whose query reaches the resolver. Every VPC, subnet, group, zone, record set, endpoint
//! and custom domain name below was minted by the service that owns it, through that service's own
//! API.
//!
//! The rows differ along what the rule generalises over: which form of the published endpoint the
//! caller's record points at (the `host:port` the member carries, the name announced beside it),
//! whether anything of this emulator answers at the value pointed at, and whether the name is one
//! the zone holds a record set for itself — each asked both BEFORE and AFTER the interface
//! endpoint that privatises the service comes into service.
//!
//! This test RUNS a handler, so it takes the one invocation stream the suites that run handlers
//! share ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::function_lifecycle::{Answer, REGION};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::private_zone_in_vpc_resolution::{
    answered, create_probe_function, probed, query, record_change, route53_client, Emulator,
    Network, RCODE_NOERROR, TYPE_A, TYPE_CNAME,
};
use crate::vpc_attachment_interfaces::ec2_client;

/// The router picks a service by the SigV4 credential scope's service field, so the control-plane
/// calls this suite makes to API Gateway carry one naming `apigateway` in the Region above.
/// Neither the key id nor the signature is a credential: the harness turns request authentication
/// off, exactly as the emulator runs it unless started with authentication on.
const API_GATEWAY_AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/apigateway/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// The private hosted zone the caller's own records live in, under a top-level domain the root
/// zone never delegates (RFC 6761 §6 reserves `test`), and the custom domain name created under
/// it.
const ZONE: &str = "frontdoor.example.test";
const DOMAIN: &str = "api.frontdoor.example.test";

/// The name whose record points at the NAME announced beside the published address, and the one
/// whose record points at a value nothing of this emulator answers at.
const NAME_TARGET: &str = "named.frontdoor.example.test";
const FOREIGN_TARGET: &str = "elsewhere.frontdoor.example.test";

/// A value no service of this emulator published anything at: an address in the block RFC 5737
/// reserves for documentation, with a port, which is the form a published endpoint carries.
const UNPUBLISHED_ENDPOINT: &str = "203.0.113.9:8443";

/// A name the zone holds a record set of its own at, which the rows leave untouched.
const ZONE_NAME: &str = "app.frontdoor.example.test";
const ZONE_ADDRESS: &str = "10.61.1.77";

/// The ranges this suite's VPC and its two subnets run in: the probe function sits in the first
/// subnet, and the interface endpoint is served through both, so its interfaces hold one address
/// out of each.
const VPC_CIDR: &str = "10.61.0.0/16";
const FIRST_SUBNET_CIDR: &str = "10.61.1.0/24";
const SECOND_SUBNET_CIDR: &str = "10.61.2.0/24";

/// The endpoint service the interface endpoint below is created to: the API Gateway invoke plane,
/// which is the service a custom domain name's own endpoint answers for.
fn execute_api_service_name() -> String {
    format!("com.amazonaws.{REGION}.execute-api")
}

/// How long the rows wait for the interface endpoint to come into service, and how often they look
/// again. The endpoint leaves `pending` when the clock the create started says so, so the wait is
/// for that CONDITION with a deadline far above the span rather than for a span of its own.
const ENDPOINT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);
const ENDPOINT_POLL: std::time::Duration = std::time::Duration::from_millis(50);

/// Lambda, Amazon EC2, Route 53, Route 53 Resolver and API Gateway on ONE shared engine, exactly
/// as the router mounts them.
fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Pinned off so the suite does not depend on how the emulator process was started; what is
    // asserted here is what the resolver answers, not the emulator's SigV4 check.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_route53resolver_route53resolver::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    let callback = EmbeddedEmulator::from_router(router.clone());
    Emulator {
        ec2: ec2_client(&callback),
        route53: route53_client(&callback),
        engine,
        router,
    }
}

/// One control-plane call to API Gateway, dispatched through the same router a socket-served
/// request goes through.
async fn api_gateway(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the request body must serialize")
    };
    let host = format!("apigateway.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://{host}{uri}"))
        .header("host", &host)
        .header("authorization", API_GATEWAY_AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// The value `CreateDomainName` published for the REGIONAL custom domain name `DOMAIN`, asserted
/// to be the one `GetDomainName` reports as well — the record a caller points its own DNS record
/// at has to be the one every reader reports.
async fn published_regional_endpoint(emulator: &Emulator) -> String {
    let created = api_gateway(
        &emulator.router,
        "POST",
        "/domainnames",
        &json!({
            "domainName": DOMAIN,
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "securityPolicy": "TLS_1_2",
            "regionalCertificateArn": format!(
                "arn:aws:acm:{REGION}:000000000000:certificate/\
                 11111111-2222-3333-4444-555555555555"
            ),
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "expected 201 from CreateDomainName, got {} ({})",
        created.status,
        created.json()
    );
    let published = created
        .string("regionalDomainName")
        .unwrap_or_else(|| panic!("CreateDomainName must publish a regionalDomainName: {}", created.json()));
    let read = api_gateway(
        &emulator.router,
        "GET",
        &format!("/domainnames/{DOMAIN}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "expected 200 from GetDomainName, got {} ({})",
        read.status,
        read.json()
    );
    assert_eq!(
        read.string("regionalDomainName").as_deref(),
        Some(published.as_str()),
        "expected GetDomainName to report the published endpoint {published:?}, got {}",
        read.json()
    );
    published
}

/// The NAME this emulator announced for that same endpoint, kept beside the published value in the
/// record API Gateway stored — the other form a caller's own record may point at.
fn announced_endpoint_host(emulator: &Emulator) -> String {
    use service_com_amazonaws_apigateway_backplanecontrolservice::state::{
        domain_name_key, service_state,
    };

    let state = service_state(&*emulator.engine).expect("the engine carries API Gateway's store");
    let host = state
        .lock()
        .domain_names
        .get(&domain_name_key(DOMAIN, None))
        .and_then(|record| record.published_host.clone());
    host.unwrap_or_else(|| panic!("expected an announced endpoint host for {DOMAIN}"))
}

/// The private hosted zone holding the caller's own records, associated with `network`'s VPC at
/// creation: one `CNAME` per form the rows point at, and one address record set of the zone's own.
async fn private_zone(emulator: &Emulator, network: &Network, published: &str, announced: &str) {
    let created = emulator
        .route53
        .create_hosted_zone()
        .name(ZONE)
        .caller_reference(format!("published-endpoint-{}", network.vpc))
        .hosted_zone_config(
            aws_sdk_route53::types::HostedZoneConfig::builder()
                .private_zone(true)
                .comment("the zone the caller's own records live in")
                .build(),
        )
        .vpc(
            aws_sdk_route53::types::Vpc::builder()
                .vpc_id(&network.vpc)
                .vpc_region(aws_sdk_route53::types::VpcRegion::from(REGION))
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("Route 53 must create the private zone: {error:?}"));
    let zone_id = created
        .hosted_zone()
        .map(|zone| zone.id().to_string())
        .expect("CreateHostedZone must report the zone it minted");
    let changes = aws_sdk_route53::types::ChangeBatch::builder()
        .changes(record_change(DOMAIN, "CNAME", published))
        .changes(record_change(NAME_TARGET, "CNAME", announced))
        .changes(record_change(FOREIGN_TARGET, "CNAME", UNPUBLISHED_ENDPOINT))
        .changes(record_change(ZONE_NAME, "A", ZONE_ADDRESS))
        .build()
        .expect("the change batch must build");
    emulator
        .route53
        .change_resource_record_sets()
        .hosted_zone_id(&zone_id)
        .change_batch(changes)
        .send()
        .await
        .unwrap_or_else(|error| panic!("Route 53 must write the zone's records: {error:?}"));
}

/// Create a second subnet in `network`'s VPC, in ANOTHER Availability Zone, so the interface
/// endpoint below is served through two of them and holds one interface in each — "VPC endpoint
/// subnets should be in different availability zones supported by the VPC endpoint service".
async fn second_subnet(emulator: &Emulator, network: &Network) -> String {
    let described = emulator
        .ec2
        .describe_subnets()
        .subnet_ids(&network.subnet)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must describe the first subnet: {error:?}"));
    let held = described
        .subnets()
        .first()
        .and_then(aws_sdk_ec2::types::Subnet::availability_zone)
        .expect("DescribeSubnets must report the zone the first subnet sits in")
        .to_string();
    let zones = emulator
        .ec2
        .describe_availability_zones()
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must describe the Region's zones: {error:?}"));
    let elsewhere = zones
        .availability_zones()
        .iter()
        .filter_map(aws_sdk_ec2::types::AvailabilityZone::zone_name)
        .find(|zone| *zone != held)
        .unwrap_or_else(|| panic!("the Region must publish a zone beside {held}"))
        .to_string();
    let created = emulator
        .ec2
        .create_subnet()
        .vpc_id(&network.vpc)
        .cidr_block(SECOND_SUBNET_CIDR)
        .availability_zone(&elsewhere)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must create the second subnet: {error:?}"));
    created
        .subnet()
        .and_then(aws_sdk_ec2::types::Subnet::subnet_id)
        .expect("CreateSubnet must report the subnet it minted")
        .to_string()
}

/// Create the execute-api INTERFACE endpoint with private DNS in both subnets, wait for it to come
/// into service, and answer the private addresses of its network interfaces, sorted — read back
/// through Amazon EC2's own `DescribeVpcEndpoints` and `DescribeNetworkInterfaces`, so they are the
/// addresses that service holds rather than any this suite composed.
async fn private_endpoint_addresses(
    emulator: &Emulator,
    network: &Network,
    second: &str,
) -> Vec<String> {
    // "Enabling private DNS requires both enableDnsSupport and enableDnsHostnames VPC attributes
    // set to true": the attribute a VPC does not have by default is turned on through Amazon
    // EC2's own API, as a caller enabling private DNS does.
    emulator
        .ec2
        .modify_vpc_attribute()
        .vpc_id(&network.vpc)
        .enable_dns_hostnames(
            aws_sdk_ec2::types::AttributeBooleanValue::builder()
                .value(true)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must enable DNS hostnames on the VPC: {error:?}"));
    let created = emulator
        .ec2
        .create_vpc_endpoint()
        .vpc_id(&network.vpc)
        .service_name(execute_api_service_name())
        .vpc_endpoint_type(aws_sdk_ec2::types::VpcEndpointType::Interface)
        .private_dns_enabled(true)
        .subnet_ids(&network.subnet)
        .subnet_ids(second)
        .security_group_ids(&network.group)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must create the interface endpoint: {error:?}"));
    let endpoint_id = created
        .vpc_endpoint()
        .and_then(aws_sdk_ec2::types::VpcEndpoint::vpc_endpoint_id)
        .expect("CreateVpcEndpoint must report the endpoint it minted")
        .to_string();

    // The endpoint leaves `pending` when the clock the create started says so: look again until
    // it is in service, which is the state its interfaces answer in.
    let deadline = tokio::time::Instant::now() + ENDPOINT_DEADLINE;
    let interfaces = loop {
        let described = emulator
            .ec2
            .describe_vpc_endpoints()
            .vpc_endpoint_ids(&endpoint_id)
            .send()
            .await
            .unwrap_or_else(|error| panic!("EC2 must describe the interface endpoint: {error:?}"));
        let endpoint = described
            .vpc_endpoints()
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("DescribeVpcEndpoints must report {endpoint_id}"));
        if endpoint.state().map(aws_sdk_ec2::types::State::as_str) == Some("available") {
            break endpoint
                .network_interface_ids()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "expected the interface endpoint to come into service, it is still {:?}",
            endpoint.state()
        );
        tokio::time::sleep(ENDPOINT_POLL).await;
    };
    assert_eq!(
        interfaces.len(),
        2,
        "expected one endpoint network interface per subnet, got {interfaces:?}"
    );

    let described = emulator
        .ec2
        .describe_network_interfaces()
        .set_network_interface_ids(Some(interfaces.clone()))
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must describe the endpoint's interfaces: {error:?}"));
    let mut addresses: Vec<String> = described
        .network_interfaces()
        .iter()
        .filter_map(|interface| interface.private_ip_address().map(ToString::to_string))
        .collect();
    addresses.sort();
    assert_eq!(
        addresses.len(),
        interfaces.len(),
        "expected a private address on every endpoint interface, got {addresses:?}"
    );
    addresses
}

/// One row: the name a probe asks about and the records the answer must carry, before and after
/// the interface endpoint comes into service.
struct Row {
    case: &'static str,
    /// The name the caller asks the resolver about.
    name: &'static str,
    /// The alias the zone answers with, as the wire carries it (fully qualified), or `None` for a
    /// name the zone holds an address at directly.
    alias: Option<String>,
    /// The addresses the chain resolves to BEFORE any interface endpoint exists.
    before: Vec<String>,
    /// The addresses it resolves to once the endpoint is in service — the endpoint's own
    /// interfaces, where the value points at an endpoint of the privatised service.
    privatised: bool,
}

/// The records a row expects: the alias it chains through, then one address record per address.
fn expected(row: &Row, addresses: &[String]) -> Vec<(u64, String)> {
    let mut records: Vec<(u64, String)> = Vec::new();
    if let Some(alias) = &row.alias {
        records.push((u64::from(TYPE_CNAME), alias.clone()));
    }
    records.extend(
        addresses
            .iter()
            .map(|address| (u64::from(TYPE_A), address.clone())),
    );
    records
}

/// RULE: see the module documentation — a chain is followed past the zone that holds it, a
/// canonical name that is an endpoint this emulator published resolves to the addresses that
/// endpoint is reached at, and an available interface endpoint with private DNS makes those the
/// addresses of its own network interfaces.
#[tokio::test]
async fn a_record_pointed_at_a_published_endpoint_resolves_inside_the_vpc() {
    let _stream = one_invocation_stream_at_a_time().await;
    let emulator = emulator();
    let network = crate::private_zone_in_vpc_resolution::network(
        &emulator.ec2,
        "the VPC the caller's zone is associated with",
        VPC_CIDR,
        FIRST_SUBNET_CIDR,
        "published-endpoint-probe",
    )
    .await;
    let second = second_subnet(&emulator, &network).await;
    let published = published_regional_endpoint(&emulator).await;
    let announced = announced_endpoint_host(&emulator);
    private_zone(&emulator, &network, &published, &announced).await;
    create_probe_function(&emulator, "published-endpoint-probe", &network).await;

    // The loopback interface is where the core binds every listener it opens, and from inside a
    // VPC that interface is reached at the globally routable address this emulator's own
    // endpoints stand at there — never at a loopback address, which in any VPC is the querying
    // client's own machine. It lies OUTSIDE the VPC's own range, which is what makes the
    // privatised answer below a different answer.
    let served =
        vec![::service_common::data_plane_addressing::IN_VPC_SERVED_ADDRESS.to_string()];
    let rows: &[Row] = &[
        Row {
            case: "the caller's record pointed at the published regional endpoint",
            name: DOMAIN,
            alias: Some(format!("{published}.")),
            before: served.clone(),
            privatised: true,
        },
        Row {
            case: "a record pointed at the name announced beside that endpoint",
            name: NAME_TARGET,
            alias: Some(format!("{announced}.")),
            before: served.clone(),
            privatised: true,
        },
        Row {
            case: "a record pointed at a value nothing of this emulator published",
            name: FOREIGN_TARGET,
            alias: Some(format!("{UNPUBLISHED_ENDPOINT}.")),
            before: Vec::new(),
            privatised: false,
        },
        Row {
            case: "a name the zone holds an address at itself",
            name: ZONE_NAME,
            alias: None,
            before: vec![ZONE_ADDRESS.to_string()],
            privatised: false,
        },
    ];

    let probes: Vec<Value> = rows
        .iter()
        .map(|row| query("tcp", &network.resolver, row.name, TYPE_A))
        .collect();
    let results = probed(&emulator, "published-endpoint-probe", &probes).await;
    for (row, result) in rows.iter().zip(results.iter()) {
        let (rcode, records) = answered(row.case, result);
        assert_eq!(
            rcode, RCODE_NOERROR,
            "case {:?}: expected response code {RCODE_NOERROR}, got {rcode} ({result})",
            row.case
        );
        let wanted = expected(row, &row.before);
        assert_eq!(
            records, wanted,
            "case {:?}: expected the answer {wanted:?} before any interface endpoint exists, got \
             {records:?} ({result})",
            row.case
        );
        for address in &row.before {
            if !row.privatised {
                continue;
            }
            assert!(
                !address.starts_with("10.61."),
                "case {:?}: expected an address outside the VPC's own range before any interface \
                 endpoint exists, got {address:?}",
                row.case
            );
        }
    }

    // With an available execute-api interface endpoint carrying private DNS, the very same
    // queries answer that endpoint's own interface addresses, and nothing else changes.
    let privatised = private_endpoint_addresses(&emulator, &network, &second).await;
    for address in &privatised {
        assert!(
            address.starts_with("10.61."),
            "expected the endpoint's interfaces to hold addresses of the VPC, got {address:?}"
        );
    }
    let results = probed(&emulator, "published-endpoint-probe", &probes).await;
    for (row, result) in rows.iter().zip(results.iter()) {
        let (rcode, records) = answered(row.case, result);
        assert_eq!(
            rcode, RCODE_NOERROR,
            "case {:?}: expected response code {RCODE_NOERROR} with the endpoint in service, got \
             {rcode} ({result})",
            row.case
        );
        let answers = if row.privatised {
            privatised.clone()
        } else {
            row.before.clone()
        };
        let wanted = expected(row, &answers);
        let mut sorted = records.clone();
        sorted.sort();
        let mut sorted_wanted = wanted.clone();
        sorted_wanted.sort();
        assert_eq!(
            sorted, sorted_wanted,
            "case {:?}: expected the answer {wanted:?} with the endpoint in service, got \
             {records:?} ({result})",
            row.case
        );
    }
}
