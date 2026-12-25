// SPDX-License-Identifier: CC0-1.0

//! The endpoint host a custom domain name PUBLISHES, the address that host stands for, and the
//! stage a client that dials that address is served by.
//!
//! The rule these cases assert, one level above the recorded case (one regional custom domain
//! name whose published endpoint a client was then asked to connect to):
//!
//! > A member that hands a caller the endpoint of a resource to REACH —
//! > `DomainNameConfiguration$ApiGatewayDomainName` — carries the NAME API Gateway gives that
//! > endpoint, carrying no port, since what a caller writes the value into is a DNS record or
//! > another service's origin configuration and neither admits one. That name is recorded as a host
//! > this emulator answers at, which is where a resolver of this emulator reads the address it
//! > stands for: the `host:port` of the socket this emulator opened for that record, this
//! > emulator's sockets landing on ports the core assigns. So a
//! > client that opens a connection to the address the published name stands for, carrying the
//! > custom domain name as its `Host`, is served by the `{ApiId, Stage}` of the api mapping whose
//! > key its path begins with.
//!
//! Nothing here reads an address out of this emulator's internals that a client could not read
//! too: every row dials what a READER of the record published stands for, and every served row is
//! answered by a FUNCTION that ran and
//! reports which api, which stage and which path it was given — so a row proves the published
//! endpoint reaches the mapped stage rather than merely that something answered.
//!
//! The rows span what the rule generalises over: the form of the domain name (a plain name, a
//! wildcard record, a single label), the api mapping that selects the stage (none, a
//! one-segment key, a two-segment key), the `Host` a client of the address sends (the custom
//! domain name a caller pointed at it, a label a wildcard record stands for, and the served
//! address itself), and the path under the key. Each record is answered at an endpoint of its
//! own, so the rows also pin that two records publish two distinct endpoint hosts.

use serde_json::{json, Value};

use crate::api_lifecycle::{
    names_an_endpoint_host, publishes_an_endpoint_address, served_domain_name_authority,
};
use crate::custom_domain_mapping_invoke::{control, given_mapping, request_as, ECHO};
use crate::http_api_backend_dispatch::{
    emulator_with_lambda, given_api, given_function, lambda_integration,
};

/// The status a request the mapped stage served is answered with: the function's own.
const SERVED: u16 = 200;

/// The stage the one api of this suite is deployed on, which every served row must report —
/// a NAMED stage, so a row proves the mapping chose the stage and not merely the api.
const STAGE: &str = "prod";

/// The route every row's path matches, and the path under each mapping key that matches it.
const ROUTE_KEY: &str = "ANY /items";
const ROUTE_PATH: &str = "/items";

/// The service this emulator records as answering at a published endpoint host: this service's
/// own data-plane signing name (`state::EXECUTE_API_LABEL`), which is what a resolver reads to
/// tell a name of this emulator's own from one nothing of it stands behind.
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// The certificate every record names — the endpoint a custom domain name presents one on. No
/// material is held for it, which is what makes this suite's connections plaintext ones the
/// served address negotiates in band.
const CERTIFICATE_ARN: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// Where the `Host` of a row's request comes from.
#[derive(Clone, Copy, Debug)]
enum SentHost {
    /// The custom domain name the record was created for — what a client that resolved the
    /// caller's own DNS record sends.
    DomainName,
    /// A name the record merely STANDS FOR, which is what a wildcard record is created for.
    Covered(&'static str),
    /// The address this emulator serves the record at, which is what a client handed the
    /// published name resolves it to.
    ServedAddress,
}

/// One row: the record created, the mapping over it, the request made to the address the
/// published name stands for, and the path the stage must report it was asked for.
struct Row {
    case: &'static str,
    /// The custom domain name created, which is also the record's own key.
    domain: &'static str,
    /// The `ApiMappingKey` the stage is mapped under, or `None` for the mapping that answers
    /// every path no other claims.
    key: Option<&'static str>,
    /// The path the client asks the served address for.
    path: &'static str,
    /// The `Host` it carries.
    host: SentHost,
    /// The path the stage must report it was given: the path under the mapping key, since the
    /// key is stripped before the api resolves a route against it (a `2.0` event's `rawPath`).
    reported: &'static str,
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "a plain name, the mapping carrying no key",
        domain: "shop.dialled.example.com",
        key: None,
        path: ROUTE_PATH,
        host: SentHost::DomainName,
        reported: ROUTE_PATH,
    },
    Row {
        case: "a plain name dialled with the served address as the Host",
        domain: "api.dialled.example.net",
        key: None,
        path: ROUTE_PATH,
        host: SentHost::ServedAddress,
        reported: ROUTE_PATH,
    },
    Row {
        case: "a wildcard record and a one-segment mapping key",
        domain: "*.stores.dialled.example.com",
        key: Some("shop"),
        path: "/shop/items",
        host: SentHost::Covered("eu.stores.dialled.example.com"),
        reported: ROUTE_PATH,
    },
    Row {
        case: "a single-label record and a two-segment mapping key",
        domain: "internal-dialled",
        key: Some("orders/v1"),
        path: "/orders/v1/items",
        host: SentHost::DomainName,
        reported: ROUTE_PATH,
    },
];

