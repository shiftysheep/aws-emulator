// SPDX-License-Identifier: CC0-1.0

//! WHAT a custom domain name publishes for its endpoint, and the NAME that endpoint is known
//! by: the record's OWN minted endpoint id, the `execute-api` label and the Region the record
//! lives in, written over the zone this emulator may announce a name of its own in — read end to
//! end, through the operations.
//!
//! The rule these cases assert, one level above the recorded case (one regional custom domain name
//! whose published value a client could not reach):
//!
//! > `DomainNameConfiguration$ApiGatewayDomainName` is what a client is handed to REACH the
//! > record, so it is the `host:port` of the socket this emulator serves THIS record on. The NAME
//! > API Gateway gives that endpoint — `d-<the id this service minted for the record>.execute-api.<the
//! > Region the record lives in>` over the zone this emulator answers its own names in, carrying no
//! > port — is kept beside it and ANNOUNCED as a name this emulator answers at, which is where a
//! > resolver of this emulator reads the address a record pointed at that name resolves to. The id
//! > is the record's own, so two records are known by two names and served at two addresses; the
//! > Region is the one the creating request was signed for, so a record's name never follows a
//! > later reader's Region; and both are settled by the create, so every reader reports the same
//! > published value.
//!
//! The rows span what the composition generalises over: the Region the create is signed for (one
//! carrying a digit, one of another partition's spelling, one spelled in capitals) and the form of
//! the domain name (a plain name, a wildcard record, a single label). The id in each expectation is
//! read back from the store the create minted it in, never written into the table: an id a run
//! happens to mint is no part of the rule.

use serde_json::{json, Value};

use crate::api_lifecycle::{
    as_str, call_in_region, emulator_with_engine, names_an_endpoint_host,
    publishes_an_endpoint_address, served_domain_name_authority,
};
use crate::domain_name_lifecycle::certificate_arn;

/// The zone an emulator reached in process announces its own names in: the one RFC 6761 reserves
/// for the loopback interface the core binds its listeners on
/// (`service_common::data_plane_addressing::LOOPBACK_ZONE`), which is where a resolver of this
/// emulator answers a name it published.
const ANNOUNCED_ZONE: &str = service_common::data_plane_addressing::LOOPBACK_ZONE;

/// The label API Gateway writes an endpoint host under, in front of the Region — the crate's own
/// constant, so the expectation reads the spelling the handlers publish.
const ENDPOINT_LABEL: &str =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// The service this emulator records as answering at a published endpoint host: this service's
/// own data-plane signing name (`state::EXECUTE_API_LABEL`), which is what a resolver reads to
/// tell a name of this emulator's own from one nothing of it stands behind.
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// One row: the Region the create is signed for and the custom domain name it creates.
struct Row {
    case: &'static str,
    region: &'static str,
    domain: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a Region carrying a digit, and a plain name",
        region: "us-west-2",
        domain: "shop.minted.example.com",
    },
    Row {
        case: "another partition's Region, and a wildcard record",
        region: "eu-central-1",
        domain: "*.stores.minted.example.com",
    },
    Row {
        case: "a Region spelled in capitals, and a single-label name",
        region: "AP-SOUTH-1",
        domain: "internal-minted",
    },
];

/// The `DomainNameId` this service MINTED for `domain`, read out of the shared engine's own store.
///
/// No operation of this model reports the id of a domain name, so the expectation reads it where
/// the create wrote it — which is what makes the assertion "the published host carries THIS
/// record's own id" rather than "it carries some id".
fn minted_endpoint_id(engine: &::std::sync::Arc<engine::InMemoryEngine>, domain: &str) -> String {
    let state = service_com_amazonaws_apigatewayv2_apigatewayv2::state::service_state(&**engine)
        .expect("the engine carries this service's store");
    let store = state.lock();
    store
        .domain_names
        .get(domain)
        .map(|record| record.domain_name_id.clone())
        .unwrap_or_else(|| panic!("expected a record for {domain}"))
}

