// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that the HOST a function URL is published under is one this process is
//! REACHED at, and that the URL's own identity is carried where such an address can carry it.
//!
//! RULE under test: `FunctionUrlConfig$FunctionUrl` is "The HTTP URL endpoint for your
//! function", a value handed to a client to DIAL, so its authority has to name a socket this
//! process is bound on — a port the core bound and a host the core itself admits as its own
//! interface, which is the workspace's one reading of a published address
//! (`service_common::data_plane_addressing::authority_names_a_bound_socket`). A name this
//! service COMPOSES is therefore never the host of that value, not even under the zone
//! reserved for the loopback interface: a resolver answers the single label that zone reserves
//! and not labels prepended to it, so `<url-id>.<plane>.<region>.localhost` resolves nowhere a
//! client can connect to, however AWS-shaped it reads. The URL's identity — its url id — is
//! carried in the PATH instead, behind the reserved marker and this plane's own label, which
//! is the only part of such an address left to carry it.
//!
//! The rows differ along what the rule generalises over: the endpoint the control-plane create
//! was addressed at (this service's own AWS endpoint host, a NAME a client is configured with
//! under the loopback zone — the very shape a composed host would sit in — the emulator's own
//! loopback literal and a bracketed IPv6 literal), the qualifier the URL is attached to, and
//! WHICH operation reported the address (the create itself, `GetFunctionUrlConfig`,
//! `UpdateFunctionUrlConfig` and the `ListFunctionUrlConfigs` entry). Every row then DIALS the
//! published address over a real socket, so a row whose address only looks like one fails here.
//!
//! WHO an endpoint admits is a different rule and is not driven here: every URL below is
//! created with `AuthType` `NONE` and granted to the anonymous caller its policy admits, so the
//! answer a dial earns says only that the ADDRESS is served. What an `AWS_IAM` URL does with a
//! caller it cannot authenticate is pinned, with request-signature verification ON, by this
//! crate's own `function_url_unauthenticated_refusal` and `function_url_signed_caller_admission`
//! suites; a dial of such a URL through this harness, which verifies no signature, would say
//! nothing about that gate.
//!
//! The harness (`control_at`, `given_configured_url_at`, `given_function`,
//! `grant_public_access`, `router_on`) is the one `function_url_data_plane` builds, and the
//! dial and the "an address of this emulator's own" reading are the ones
//! `function_url_published_endpoint_is_dialable` states; `tests/all/main.rs` is this binary's
//! crate root, so both are reached through `crate::`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_url_data_plane::{
    control_at, given_configured_url_at, given_function, grant_public_access, router_on,
};
use crate::function_url_published_endpoint_is_dialable::{assert_an_own_address, dialled};

/// Where the function-URL configuration of one function is bound
/// (`smithy_query(query="operation", operation="GetFunctionUrlConfig")`: `/url`), and where
/// the list of them is (`ListFunctionUrlConfigs`: `/urls`).
const URL_URI: &str = "/2021-10-31/functions/{function}/url";
/// See [`URL_URI`].
const URLS_URI: &str = "/2021-10-31/functions/{function}/urls";

/// The label that names this plane inside an announced address, as
/// `crate::state::function_url` spells it — the label a COMPOSED function URL host carries
/// between the url id and the Region, and the one the announced value carries in its path.
const PLANE_LABEL: &str = "lambda-url";

/// One function URL whose published address every read below reports.
struct Row {
    case: &'static str,
    function: &'static str,
    /// What the handler answers, so a dialled request is known to have reached THIS function.
    marker: &'static str,
    /// The `Host` the control-plane calls of this row carry — the endpoint the client making
    /// them is configured with.
    created_at: &'static str,
    /// The alias the URL is attached to, `None` for the function's unpublished version.
    alias: Option<&'static str>,
}

