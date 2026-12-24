// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that the AUTHORITY `CreateFunctionUrlConfig` announces is a name a client
//! holding nothing but the announced value can RESOLVE — handed to the machine's own resolver
//! and answered with the interface this process is bound on.
//!
//! RULE under test, one level above the recorded case (one create whose announced value named
//! a host composed under the loopback zone, which no resolver on the machine answers and no
//! socket of this process is bound to):
//!
//! > The authority a service announces for an endpoint a client is handed to FETCH is an
//! > address this process ANSWERS AT and the machine's own resolver RESOLVES — the `host:port`
//! > of a socket the core bound, or the endpoint the request reached. It is never a name the
//! > service composed by prepending labels to a zone: a resolver answers the names it holds,
//! > and the single label RFC 6761 reserves for the loopback interface, but not labels
//! > prepended to one, so a composed name leaves the holder of the value with no target to
//! > dial however AWS-shaped it reads. A resource's identity therefore travels in the PATH of
//! > such an address, the only part of it left to carry one.
//!
//! What only this suite reaches: the announced HOST being a name resolvable AT ALL.
//! `function_url_published_endpoint_is_dialable` asserts the announced value is an address of
//! this emulator's own and SERVES the function at it; this suite takes the same announced value
//! through the machine's own resolver (`tokio::net::lookup_host`) and asserts the host carries
//! no label prepended to the loopback zone and no label of this plane's own — the vanity form
//! the recorded case announced — and that every address it resolves to belongs to the
//! interface the core binds on. The reading of "an address of this emulator's own"
//! (`assert_an_own_address`) and the dial itself (`dialled`) are that sibling's, imported here
//! rather than copied, so the two suites cannot drift on either.
//!
//! The rows differ along what the rule generalises over: the endpoint the control-plane create
//! was addressed at (the emulator's own loopback endpoint, this service's own AWS endpoint host
//! and an operator's own endpoint name) and the path the holder of the value appends below it
//! (none, and a nested path carrying a query). The announced authority is the same kind of
//! address in every row, which is the point of the axis: it is the address this PROCESS
//! answers at, never the host the client that created the URL wrote. Each row also reads the
//! configuration back through `GetFunctionUrlConfig`, which must report the same address.
//!
//! Out of scope here, and the sibling's row: an announced value long enough to pass the
//! modelled `FunctionUrl` ceiling, which is announced in AWS's own zone by design — the form
//! `FunctionUrlConfig$FunctionUrl` is recorded in, for a client that resolves AWS's own hosts.
//!
//! The harness (`control_at`, `given_configured_url_at`, `given_function`,
//! `grant_public_access`, `router_on`) is the one `function_url_data_plane` builds;
//! `tests/all/main.rs` is this binary's crate root, so both it and the sibling suite are
//! reached through `crate::`.

use serde_json::Value;
use service_common::data_plane_addressing::{host_only, LOOPBACK_ZONE};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_url_data_plane::{
    control_at, given_configured_url_at, given_function, grant_public_access, router_on,
};
use crate::function_url_published_endpoint_is_dialable::{assert_an_own_address, dialled};

/// Where a function URL's configuration is created and read
/// (`smithy_query(query="operation", operation="CreateFunctionUrlConfig,GetFunctionUrlConfig")`:
/// `POST`/`GET /2021-10-31/functions/{FunctionName}/url`).
const URL_CONFIG_URI: &str = "/2021-10-31/functions";

/// The label that names this plane inside an announced address, which this service carries in
/// the PATH of the value and never in its host (`crate::state::function_url`).
const PLANE_LABEL: &str = "lambda-url";

/// One row: the endpoint the create is addressed at.
struct Row {
    case: &'static str,
    function: &'static str,
    marker: &'static str,
    /// The `Host` the control-plane create carries — the endpoint the client that creates the
    /// URL is configured with.
    created_at: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded case: a client configured with the emulator's own endpoint",
            function: "as-given-own-endpoint",
            marker: "OWN-ENDPOINT",
            created_at: "127.0.0.1:9297",
        },
        Row {
            case: "a client that resolves AWS's own hosts",
            function: "as-given-aws-host",
            marker: "AWS-HOST",
            created_at: "lambda.us-east-1.amazonaws.com",
        },
        Row {
            case: "an operator's own endpoint name",
            function: "as-given-operator-name",
            marker: "OPERATOR-NAME",
            created_at: "emulator.platform.operators.example.internal:8443",
        },
    ]
}

/// The handler every row runs: it reports the marker of the function it is, the path the event
/// carried and the query beside it, so the answer is the RUN's and says which path within the
/// URL the dialled request reached.
fn reporting_handler(marker: &str) -> String {
    format!(
        r#"
def lambda_handler(event, context):
    return {{
        "marker": "{marker}",
        "reached": event["rawPath"],
        "query": event.get("rawQueryString", ""),
    }}
"#
    )
}