/// The one `apiGatewayDomainName` every configuration entry of `record` reports.
fn published_host(case: &str, record: &Value) -> String {
    let entries = record
        .get("domainNameConfigurations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !entries.is_empty(),
        "case {case:?}: expected the record's configurations, got {record}"
    );
    let published: Vec<String> = entries
        .iter()
        .map(|entry| as_str(entry, "apiGatewayDomainName"))
        .collect();
    assert!(
        published.iter().all(|value| *value == published[0]),
        "case {case:?}: expected one endpoint host per record, got {published:?}"
    );
    published[0].clone()
}

/// RULE: the published value is the address THIS record is served at, the name its endpoint is
/// known by carries this record's own minted id, the endpoint label and the Region the record
/// lives in, and every reader of the record reports that one published value.
#[tokio::test]
async fn the_published_host_names_this_records_own_endpoint_and_region() {
    let (emulator, engine) = emulator_with_engine();

    let mut published_hosts: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.case;
        let (status, created) = call_in_region(
            &emulator,
            row.region,
            "POST",
            "/v2/domainnames",
            Some(json!({
                "domainName": row.domain,
                "domainNameConfigurations": [{
                    "certificateArn": certificate_arn("minted-endpoint"),
                    "endpointType": "REGIONAL",
                }],
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateDomainName, got {status} {created}"
        );

        let endpoint_name = format!(
            "d-{}.{ENDPOINT_LABEL}.{}.{ANNOUNCED_ZONE}",
            minted_endpoint_id(&engine, row.domain),
            row.region.to_ascii_lowercase()
        );
        assert!(
            names_an_endpoint_host(&endpoint_name),
            "case {case:?}: expected a portless DNS host of the record's own endpoint, got \
             {endpoint_name:?}"
        );
        let expected = served_domain_name_authority(&engine, row.domain);
        let published = published_host(case, &created);
        assert_eq!(
            published, expected,
            "case {case:?}: expected the address this emulator serves the record at, {expected:?}, \
             got {published:?}"
        );
        assert!(
            publishes_an_endpoint_address(&published),
            "case {case:?}: expected the dialable address of the record's own socket, got \
             {published:?}"
        );

        // Every reader reports the one value the create settled, and a reader signed for ANOTHER
        // Region reports the record the Region it was created in serves — the published value is
        // the resource's, not the reader's.
        for (reader, region, uri) in [
            ("GetDomainName", row.region, format!("/v2/domainnames/{}", row.domain)),
            (
                "GetDomainName signed for another Region",
                "us-east-1",
                format!("/v2/domainnames/{}", row.domain),
            ),
            ("GetDomainNames", row.region, "/v2/domainnames".to_string()),
        ] {
            let (status, body) = call_in_region(&emulator, region, "GET", &uri, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from {reader}, got {status} {body}"
            );
            let read = match body.get("items").and_then(Value::as_array) {
                Some(items) => items
                    .iter()
                    .find(|entry| as_str(entry, "domainName") == row.domain)
                    .cloned()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: {reader} omitted the record: {body}")
                    }),
                None => body.clone(),
            };
            let reported = published_host(case, &read);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {reader} to report {expected:?}, got {reported:?}"
            );
        }
        // And the NAME its endpoint is known by STANDS FOR the address this emulator serves the
        // record at: it is recorded as a name this emulator answers at — where a resolver reads
        // which address a record pointed at it resolves to — while the published value carries the
        // port that name itself cannot.
        let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced names")
            .answering_service(&endpoint_name);
        assert_eq!(
            answering.as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected {endpoint_name:?} to be recorded as a name this emulator \
             answers at, got {answering:?}"
        );
        assert!(
            published.parse::<std::net::SocketAddr>().is_ok(),
            "case {case:?}: expected the published value to be an address this emulator serves \
             the record at, got {published:?}"
        );

        published_hosts.push(published);
    }

    // Each record is served on a socket of its own, so no two of them publish one address.
    for (index, host) in published_hosts.iter().enumerate() {
        for (other, another) in published_hosts.iter().enumerate() {
            assert!(
                index == other || host != another,
                "case {:?}: expected every record to publish its own endpoint address, got \
                 {published_hosts:?}",
                ROWS[index].case
            );
        }
    }
}
