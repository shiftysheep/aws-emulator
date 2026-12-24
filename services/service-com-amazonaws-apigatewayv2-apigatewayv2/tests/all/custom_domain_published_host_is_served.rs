// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a custom domain name PUBLISHES for the endpoint that serves it, and the stage a
//! request made at that address is answered by.
//!
//! The rule these cases assert, one level above the recorded case (one domain name whose published
//! value a client then dialled):
//!
//! > `DomainNameConfiguration$ApiGatewayDomainName` is what a client is handed to REACH the record,
//! > so what every reader of the record publishes is the `host:port` of the socket this emulator
//! > serves that record on — a host this emulator is reached at and a port the core assigned. Two
//! > records are two endpoints, so each publishes its own; the value is settled by the create and
//! > reported unchanged by every later read; it is recorded as an address this emulator answers at
//! > — beside the NAME API Gateway gives that endpoint, which is where a resolver reads the address
//! > a record pointed at the name resolves to — and that record is released when the domain name is
//! > deleted. A host AWS publishes its OWN endpoints at is no value of the member.
//! > A request arriving at that address, with the domain name as its `Host`,
//! > is served by the `{ApiId, Stage}` the matching api mapping names.
//!
//! The rows span what the rule generalises over: the address the creating request reached this
//! emulator at (a loopback address, the loopback name itself, an IPv6 loopback literal, a host
//! that names a service, and one of AWS's own hosts — which is a caller that resolves them), the
//! Region the record was created in, the form of the domain name (a plain name, a wildcard record,
//! a single label), and which reader the value is taken from (the create's own answer,
//! `GetDomainName` and `GetDomainNames`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{
    as_str, call_at_host, emulator_with_engine, publishes_an_endpoint_address,
    served_domain_name_authority,
};
use crate::domain_name_lifecycle::certificate_arn;
use crate::websocket_handshake_data_plane::{send, Answer};

/// The service recorded as answering at the published address: this service's own data-plane
/// signing name, the label every `execute-api` host of either API Gateway surface is written
/// under (`state::EXECUTE_API_LABEL`).
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// The status `DeleteDomainName` answers: this service's own
/// (`state::ACCEPTED_TEARDOWN_STATUS`), the endpoints it published still being torn down when
/// the call returns.
const TEARDOWN_ACCEPTED: u16 =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::ACCEPTED_TEARDOWN_STATUS;

/// The status an `HTTP_PROXY` route answers with here: the upstream is a URI the CALLER can
/// reach, so the caller is sent there and this emulator makes no request of its own to it.
const SENT_TO_THE_UPSTREAM: u16 = 307;

/// The two upstreams the mapped apis front, one each, so the answer says WHICH api served the
/// request the custom domain name's mapping selected.
const ROOT_UPSTREAM: &str = "https://root-upstream.example.test/";
const KEYED_UPSTREAM: &str = "https://keyed-upstream.example.test/";

/// The status `CreateApiMapping` answers: the status API Gateway sends for a write that answers
/// with the whole resource it wrote, which this service states once
/// (`state::WRITTEN_RESOURCE_OK_STATUS`).
const MAPPING_WRITTEN: u16 =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::WRITTEN_RESOURCE_OK_STATUS;

/// One row: the address the creating request reached this emulator at, and what is created.
struct Row {
    case: &'static str,
    /// The `Host` the creating request addresses this emulator at.
    reached: &'static str,
    /// The Region the record is created in — the credential scope, which the address the
    /// request was sent to is independent of.
    region: &'static str,
    /// The custom domain name created.
    domain: &'static str,
}

/// The table: one record per address a client reaches this emulator at.
const ROWS: &[Row] = &[
    Row {
        case: "a client that reached this emulator at a loopback address",
        reached: "127.0.0.1:9297",
        region: "us-west-2",
        domain: "shop.published.example.com",
    },
    Row {
        case: "a client that reached it at the loopback name itself",
        reached: "localhost:9297",
        region: "us-east-1",
        domain: "api.published.example.net",
    },
    Row {
        case: "a client that reached it at an IPv6 loopback literal",
        reached: "[::1]:9297",
        region: "eu-central-1",
        domain: "*.stores.published.example.com",
    },
    Row {
        case: "a client that reached it at a host naming a service",
        reached: "emulator.example.test:8443",
        region: "ap-south-1",
        domain: "internal",
    },
    Row {
        case: "a client that resolves AWS's own hosts",
        reached: "apigateway.us-west-2.amazonaws.com",
        region: "us-west-2",
        domain: "aws.published.example.org",
    },
];

/// Create the row's record, addressed at the host the row's client reached this emulator at.
async fn created(emulator: &MultiServiceRouter, row: &Row) -> Value {
    let (status, created) = call_at_host(
        emulator,
        row.reached,
        row.region,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": row.domain,
            "domainNameConfigurations": [{
                "certificateArn": certificate_arn("published-host"),
                "endpointType": "REGIONAL",
            }],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {:?}: expected 201 from CreateDomainName, got {status} {created}",
        row.case
    );
    created
}