/// Create the row's custom domain name and answer the endpoint host its create PUBLISHED.
async fn created(emulator: &::smithy_server_runtime::MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let (status, created) = control(
        emulator,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": row.domain,
            "domainNameConfigurations": [{
                "certificateArn": CERTIFICATE_ARN,
                "endpointType": "REGIONAL",
            }],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateDomainName answered {status} {created}"
    );
    published_host(case, &created)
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
        .map(|entry| {
            entry
                .get("apiGatewayDomainName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert!(
        published.iter().all(|value| *value == published[0]),
        "case {case:?}: expected one endpoint host per record, got {published:?}"
    );
    published[0].clone()
}

/// The endpoint host `GetDomainName` reports for `domain` — the reader a client of the member
/// goes through.
async fn read_host(
    emulator: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    domain: &str,
) -> String {
    let (status, read) = control(
        emulator,
        "GET",
        &format!("/v2/domainnames/{domain}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetDomainName answered {status} {read}"
    );
    published_host(case, &read)
}

/// RULE: the published endpoint value names the endpoint serving the record, it stands for the
/// dialable address of this emulator's own socket for that record, and dialling that address
/// reaches the mapped stage.
#[tokio::test(flavor = "multi_thread")]
async fn the_published_endpoint_name_stands_for_an_address_serving_the_mapped_stage() {
    let suite = "a custom domain name dialled at the address it publishes";
    let (emulator, engine) = emulator_with_lambda();
    let function = given_function(&emulator, &engine, suite, "domain-dial-echo", ECHO).await;
    let (api, _endpoint) = given_api(
        &emulator,
        suite,
        lambda_integration(&function, "2.0"),
        ROUTE_KEY,
        json!({ "stageName": STAGE, "autoDeploy": true }),
    )
    .await;

    let mut published_hosts: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.case;
        let published = created(&emulator, row).await;
        // The member is what a caller points DNS or an origin at, so it carries no port at all.
        assert!(
            names_an_endpoint_host(&published),
            "case {case:?}: expected the name of the endpoint serving the record, got \
             {published:?}"
        );
        // And every READER of the record publishes that same value: a client of the member
        // goes through the read.
        let read = read_host(&emulator, case, row.domain).await;
        assert_eq!(
            read, published,
            "case {case:?}: expected GetDomainName to report the address the create did, got \
             {read:?}"
        );
        // What a client handed that value reaches is this service, which is what the register of
        // announced addresses stands behind.
        let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced names")
            .answering_service(&read);
        assert_eq!(
            answering.as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected {read:?} to be recorded as an address this emulator answers \
             at, got {answering:?}"
        );
        let served_at = served_domain_name_authority(&engine, row.domain);
        assert!(
            publishes_an_endpoint_address(&served_at),
            "case {case:?}: expected the published name to stand for the address of the record's \
             own socket, got {served_at:?}"
        );

        given_mapping(&emulator, case, row.domain, &api, STAGE, row.key).await;

        let host = match row.host {
            SentHost::DomainName => row.domain.to_string(),
            SentHost::Covered(name) => name.to_string(),
            SentHost::ServedAddress => served_at.clone(),
        };
        let answer = request_as(case, &served_at, row.path, &host).await;
        assert_eq!(
            answer.status, SERVED,
            "case {case:?}: expected {SERVED} from the mapped stage at the served address \
             {served_at:?}, got {} with {:?}",
            answer.status, answer.body
        );
        let served = answer.json();
        for (member, expected) in [
            ("api", api.as_str()),
            ("stage", STAGE),
            ("path", row.reported),
        ] {
            let reported = served.get(member).and_then(Value::as_str).unwrap_or_default();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the stage to report {member}={expected:?}, got \
                 {served}"
            );
        }
        published_hosts.push(read);
    }

    // Each record is answered at an endpoint of its own, so no two of them published the same
    // host — which is what makes the value the record's own endpoint rather than one host
    // every record of the account shares.
    for (index, host) in published_hosts.iter().enumerate() {
        for (other, another) in published_hosts.iter().enumerate() {
            assert!(
                index == other || host != another,
                "case {:?}: expected every record to publish its own endpoint host, got \
                 {published_hosts:?}",
                ROWS[index].case
            );
        }
    }
}