/// The `AuthType` every URL below is created with: "set to NONE if you want to bypass IAM
/// authentication to create a public endpoint" (`CreateFunctionUrlConfig$AuthType`), so the
/// function's own resource policy is what admits the anonymous caller each dial below is — and
/// the answer says only whether the published ADDRESS is served.
const PUBLIC_AUTH_TYPE: &str = "NONE";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a client that resolves AWS's own hosts",
            function: "published-host-aws-endpoint",
            marker: "AWS-ENDPOINT",
            created_at: "lambda.us-east-1.amazonaws.com",
            alias: None,
        },
        Row {
            case: "a client configured with a NAME under the loopback zone",
            function: "published-host-zone-name",
            marker: "ZONE-NAME",
            created_at: "front-door.localhost:39355",
            alias: Some("live"),
        },
        Row {
            case: "a client configured with the emulator's own loopback endpoint",
            function: "published-host-own-endpoint",
            marker: "OWN-ENDPOINT",
            created_at: "127.0.0.1:9297",
            alias: None,
        },
        Row {
            case: "a client configured with a bracketed IPv6 loopback literal",
            function: "published-host-ipv6-literal",
            marker: "IPV6-LITERAL",
            created_at: "[::1]:9297",
            alias: None,
        },
    ]
}

/// One operation that REPORTS the address of a function URL already created.
#[derive(Clone, Copy, Debug)]
enum Reader {
    /// `GetFunctionUrlConfig`, `GET /2021-10-31/functions/{FunctionName}/url`.
    Get,
    /// `UpdateFunctionUrlConfig`, `PUT /2021-10-31/functions/{FunctionName}/url`, restating
    /// the `AuthType` the URL already enforces: a write of the configuration reports the
    /// address too.
    Update,
    /// `ListFunctionUrlConfigs`, `GET /2021-10-31/functions/{FunctionName}/urls`, whose one
    /// entry is this URL's configuration.
    List,
}

/// The handler every row runs: it reports the marker of the function it is, so a dialled
/// request is known to have reached the URL's own function and not merely some socket.
fn reporting_handler(marker: &str) -> String {
    format!(
        r#"
def lambda_handler(event, context):
    return {{"marker": "{marker}"}}
"#
    )
}

/// The `FunctionUrl` `reader` reports for `row`'s URL.
///
/// The read is addressed at the same endpoint the create was, and names the row's qualifier
/// where the URL is attached to one: a function URL belongs to the qualifier it was created on,
/// which is what a read of it names.
async fn reported(router: &MultiServiceRouter, row: &Row, reader: Reader) -> String {
    let query = row
        .alias
        .map_or_else(String::new, |alias| format!("?Qualifier={alias}"));
    let url_uri = format!("{}{query}", URL_URI.replace("{function}", row.function));
    let urls_uri = format!("{}{query}", URLS_URI.replace("{function}", row.function));
    let (method, uri, body) = match reader {
        Reader::Get => ("GET", url_uri, Value::Null),
        Reader::Update => ("PUT", url_uri, json!({ "AuthType": PUBLIC_AUTH_TYPE })),
        Reader::List => ("GET", urls_uri, Value::Null),
    };
    let answer = control_at(router, row.created_at, method, &uri, &body).await;
    assert_eq!(
        answer.status,
        200,
        "case {:?}/{reader:?}: the read must answer 200, got {}",
        row.case,
        answer.summary()
    );
    let document = answer.json();
    let member = match reader {
        Reader::List => document
            .get("FunctionUrlConfigs")
            .and_then(Value::as_array)
            .and_then(|configs| configs.first())
            .and_then(|config| config.get("FunctionUrl")),
        Reader::Get | Reader::Update => document.get("FunctionUrl"),
    };
    member
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {:?}/{reader:?}: the read must report a FunctionUrl, got {}",
                row.case,
                answer.text()
            )
        })
        .to_string()
}

/// Assert the published `authority` carries NONE of the URL's identity in its labels: neither
/// the url id nor this plane's own label is a label of the host.
///
/// That identity belongs in the PATH of a published address, because the HOST is the part a
/// client RESOLVES: a label prepended to the zone the loopback interface reserves is answered
/// by no resolver, so a host carrying the url id is an address nothing dials. It is the one
/// difference between an address this process is reached at and a composed name shaped like
/// AWS's own.
fn assert_the_host_carries_no_resource_identity(case: &str, authority: &str, url_id: &str) {
    let host = ::service_common::data_plane_addressing::host_only(authority);
    for label in host.split('.') {
        assert!(
            !label.eq_ignore_ascii_case(url_id) && !label.eq_ignore_ascii_case(PLANE_LABEL),
            "case {case:?}: the published host must carry none of the URL's identity, got the \
             label {label:?} in {authority:?}"
        );
    }
}