/// The one `apiGatewayDomainName` every configuration of `body` reports, which is the record's
/// own published endpoint host.
fn published_address(case: &str, body: &Value) -> String {
    let configurations = body
        .get("domainNameConfigurations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected domainNameConfigurations in {body}"));
    assert!(
        !configurations.is_empty(),
        "case {case:?}: expected at least one configuration, got {body}"
    );
    let hosts: Vec<String> = configurations
        .iter()
        .map(|entry| as_str(entry, "apiGatewayDomainName"))
        .collect();
    let first = hosts[0].clone();
    assert!(
        hosts.iter().all(|host| *host == first),
        "case {case:?}: every configuration of one record publishes its one host, got \
         {hosts:?}"
    );
    first
}

/// Assert `published` is the ADDRESS of the endpoint that serves the record — the `host:port` of
/// the socket this emulator answers the record at, which is the address held in the store — and
/// never a name nothing on this machine resolves.
fn assert_endpoint_host_name(case: &str, published: &str, served_at: &str) {
    assert!(
        !published.is_empty(),
        "case {case:?}: a record publishes the address of its endpoint, got nothing"
    );
    assert!(
        publishes_an_endpoint_address(published),
        "case {case:?}: expected the endpoint's own dialable address, got {published:?}"
    );
    assert_eq!(
        published, served_at,
        "case {case:?}: expected the published value to be the address this emulator serves the \
         record at, got {published:?}"
    );
    assert!(
        served_at.parse::<std::net::SocketAddr>().is_ok(),
        "case {case:?}: expected an address this emulator serves the record at, got {served_at:?}"
    );
}

/// RULE: every reader of a custom domain name publishes the one ADDRESS of the endpoint this
/// emulator serves that record at, for the request that minted it.
#[tokio::test]
async fn every_reader_publishes_the_address_of_the_endpoint_serving_the_domain_name() {
    let (emulator, engine) = emulator_with_engine();

    for row in ROWS {
        let case = row.case;
        let created = created(&emulator, row).await;
        let published = published_address(case, &created);
        assert_endpoint_host_name(
            case,
            &published,
            &served_domain_name_authority(&engine, row.domain),
        );

        // And the ADDRESS is RECORDED as one this emulator answers at, which is what routes a
        // client in this process that was handed the published value.
        let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced addresses")
            .answering_service(&published);
        assert_eq!(
            answering.as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected {published:?} to be recorded as an address this emulator \
             answers at, got {answering:?}"
        );

        // The value is settled by the create and STORED, so a read reports it unchanged —
        // whichever address the reading client reaches this emulator at.
        for (reader, uri) in [
            ("GetDomainName", format!("/v2/domainnames/{}", row.domain)),
            ("GetDomainNames", "/v2/domainnames".to_string()),
        ] {
            let (status, body) = call_at_host(
                &emulator,
                "127.0.0.1:9297",
                row.region,
                "GET",
                &uri,
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from {reader}, got {status} {body}"
            );
            let read = match body.get("items").and_then(Value::as_array) {
                Some(items) => items
                    .iter()
                    .find(|entry| as_str(entry, "domainName") == row.domain)
                    .cloned()
                    .unwrap_or_else(|| panic!("case {case:?}: {reader} omitted the record: {body}")),
                None => body.clone(),
            };
            let reported = published_address(case, &read);
            assert_eq!(
                reported, published,
                "case {case:?}: expected {reader} to report the published address {published:?}, \
                 got {reported:?}"
            );
        }
    }
}

/// Two custom domain names of one account are two endpoints, so each publishes its OWN address
/// and the two differ: a client holding one reaches the record it was handed it for. The record
/// that says this emulator answers at each address is held per domain name, so deleting one leaves
/// the other answering and nothing accumulates across create/delete cycles.
#[tokio::test]
async fn two_domain_names_of_one_account_publish_their_own_distinct_addresses() {
    let (emulator, engine) = emulator_with_engine();
    let domains = ["first.shared.example.com", "second.shared.example.com"];
    let mut published = Vec::new();
    for domain in domains {
        let row = Row {
            case: "two records of one account",
            reached: "127.0.0.1:9297",
            region: "us-west-2",
            domain,
        };
        let created = created(&emulator, &row).await;
        let address = published_address(row.case, &created);
        assert_endpoint_host_name(
            row.case,
            &address,
            &served_domain_name_authority(&engine, domain),
        );
        published.push(address);
    }
    assert_ne!(
        published[0], published[1],
        "case \"two records of one account\": expected each record to publish the address of \
         its own endpoint, got {published:?}"
    );

    // The hold is per record: deleting one withdraws its own address and leaves the other's
    // answering.
    for (case, index) in [
        ("the first of two records deleted", 0usize),
        ("the last record deleted", 1usize),
    ] {
        let (status, body) = call_at_host(
            &emulator,
            "127.0.0.1:9297",
            "us-west-2",
            "DELETE",
            &format!("/v2/domainnames/{}", domains[index]),
            None,
        )
        .await;
        assert_eq!(
            status, TEARDOWN_ACCEPTED,
            "case {case:?}: expected {TEARDOWN_ACCEPTED} from DeleteDomainName, got {status} \
             {body}"
        );
        let register = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced addresses");
        for (position, address) in published.iter().enumerate() {
            let answered = register.answering_service(address);
            let expected = (position > index).then_some(SERVED_BY);
            assert_eq!(
                answered.as_deref(),
                expected,
                "case {case:?}: expected {expected:?} for {address:?}, got {answered:?}"
            );
        }
    }
}

