// SPDX-License-Identifier: CC0-1.0

//! The NAME this emulator composes for the endpoint of a custom domain name is a DNS HOST NAME —
//! a value a caller may write into a DNS record or into another service's origin configuration —
//! and it is announced as a host this emulator ANSWERS at.
//!
//! The rule these cases assert, one level above the recorded case (one `REGIONAL` record whose
//! endpoint name was asked for as an alias target and as a CloudFront origin):
//!
//! > The name API Gateway gives the endpoint serving a regional custom domain name is a portless,
//! > multi-label DNS name whose labels are the endpoint's own minted id behind `d-`, the
//! > `execute-api` label, the Region the record was created in and then the zone holding it — the
//! > structure AWS fixes in `d-<id>.execute-api.<region>.<dns suffix>`, of which only the id and
//! > the suffix are values of the environment. A host in the zone AWS publishes its OWN endpoints
//! > in is no value of it. This emulator composes that name for every record it mints and announces
//! > it as a host it answers at, so whatever resolves such a name reaches this service.
//!
//! What `DomainNameConfiguration$ApiGatewayDomainName` itself carries is NOT this name but the
//! ADDRESS the record is reached at, because no resolver a client of this machine has answers for
//! a name in AWS's zone or in a zone of this emulator's own — that is
//! `custom_domain_published_endpoint_is_an_address`'s subject. The composed name is what the
//! member falls back to for a record this emulator could open no socket at all for
//! (`custom_domain_published_address_without_a_socket`).
//!
//! The rows span what the rule generalises over: the Region the record was created in (one
//! carrying a digit, another partition's, one spelled in capitals), the form of the domain name (a
//! plain name, a wildcard record, a single label), and how many `DomainNameConfigurations` entries
//! the record carries (one, two).

use serde_json::{json, Value};

use service_common::data_plane_addressing::{addresses_an_aws_endpoint, MAX_DNS_LABEL_LENGTH};

use crate::api_lifecycle::{call_in_region, emulator_with_engine};
use crate::custom_domain_published_name_stands_for_the_served_address::minted_endpoint_id;
use crate::domain_name_lifecycle::certificate_arn;

/// The label API Gateway writes an endpoint host under, in front of the Region — the crate's own
/// constant, so the expectation reads the spelling the handlers publish
/// (`Api$ApiEndpoint`: "the URI of the API, of the form `{api-id}.execute-api.{region}.amazonaws.com`").
const ENDPOINT_LABEL: &str =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// What API Gateway writes a regional endpoint's own id behind, in the first label of the name it
/// gives that endpoint (`d-<id>.execute-api.<region>.amazonaws.com`).
const ENDPOINT_LABEL_PREFIX: &str = "d-";

/// The service this emulator records as answering at a composed endpoint host: this service's own
/// data-plane signing name, which is what a resolver of this emulator reads to tell a name of its
/// own from one nothing of it stands behind.
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// The zone an emulator reached in process announces its own names in: the one RFC 6761 reserves
/// for the loopback interface the core binds its listeners on
/// (`service_common::data_plane_addressing::LOOPBACK_ZONE`).
const ANNOUNCED_ZONE: &str = service_common::data_plane_addressing::LOOPBACK_ZONE;

/// One row: the Region the record is created in, the domain name created, and how many
/// configuration entries the create carries.
struct Row {
    case: &'static str,
    region: &'static str,
    domain: &'static str,
    entries: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "a plain name in a Region carrying a digit, one entry",
        region: "us-west-2",
        domain: "shop.dns-name.example.com",
        entries: 1,
    },
    Row {
        case: "a wildcard record in another partition's Region, two entries",
        region: "eu-central-1",
        domain: "*.stores.dns-name.example.net",
        entries: 2,
    },
    Row {
        case: "a single-label record in a Region spelled in capitals",
        region: "AP-SOUTH-1",
        domain: "internal-dns-name",
        entries: 1,
    },
];

