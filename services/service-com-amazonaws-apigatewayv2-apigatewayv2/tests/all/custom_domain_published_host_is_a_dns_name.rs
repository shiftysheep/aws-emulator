// SPDX-License-Identifier: CC0-1.0

//! The value a custom domain name publishes for its endpoint is a DNS HOST NAME — a value a
//! caller may write into a DNS record or into another service's origin configuration.
//!
//! The rule these cases assert, one level above the recorded case (one `REGIONAL` record whose
//! published value was an `<address>:<port>` authority, so neither an alias record nor a
//! CloudFront origin could be built from it):
//!
//! > `DomainNameConfiguration$ApiGatewayDomainName` is "a domain name for the API", and what a
//! > caller does with it is point a `CNAME` or a Route 53 ALIAS record at it
//! > (`AliasTarget$DNSName`, beside the `HostedZoneId` the same configuration entry carries) or
//! > hand it to another service as an origin's host. None of those admits a port or an address
//! > literal, so EVERY value of the member is a portless, multi-label DNS name whose labels are
//! > the endpoint's own minted id behind `d-`, the `execute-api` label, the Region the record was
//! > created in and then the zone holding it — the structure AWS fixes in
//! > `d-<id>.execute-api.<region>.<dns suffix>`, of which only the id and the suffix are values of
//! > the environment. A host in the zone AWS publishes its OWN endpoints in is no value of it
//! > either, and the name is recorded as one this emulator ANSWERS at, so a caller that resolves
//! > it or points another service's origin at it reaches this service.
//!
//! The rows span what the rule generalises over: the Region the record was created in (one
//! carrying a digit, another partition's, one spelled in capitals), the form of the domain name (a
//! plain name, a wildcard record, a single label), how many `DomainNameConfigurations` entries the
//! record carries (one, two), and whether the entry names its endpoint type or leaves it to the
//! service's default. Each row is read through every operation that reports the member — the
//! create's own answer, `GetDomainName`, `GetDomainNames` and `UpdateDomainName` — because the
//! value belongs to the record rather than to one answer.
//!
//! The ADDRESS the published name stands for, and the stage a client reaching it is served by, are
//! pinned by `custom_domain_published_host_is_served.rs` and
//! `custom_domain_published_address_is_dialled_as_published.rs`; what this suite holds is the one
//! property the recorded case lost — that the published value is a NAME at all.

use serde_json::{json, Value};

use service_common::data_plane_addressing::{addresses_an_aws_endpoint, MAX_DNS_LABEL_LENGTH};

use crate::api_lifecycle::{as_str, call_in_region, emulator_with_engine};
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

/// The service this emulator records as answering at a published endpoint host: this service's own
/// data-plane signing name, which is what a resolver of this emulator reads to tell a name of its
/// own from one nothing of it stands behind.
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
fn published_host(case: &str, reader: &str, record: &Value) -> String {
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
        "case {case:?} ({reader}): expected one endpoint host per record, got {published:?}"
    );
    published[0].clone()
}

/// Assert `published` is a value a DNS record's target and another service's origin host may
/// carry, and that its fixed structure is API Gateway's: `d-<the record's own minted id>`, the
/// `execute-api` label, the Region the record was created in, and a zone behind them.
fn assert_is_a_regional_endpoint_name(case: &str, reader: &str, row: &Row, published: &str) {
    assert!(
        !published.contains(':'),
        "case {case:?} ({reader}): a value a DNS record or an origin carries has no port, got \
         {published:?}"
    );
    assert!(
        published.parse::<std::net::IpAddr>().is_err(),
        "case {case:?} ({reader}): a value a DNS record or an origin carries is no address \
         literal, got {published:?}"
    );
    assert!(
        !addresses_an_aws_endpoint(published),
        "case {case:?} ({reader}): a published host is never one AWS publishes its own endpoints \
         at, got {published:?}"
    );
    let labels: Vec<&str> = published.split('.').collect();
    assert!(
        labels.len() >= 4,
        "case {case:?} ({reader}): expected the endpoint's labels and a zone holding them, got \
         {published:?}"
    );
    assert!(
        labels
            .iter()
            .all(|label| !label.is_empty() && label.len() <= MAX_DNS_LABEL_LENGTH),
        "case {case:?} ({reader}): expected every label to be one a resolver admits, got \
         {published:?}"
    );
    assert_eq!(
        labels[1], ENDPOINT_LABEL,
        "case {case:?} ({reader}): expected the {ENDPOINT_LABEL:?} label behind the endpoint's \
         own, got {published:?}"
    );
    assert_eq!(
        labels[2],
        row.region.to_ascii_lowercase(),
        "case {case:?} ({reader}): expected the Region the record was created in behind the \
         endpoint label, got {published:?}"
    );
    assert!(
        labels[0]
            .strip_prefix(ENDPOINT_LABEL_PREFIX)
            .is_some_and(|id| !id.is_empty()),
        "case {case:?} ({reader}): expected the endpoint's own id behind {ENDPOINT_LABEL_PREFIX:?} \
         in the first label, got {published:?}"
    );
}

/// RULE: every operation that reports `ApiGatewayDomainName` reports one portless DNS name of the
/// record's own endpoint — `d-<minted id>.execute-api.<region>` over a zone this emulator answers
/// in — and this emulator is recorded as answering at it.
#[tokio::test]
async fn every_published_endpoint_host_is_a_dns_name_an_origin_or_an_alias_may_carry() {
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
        let published = published_host(case, "CreateDomainName", &created);
        assert_is_a_regional_endpoint_name(case, "CreateDomainName", row, &published);
        // The id in the first label is THIS record's own, read where the create minted it rather
        // than written into the table: an id one run happens to mint is no part of the rule.
        assert_eq!(
            published.split('.').next().unwrap_or_default(),
            format!(
                "{ENDPOINT_LABEL_PREFIX}{}",
                minted_endpoint_id(&engine, row.domain)
            ),
            "case {case:?}: expected the record's own minted endpoint id in the first label, got \
             {published:?}"
        );

        // A caller that points an origin or an alias record at the published name reaches THIS
        // service: the name is recorded as one this emulator answers at, which is where a resolver
        // of this emulator — and another service resolving an origin — reads that.
        let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced names")
            .answering_service(&published);
        assert_eq!(
            answering.as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected {published:?} to be recorded as a host this emulator answers \
             at, got {answering:?}"
        );

        // Every other operation that reports the member reports the same name: it belongs to the
        // record, so a read, the collection reader and a patch cannot each publish their own.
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
            let (status, answer) =
                call_in_region(&emulator, row.region, method, &uri, body).await;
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
            let reported = published_host(case, reader, &record);
            assert_is_a_regional_endpoint_name(case, reader, row, &reported);
            assert_eq!(
                reported, published,
                "case {case:?}: expected {reader} to report the host the create published \
                 ({published:?}), got {reported:?}"
            );
        }
    }
}