/// RULE (the other half): the published address SERVES the record — a request
/// arriving there with the domain name as its `Host` is answered by the `{ApiId, Stage}` the
/// matching api mapping names, so the published value is the address of something rather than of
/// nothing.
///
/// The rows span the mapping that selects the api: the one carrying no key, which answers every
/// path no other claims, and a keyed one, each over its own api — so the answer says which of
/// them served the request.
#[tokio::test]
async fn the_served_address_serves_the_mapping_of_the_domain_name_in_its_host() {
    let (emulator, engine) = emulator_with_engine();
    let domain = "mapped.published.example.com";
    let region = "us-west-2";
    let reached = "127.0.0.1:9297";

    let created = call_at_host(
        &emulator,
        reached,
        region,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": domain,
            "domainNameConfigurations": [{ "certificateArn": certificate_arn("mapped") }],
        })),
    )
    .await;
    assert_eq!(
        created.0, 201,
        "setup CreateDomainName: expected 201, got {} {}",
        created.0, created.1
    );
    let published = published_address("the mapped record", &created.1);
    assert_endpoint_host_name(
        "the mapped record",
        &published,
        &served_domain_name_authority(&engine, domain),
    );

    // Two quick-created apis, each fronting its own upstream — the shape a CloudFormation
    // `AWS::ApiGatewayV2::Api` with a `Target` and a `RouteKey` deploys.
    let root_api = quick_created(&emulator, region, "published-root", ROOT_UPSTREAM).await;
    let keyed_api = quick_created(&emulator, region, "published-keyed", KEYED_UPSTREAM).await;
    map(&emulator, region, domain, &root_api, None).await;
    map(&emulator, region, domain, &keyed_api, Some("keyed")).await;

    // (case, the path the client asks the domain name for, the upstream it must be sent to)
    let rows: &[(&str, &str, &str)] = &[
        ("the mapping carrying no key, at the domain's root", "/", ROOT_UPSTREAM),
        ("the keyed mapping, at its own key", "/keyed", KEYED_UPSTREAM),
    ];
    for (case, path, upstream) in rows {
        let answer: Answer = send(&emulator, domain, "GET", path, &[]).await;
        assert_eq!(
            answer.status, SENT_TO_THE_UPSTREAM,
            "case {case:?}: expected {SENT_TO_THE_UPSTREAM} from the mapped stage, got {}",
            answer.summary()
        );
        assert_eq!(
            answer.location.as_deref(),
            Some(*upstream),
            "case {case:?}: expected the mapped api's own upstream {upstream:?}, got {:?}",
            answer.location
        );
    }
}

/// One HTTP api created the way a `Target` and a `RouteKey` create one — "the integration will
/// be HTTP_PROXY" over `upstream`, with the route and the stage that serves the api's root —
/// and its id.
async fn quick_created(
    emulator: &MultiServiceRouter,
    region: &str,
    name: &str,
    upstream: &str,
) -> String {
    let (status, created) = call_at_host(
        emulator,
        "127.0.0.1:9297",
        region,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": name,
            "protocolType": "HTTP",
            "routeKey": "ANY /",
            "target": upstream,
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateApi({name}): expected 201, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Map `api`'s root stage onto `key` of the domain name — `None` for the mapping that carries
/// no key, which answers every path no other mapping claims.
async fn map(
    emulator: &MultiServiceRouter,
    region: &str,
    domain: &str,
    api: &str,
    key: Option<&str>,
) {
    let mut request = json!({ "apiId": api, "stage": "$default" });
    if let Some(key) = key {
        request["apiMappingKey"] = json!(key);
    }
    let (status, created) = call_at_host(
        emulator,
        "127.0.0.1:9297",
        region,
        "POST",
        &format!("/v2/domainnames/{domain}/apimappings"),
        Some(request),
    )
    .await;
    assert_eq!(
        status, MAPPING_WRITTEN,
        "setup CreateApiMapping({key:?}): expected {MAPPING_WRITTEN}, got {status} {created}"
    );
}