/// The `domainNameConfigurations` list a row's create carries: `entries` endpoints, each naming
/// its own certificate so no two entries are one value.
fn requested_configurations(row: &Row) -> Value {
    Value::Array(
        (0..row.entries)
            .map(|index| {
                json!({
                    "certificateArn": certificate_arn(&format!("{}-{index}", row.domain)),
                    "endpointType": "REGIONAL",
                })
            })
            .collect(),
    )
}

/// Assert `name` is a value a DNS record's target and another service's origin host may carry, and
/// that its fixed structure is API Gateway's: `d-<the record's own minted id>`, the `execute-api`
/// label, the Region the record was created in, and a zone behind them.
fn assert_is_a_regional_endpoint_name(case: &str, row: &Row, name: &str) {
    assert!(
        !name.contains(':'),
        "case {case:?}: a value a DNS record or an origin carries has no port, got {name:?}"
    );
    assert!(
        name.parse::<std::net::IpAddr>().is_err(),
        "case {case:?}: a value a DNS record or an origin carries is no address literal, got \
         {name:?}"
    );
    assert!(
        !addresses_an_aws_endpoint(name),
        "case {case:?}: an endpoint name is never one AWS publishes its own endpoints at, got \
         {name:?}"
    );
    let labels: Vec<&str> = name.split('.').collect();
    assert!(
        labels.len() >= 4,
        "case {case:?}: expected the endpoint's labels and a zone holding them, got {name:?}"
    );
    assert!(
        labels
            .iter()
            .all(|label| !label.is_empty() && label.len() <= MAX_DNS_LABEL_LENGTH),
        "case {case:?}: expected every label to be one a resolver admits, got {name:?}"
    );
    assert_eq!(
        labels[1], ENDPOINT_LABEL,
        "case {case:?}: expected the {ENDPOINT_LABEL:?} label behind the endpoint's own, got \
         {name:?}"
    );
    assert_eq!(
        labels[2],
        row.region.to_ascii_lowercase(),
        "case {case:?}: expected the Region the record was created in behind the endpoint label, \
         got {name:?}"
    );
    assert!(
        labels[0]
            .strip_prefix(ENDPOINT_LABEL_PREFIX)
            .is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected the endpoint's own id behind {ENDPOINT_LABEL_PREFIX:?} in the \
         first label, got {name:?}"
    );
}

/// RULE: the name this emulator composes for a record's endpoint is one portless DNS name —
/// `d-<minted id>.execute-api.<region>` over the zone this emulator answers its own names in — and
/// this emulator is recorded as answering at it.
#[tokio::test]
async fn every_composed_endpoint_name_is_a_dns_name_an_origin_or_an_alias_may_carry() {
    let (emulator, engine) = emulator_with_engine();

    let mut composed_names: Vec<String> = Vec::new();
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
        // The id in the first label is THIS record's own, read where the create minted it rather
        // than written into the table: an id one run happens to mint is no part of the rule.
        let composed = format!(
            "{ENDPOINT_LABEL_PREFIX}{}.{ENDPOINT_LABEL}.{}.{ANNOUNCED_ZONE}",
            minted_endpoint_id(&engine, row.domain),
            row.region.to_ascii_lowercase()
        );
        assert_is_a_regional_endpoint_name(case, row, &composed);

        // A caller that points an origin or an alias record at that name reaches THIS service: the
        // name is recorded as one this emulator answers at, which is where a resolver of this
        // emulator — and another service resolving an origin — reads that.
        let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced names")
            .answering_service(&composed);
        assert_eq!(
            answering.as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected {composed:?} to be recorded as a host this emulator answers \
             at, got {answering:?}"
        );

        composed_names.push(composed);
    }

    // Each record is answered at an endpoint of its own, so no two of them are known by one name.
    for (index, name) in composed_names.iter().enumerate() {
        for (other, another) in composed_names.iter().enumerate() {
            assert!(
                index == other || name != another,
                "case {:?}: expected every record to have its own endpoint name, got \
                 {composed_names:?}",
                ROWS[index].case
            );
        }
    }
}
