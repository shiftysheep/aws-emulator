// SPDX-License-Identifier: CC0-1.0

//! The value a custom domain name publishes for its endpoint is an ADDRESS THIS EMULATOR IS
//! REACHED AT — a value a client handed it can actually connect to.
//!
//! The rule these cases assert, one level above the recorded case (one `REGIONAL` record whose
//! published value was a host in a zone no resolver of this machine answers, so a client that took
//! it as its connection target reached nothing):
//!
//! > `DomainNameConfiguration$ApiGatewayDomainName` is "a domain name for the API" — the endpoint a
//! > caller reaches the custom domain at — so EVERY value of the member is an address this emulator
//! > answers on: the `host:port` of the socket it opened for that record, on the loopback interface
//! > the core binds its listeners on and the port the core assigned. A host AWS publishes its OWN
//! > endpoints at is no value of it — a client handed one leaves the emulated environment carrying
//! > the credentials it holds — and neither is a name of this emulator's own invention, which no
//! > resolver a client of this machine has answers for. The address is recorded as one this emulator
//! > ANSWERS at, so whatever resolves an endpoint a caller was handed reaches this service.
//!
//! The rows span what the rule generalises over: the Region the record was created in (one
//! carrying a digit, another partition's, one spelled in capitals), the form of the domain name (a
//! plain name, a wildcard record, a single label), how many `DomainNameConfigurations` entries the
//! record carries (one, two), and whether the entry names its endpoint type or leaves it to the
//! service's default. Each row is read through every operation that reports the member — the
//! create's own answer, `GetDomainName`, `GetDomainNames` and `UpdateDomainName` — because the
//! value belongs to the record rather than to one answer.
//!
//! The NAME that endpoint is ALSO known by, which this emulator announces beside the address, is
//! pinned by `custom_domain_published_name_stands_for_the_served_address`; what a client dialling
//! the published address is served by is pinned by
//! `custom_domain_published_address_is_dialled_as_published`.

use serde_json::{json, Value};

use service_common::data_plane_addressing::addresses_an_aws_endpoint;

use crate::api_lifecycle::{
    as_str, call_in_region, emulator_with_engine, publishes_an_endpoint_address,
    served_domain_name_authority,
};
use crate::domain_name_lifecycle::certificate_arn;

/// The service this emulator records as answering at a published endpoint: this service's own
/// data-plane signing name, which is what resolves an endpoint a caller was handed to the service
/// that answers there.
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// One row: the Region the record is created in, the domain name created, how many configuration
/// entries the create carries, and whether those entries name their endpoint type.
struct Row {
    case: &'static str,
    region: &'static str,
    domain: &'static str,
    entries: usize,
    /// The `endpointType` each entry names, or `None` to leave it to the service's default.
    endpoint_type: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a plain name in a Region carrying a digit, one entry naming REGIONAL",
        region: "us-west-2",
        domain: "shop.dns-name.example.com",
        entries: 1,
        endpoint_type: Some("REGIONAL"),
    },
    Row {
        case: "a wildcard record in another partition's Region, two entries left to the default",
        region: "eu-central-1",
        domain: "*.stores.dns-name.example.net",
        entries: 2,
        endpoint_type: None,
    },
    Row {
        case: "a single-label record in a Region spelled in capitals",
        region: "AP-SOUTH-1",
        domain: "internal-dns-name",
        entries: 1,
        endpoint_type: Some("REGIONAL"),
    },
];

/// The `domainNameConfigurations` list a row's create carries: `entries` endpoints, each naming
/// its own certificate so no two entries are one value.
fn requested_configurations(row: &Row) -> Value {
    Value::Array(
        (0..row.entries)
            .map(|index| {
                let mut entry = json!({
                    "certificateArn": certificate_arn(&format!("{}-{index}", row.domain)),
                });
                if let Some(endpoint_type) = row.endpoint_type {
                    entry["endpointType"] = json!(endpoint_type);
                }
                entry
            })
            .collect(),
    )
}