/// Assert the published `path` carries the url id where such an address carries it: behind the
/// reserved marker and this plane's own label, ending at the URL's own root.
fn assert_the_path_carries_the_url_id(case: &str, path: &str, url_id: &str) {
    let expected = format!(
        "/{marker}/{PLANE_LABEL}/{url_id}/",
        marker = ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
    );
    assert_eq!(
        path, expected,
        "case {case:?}: the published path must name this URL behind the reserved marker, got \
         {path:?}"
    );
}

/// Publish the row's version and create the alias its URL is attached to, for a row that names
/// one: a function URL sits on the function's unpublished version or on one of its aliases, so
/// the alias has to exist before the URL is created on it.
async fn given_alias(router: &MultiServiceRouter, row: &Row) {
    let Some(alias) = row.alias else {
        return;
    };
    let published = control_at(
        router,
        row.created_at,
        "POST",
        &format!("/2015-03-31/functions/{}/versions", row.function),
        &Value::Null,
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "case {:?}: PublishVersion must answer 201, got {}",
        row.case,
        published.summary()
    );
    let version = published
        .json()
        .get("Version")
        .and_then(Value::as_str)
        .unwrap_or("1")
        .to_string();
    let created = control_at(
        router,
        row.created_at,
        "POST",
        &format!("/2015-03-31/functions/{}/aliases", row.function),
        &json!({ "Name": alias, "FunctionVersion": version }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {:?}: CreateAlias must answer 201, got {}",
        row.case,
        created.summary()
    );
}

/// RULE: every address this service publishes for a function URL names a socket this process
/// is bound on, with the URL's identity in the path and no label of it in the host — whatever
/// endpoint the create was addressed at, whichever qualifier the URL is attached to and
/// whichever operation reports it — and that address ANSWERS when it is dialled.
#[tokio::test]
async fn a_published_function_url_names_a_socket_this_process_bound() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let rows = rows();
    let mut published_addresses: Vec<(&str, String)> = Vec::new();

    for row in &rows {
        given_function(&router, row.function, &reporting_handler(row.marker)).await;
        given_alias(&router, row).await;
        let endpoint = given_configured_url_at(
            &router,
            row.created_at,
            row.function,
            row.alias,
            PUBLIC_AUTH_TYPE,
            &Value::Null,
        )
        .await;
        grant_public_access(&router, row.function, row.alias).await;
        // The address the CREATE published, as the value it answered carries it: the reference
        // every read below is held to.
        let published = format!("https://{}{}", endpoint.host, endpoint.base_path);
        published_addresses.push((row.case, published.clone()));

        // The create's own answer, and then every operation that reports the address again.
        let mut reported_values: Vec<(String, String)> =
            vec![(format!("{} read by the create", row.case), published.clone())];
        for reader in [Reader::Get, Reader::Update, Reader::List] {
            let case = format!("{} read by {reader:?}", row.case);
            reported_values.push((case, reported(&router, row, reader).await));
        }

        for (case, value) in &reported_values {
            assert_eq!(
                value, &published,
                "case {case:?}: every operation reporting this URL's address must report the \
                 one it was published at, got {value:?}"
            );
            let (authority, path) = assert_an_own_address(case, value);
            assert_the_host_carries_no_resource_identity(case, &authority, &endpoint.url_id);
            assert_the_path_carries_the_url_id(case, &path, &endpoint.url_id);
        }

        // The address ANSWERS: a client holding nothing but the published value dials it and
        // is answered by this URL's OWN function.
        let (authority, path) = assert_an_own_address(row.case, &published);
        let served = dialled(row.case, &authority, &path).await;
        assert_eq!(
            served.status, 200,
            "case {:?}: expected the published address to serve the URL's root, got {}",
            row.case, served.raw
        );
        let document: Value = serde_json::from_str(&served.body).unwrap_or_else(|error| {
            panic!(
                "case {:?}: expected the function's own document, got {error}: {:?}",
                row.case, served.body
            )
        });
        assert_eq!(
            document.get("marker").and_then(Value::as_str),
            Some(row.marker),
            "case {:?}: expected this URL's own function to answer, got {:?}",
            row.case,
            served.body
        );
    }

    // Each URL is published at an address of its own, which is what lets a consumer handed one
    // reach that URL and no other.
    for (case, address) in &published_addresses {
        for (other, another) in &published_addresses {
            assert!(
                case == other || address != another,
                "case {case:?} and {other:?}: expected every URL to be published at an address \
                 of its own, got {address:?} twice"
            );
        }
    }
}