/// Assert the announced authority is a name this machine RESOLVES to the interface this process
/// is bound on.
///
/// Both halves of the rule are checked: the SHAPE of the host — no label prepended to the
/// loopback zone and no label of this plane's own, which is what a composed vanity name carries
/// — and the RESOLUTION itself, through the machine's own resolver.
async fn assert_the_authority_resolves(case: &str, authority: &str, url_id: &str) {
    let host = host_only(authority).to_ascii_lowercase();
    assert!(
        !host.ends_with(&format!(".{LOOPBACK_ZONE}")),
        "case {case:?}: the announced host must be a name a resolver answers, not labels \
         prepended to the reserved {LOOPBACK_ZONE:?} zone, got {authority:?}"
    );
    for label in host.split('.') {
        assert!(
            label != PLANE_LABEL && !label.eq_ignore_ascii_case(url_id),
            "case {case:?}: the announced host must not carry this plane's own labels — a \
             function URL's identity is announced in the path — got {label:?} in {authority:?}"
        );
    }
    let addresses: Vec<std::net::SocketAddr> = tokio::net::lookup_host(authority)
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the announced authority {authority:?} must be an address a \
                 client can resolve, got {error}"
            )
        })
        .collect();
    assert!(
        !addresses.is_empty(),
        "case {case:?}: the announced authority {authority:?} resolved to no address at all"
    );
    for address in &addresses {
        assert!(
            address.ip().is_loopback(),
            "case {case:?}: the announced authority {authority:?} must resolve to the interface \
             this emulator is bound on, got {address:?}"
        );
    }
}

/// The address `GetFunctionUrlConfig` reports for the row's URL.
async fn read_back(router: &MultiServiceRouter, row: &Row) -> String {
    let read = control_at(
        router,
        row.created_at,
        "GET",
        &format!("{URL_CONFIG_URI}/{}/url", row.function),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {:?}: GetFunctionUrlConfig must answer 200, got {}",
        row.case,
        read.summary()
    );
    read.json()
        .get("FunctionUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: GetFunctionUrlConfig must report a FunctionUrl, got {}",
                row.case,
                read.text()
            )
        })
}

/// RULE: the authority a function URL is announced at is a name this machine resolves to the
/// interface this emulator is bound on, so a client holding nothing but the announced value
/// resolves it, dials it and reaches the URL's own function — whatever endpoint the client that
/// created the URL was configured with.
#[tokio::test]
async fn a_published_function_url_is_announced_at_an_authority_a_client_resolves() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    for row in &rows() {
        let case = row.case;
        given_function(&router, row.function, &reporting_handler(row.marker)).await;
        let endpoint = given_configured_url_at(
            &router,
            row.created_at,
            row.function,
            None,
            "NONE",
            &Value::Null,
        )
        .await;
        grant_public_access(&router, row.function, None).await;

        let announced = format!("https://{}{}", endpoint.host, endpoint.base_path);
        assert_eq!(
            read_back(&router, row).await,
            announced,
            "case {case:?}: every read of the configuration must report the address the create \
             announced"
        );

        let (authority, base) = assert_an_own_address(case, &announced);
        assert_the_authority_resolves(case, &authority, &endpoint.url_id).await;

        // (what the holder of the value appends, the path within the URL it reaches, the query)
        let appended: &[(&str, &str, &str, &str)] = &[
            ("the announced value followed verbatim", "", "/", ""),
            (
                "a nested path carrying a query",
                "orders/42?page=2",
                "/orders/42",
                "page=2",
            ),
        ];
        for (appended_case, append, reached, query) in appended {
            let target = format!("{base}{append}");
            let served = dialled(case, &authority, &target).await;
            assert_eq!(
                served.status, 200,
                "case {case:?}/{appended_case:?}: the announced address must serve {target:?}, \
                 got {}",
                served.raw
            );
            let document: Value =
                serde_json::from_str(&served.body).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}/{appended_case:?}: expected the function's own document, \
                         got {error}: {:?}",
                        served.body
                    )
                });
            assert_eq!(
                document.get("marker").and_then(Value::as_str),
                Some(row.marker),
                "case {case:?}/{appended_case:?}: expected this URL's own function to answer, \
                 got {:?}",
                served.body
            );
            assert_eq!(
                document.get("reached").and_then(Value::as_str),
                Some(*reached),
                "case {case:?}/{appended_case:?}: expected the path within the URL to be \
                 {reached:?}, got {:?}",
                served.body
            );
            assert_eq!(
                document.get("query").and_then(Value::as_str),
                Some(*query),
                "case {case:?}/{appended_case:?}: expected the query {query:?}, got {:?}",
                served.body
            );
        }
    }
}
