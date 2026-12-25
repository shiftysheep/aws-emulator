// SPDX-License-Identifier: CC0-1.0

//! The endpoint a custom domain name publishes is one a CLIENT CAN REACH.
//!
//! The rule these cases assert, one level above the recorded case (one regional custom domain name
//! whose published endpoint a client was then asked to point an origin and a DNS record at):
//!
//! > A member that hands a caller the endpoint of a resource to reach later
//! > (`DomainNameConfiguration$ApiGatewayDomainName`) carries the NAME of that endpoint, carrying
//! > no port and no address literal, because what a caller does with the value is write it into a
//! > DNS record or into another service's origin configuration and neither admits one. That name
//! > is announced as a host this emulator ANSWERS at, standing for the `host:port` of the socket it
//! > opened for the record, so a client that resolves the published name through a resolver of this
//! > emulator and opens a connection to the address it stands for ARRIVES.
//!
//! The rows span what the rule generalises over: the form of the domain name (a plain name, a
//! wildcard record, a single label), the Region the record was created in (one carrying a digit,
//! one of another partition, one spelled in capitals) and how many `DomainNameConfigurations`
//! entries the record carries (one, two) — every one of which publishes the same reachable
//! endpoint.
//!
//! What ANSWERS on that address — the TLS terminator, the api mapping and the stage behind it — is
//! pinned by `custom_domain_published_address_is_dialled_as_published` and
//! `custom_domain_tls_mapped_invoke`; what these rows add is the plainest property of the value
//! itself, which is the one the recorded case lost: a connection to it is accepted.

use std::net::Ipv4Addr;
use std::time::Duration;

use serde_json::{json, Value};

use crate::api_lifecycle::{
    as_str, call_in_region, emulator_with_engine, names_an_endpoint_host,
    publishes_an_endpoint_address, served_domain_name_authority,
};
use crate::domain_name_lifecycle::certificate_arn;

/// How long a connection to the published address is waited for before the case is called
/// failed: a generous ceiling for a loopback socket the create already opened, which answers at
/// once — it bounds a hang, and no case is timed against it.
const CONNECT_DEADLINE: Duration = Duration::from_secs(30);

/// The service this emulator records as answering at a published endpoint host: this service's
/// own data-plane signing name (`state::EXECUTE_API_LABEL`), which is what a resolver of this
/// emulator reads to tell a name of its own from one nothing of it stands behind.
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// One row: the record created, and the Region it is created in.
struct Row {
    case: &'static str,
    region: &'static str,
    domain: &'static str,
    /// How many `DomainNameConfigurations` entries the create carries, each of which publishes
    /// the record's one endpoint.
    entries: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "a plain name, in a Region carrying a digit",
        region: "us-west-2",
        domain: "reachable.example.com",
        entries: 1,
    },
    Row {
        case: "a wildcard record, in another partition's Region, carrying two entries",
        region: "eu-central-1",
        domain: "*.reachable.example.net",
        entries: 2,
    },
    Row {
        case: "a single-label name, in a Region spelled in capitals",
        region: "AP-SOUTH-1",
        domain: "reachable",
        entries: 1,
    },
];

/// The `domainNameConfigurations` list a create carries: `entries` endpoints, each naming its own
/// certificate so no two entries are one value.
fn requested_configurations(domain: &str, entries: usize) -> Value {
    Value::Array(
        (0..entries)
            .map(|index| {
                json!({
                    "certificateArn": certificate_arn(&format!("{domain}-{index}")),
                    "endpointType": "REGIONAL",
                })
            })
            .collect(),
    )
}

/// Every `apiGatewayDomainName` the configuration list of `record` reports, in order.
fn published_addresses(case: &str, record: &Value) -> Vec<String> {
    let entries = record
        .get("domainNameConfigurations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !entries.is_empty(),
        "case {case:?}: expected the record's configurations, got {record}"
    );
    entries
        .iter()
        .map(|entry| as_str(entry, "apiGatewayDomainName"))
        .collect()
}

/// RULE: a client that resolves the published endpoint through this emulator's own register and
/// opens a connection to the address it stands for arrives — on every entry of the record's
/// configuration list, whatever the record is named and whichever Region it was created in.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_handed_the_published_endpoint_can_open_a_connection_to_it() {
    let (emulator, engine) = emulator_with_engine();

    for row in ROWS {
        let case = row.case;
        let (status, created) = call_in_region(
            &emulator,
            row.region,
            "POST",
            "/v2/domainnames",
            Some(json!({
                "domainName": row.domain,
                "domainNameConfigurations": requested_configurations(row.domain, row.entries),
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateDomainName, got {status} {created}"
        );

        // A client of the member goes through the READ, so that is where the value under test is
        // taken from.
        let (status, read) = call_in_region(
            &emulator,
            row.region,
            "GET",
            &format!("/v2/domainnames/{}", row.domain),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetDomainName, got {status} {read}"
        );

        let published = published_addresses(case, &read);
        assert_eq!(
            published.len(),
            row.entries,
            "case {case:?}: expected {} configuration entries, got {published:?}",
            row.entries
        );
        for (index, address) in published.iter().enumerate() {
            assert!(
                names_an_endpoint_host(address),
                "case {case:?}: expected configuration {index} to publish the endpoint's own DNS \
                 host name, got {address:?}"
            );
            // What a client resolving that name through a resolver OF this emulator is answered:
            // this service's own plane, which is what makes the name one a caller may point an
            // origin or an alias record at.
            let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
                .expect("the engine vends the register of announced names")
                .answering_service(address);
            assert_eq!(
                answering.as_deref(),
                Some(SERVED_BY),
                "case {case:?}: expected configuration {index} to publish a host this emulator \
                 answers at, got {answering:?} for {address:?}"
            );
            let served_at = served_domain_name_authority(&engine, row.domain);
            assert!(
                publishes_an_endpoint_address(&served_at),
                "case {case:?}: expected configuration {index} to stand for the address this \
                 emulator serves the record at, got {served_at:?}"
            );

            // The property the recorded case lost: a connection to the endpoint the published
            // name stands for is ACCEPTED, so the caller arrives somewhere rather than at a name
            // nothing stands behind. The host is asserted to be the loopback interface the core
            // binds its listeners on before it is dialled, and the dial itself names that
            // interface.
            let dialled: std::net::SocketAddr = served_at.parse().unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: expected configuration {index} to stand for an address, got \
                     {served_at:?}: {error}"
                )
            });
            assert!(
                dialled.ip().is_loopback(),
                "case {case:?}: expected that address to name the loopback interface \
                 the core binds its listeners on, got {served_at:?}"
            );
            let connected = tokio::time::timeout(
                CONNECT_DEADLINE,
                tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, dialled.port())),
            )
            .await;
            match connected {
                Ok(Ok(_stream)) => {}
                Ok(Err(error)) => panic!(
                    "case {case:?}: expected a connection to the published endpoint {address:?} \
                     to be accepted, got {error}"
                ),
                Err(_elapsed) => panic!(
                    "case {case:?}: expected the published endpoint {address:?} to accept a \
                     connection, and none was accepted"
                ),
            }
        }
    }
}
