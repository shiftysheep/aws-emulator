// SPDX-License-Identifier: CC0-1.0

//! The endpoint a custom domain name publishes is one a CLIENT CAN REACH.
//!
//! The rule these cases assert, one level above the recorded case (one regional custom domain name
//! whose published endpoint a client was then asked to connect to and could not):
//!
//! > A member that hands a caller the endpoint of a resource to reach later
//! > (`DomainNameConfiguration$ApiGatewayDomainName`) carries an address on the machine this
//! > emulator runs on — the `host:port` of the socket it opened for that record — so a client that
//! > takes the value out of the control plane and opens a connection to it ARRIVES. A name of this
//! > emulator's own is not such a value: nothing on a client's machine resolves one, and the port
//! > the record is served on is not in it, so a client handed one can open no connection at all
//! > while the control plane reports the domain name AVAILABLE.
//!
//! The rows span what the rule generalises over: the form of the domain name (a plain name, a
//! wildcard record, a single label), the Region the record was created in (one carrying a digit,
//! one of another partition, one spelled in capitals) and how many `DomainNameConfigurations`
//! entries the record carries (one, two) — every one of which publishes the same reachable
//! address.
//!
//! What ANSWERS on that address — the TLS terminator, the api mapping and the stage behind it — is
//! pinned by `custom_domain_published_address_is_dialled_as_published` and
//! `custom_domain_tls_mapped_invoke`; what these rows add is the plainest property of the value
//! itself, which is the one the recorded case lost: a connection to it is accepted.

use std::net::Ipv4Addr;
use std::time::Duration;

use serde_json::{json, Value};

use crate::api_lifecycle::{
    as_str, call_in_region, emulator_with_engine, publishes_an_endpoint_address,
    served_domain_name_authority,
};
use crate::domain_name_lifecycle::certificate_arn;

/// How long a connection to the published address is waited for before the case is called
/// failed: a generous ceiling for a loopback socket the create already opened, which answers at
/// once — it bounds a hang, and no case is timed against it.
const CONNECT_DEADLINE: Duration = Duration::from_secs(30);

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

/// RULE: a client that reads the published endpoint out of the control plane and opens a
/// connection to it arrives — on every entry of the record's configuration list, whatever the
/// record is named and whichever Region it was created in.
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
                publishes_an_endpoint_address(address),
                "case {case:?}: expected configuration {index} to publish an address a client can \
                 dial, got {address:?}"
            );
            assert_eq!(
                address,
                &served_domain_name_authority(&engine, row.domain),
                "case {case:?}: expected configuration {index} to publish the address this \
                 emulator serves the record at, got {address:?}"
            );

            // The property the recorded case lost: a connection to the published value is
            // ACCEPTED, so the caller arrives somewhere rather than at a name nothing resolves.
            // The host is asserted to be the loopback interface the core binds its listeners on
            // before it is dialled, and the dial itself names that interface.
            let dialled: std::net::SocketAddr = address.parse().unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: expected configuration {index} to publish an address, got \
                     {address:?}: {error}"
                )
            });
            assert!(
                dialled.ip().is_loopback(),
                "case {case:?}: expected the published address to name the loopback interface \
                 the core binds its listeners on, got {address:?}"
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