/// Every `apiGatewayDomainName` the configuration list of `record` reports, asserting the list is
/// not empty and that its entries agree — the member belongs to the domain name, not to one entry.
fn published_endpoint(case: &str, reader: &str, record: &Value) -> String {
    let entries = record
        .get("domainNameConfigurations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !entries.is_empty(),
        "case {case:?} ({reader}): expected the record's configurations, got {record}"
    );
    let published: Vec<String> = entries
        .iter()
        .map(|entry| as_str(entry, "apiGatewayDomainName"))
        .collect();
    assert!(
        published.iter().all(|value| *value == published[0]),
        "case {case:?} ({reader}): expected one endpoint per record, got {published:?}"
    );
    published[0].clone()
}

/// Assert `published` is an address a client of this machine can connect to — the `host:port` of
/// a socket on the loopback interface the core binds its listeners on — and not a host AWS
/// publishes its own endpoints at.
fn assert_is_an_address_this_emulator_is_reached_at(case: &str, reader: &str, published: &str) {
    assert!(
        publishes_an_endpoint_address(published),
        "case {case:?} ({reader}): expected the address this emulator serves the record at, got \
         {published:?}"
    );
    assert!(
        !addresses_an_aws_endpoint(published),
        "case {case:?} ({reader}): a published endpoint is never one AWS publishes its own \
         endpoints at, got {published:?}"
    );
}

/// RULE: every operation that reports `ApiGatewayDomainName` reports the one address this emulator
/// serves the record at, and this emulator is recorded as answering there.
#[tokio::test]
async fn every_published_endpoint_is_an_address_a_client_can_connect_to() {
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
                "domainNameConfigurations": requested_configurations(row),
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateDomainName, got {status} {created}"
        );
        let published = published_endpoint(case, "CreateDomainName", &created);
        assert_is_an_address_this_emulator_is_reached_at(case, "CreateDomainName", &published);
        // The address is THIS record's own socket, read where the create opened it rather than
        // written into the table: a port one run happens to be given is no part of the rule.
        assert_eq!(
            published,
            served_domain_name_authority(&engine, row.domain),
            "case {case:?}: expected the address of the record's own socket, got {published:?}"
        );

        // A caller handed the published endpoint reaches THIS service: the address is recorded as
        // one this emulator answers at, which is where a client in this process resolving an
        // endpoint it was handed reads that.
        let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced names")
            .answering_service(&published);
        assert_eq!(
            answering.as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected {published:?} to be recorded as an address this emulator \
             answers at, got {answering:?}"
        );

        // Every other operation that reports the member reports the same address: it belongs to
        // the record, so a read, the collection reader and a patch cannot each publish their own.
        let patched = json!({ "routingMode": "ROUTING_RULE_THEN_API_MAPPING" });
        for (reader, method, uri, body) in [
            (
                "GetDomainName",
                "GET",
                format!("/v2/domainnames/{}", row.domain),
                None,
            ),
            (
                "GetDomainNames",
                "GET",
                "/v2/domainnames".to_string(),
                None,
            ),
            (
                "UpdateDomainName",
                "PATCH",
                format!("/v2/domainnames/{}", row.domain),
                Some(patched.clone()),
            ),
        ] {
            let (status, answer) = call_in_region(&emulator, row.region, method, &uri, body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from {reader}, got {status} {answer}"
            );
            let record = match answer.get("items").and_then(Value::as_array) {
                Some(items) => items
                    .iter()
                    .find(|entry| as_str(entry, "domainName") == row.domain)
                    .cloned()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: {reader} omitted the record: {answer}")
                    }),
                None => answer.clone(),
            };
            let reported = published_endpoint(case, reader, &record);
            assert_is_an_address_this_emulator_is_reached_at(case, reader, &reported);
            assert_eq!(
                reported, published,
                "case {case:?}: expected {reader} to report the endpoint the create published \
                 ({published:?}), got {reported:?}"
            );
        }
    }
}
