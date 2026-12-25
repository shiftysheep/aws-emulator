// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FUNCTION URL ENDPOINT HOST: a consumer that holds nothing but a
//! function URL's HOST reaches the one function URL that host's FIRST LABEL names.
//!
//! The rule under test, one level above the recorded cases that filed the issue (a published
//! function URL a check could not request, and a CloudFront distribution whose
//! `Origin$DomainName` was that URL's host):
//!
//! > A function URL endpoint host names ONE function URL in its own labels — the url id as the
//! > first label and `lambda-url` as the second
//! > (`<url-id>.lambda-url.<region>.<zone>`, the form `FunctionUrlConfig$FunctionUrl` is
//! > documented in) — so a request addressed at such a host reaches the function URL that first
//! > label names, whatever path it supplies, and the whole supplied path is the path WITHIN the
//! > URL. Its labels are read without regard to case, a DNS name being compared that way (RFC
//! > 4343). A consumer of a published endpoint carries the HOST alone and supplies the path
//! > itself: an origin's `DomainName`, an integration's host, an operator's `curl`. A host whose
//! > labels name no function URL of this emulator reaches none.
//!
//! Both halves of the published-address contract are therefore asserted together on every row:
//! the value the control plane PUBLISHES is an authority this process answers at (asserted and
//! then REQUESTED, so an address nothing serves fails here), and the DOCUMENTED endpoint host of
//! the same url id resolves to that same function URL — which is what a consumer handed the host
//! form, or one rewriting it, addresses.
//!
//! The rows differ along what the rule generalises over: the zone the host is written in (the one
//! AWS serves a function URL in and the loopback zone every resolver on this machine answers,
//! including a name under it), the CASE the name is spelled in (a DNS name is compared without
//! regard to case, RFC 4343), whether the host carries the port a client dials, which of two
//! function URLs on one engine is named, and the path the consumer supplies (the root, a nested
//! path, a path carrying a query, and one spelled like the reserved local addressing of another
//! URL). A function URL endpoint is REGIONAL — its host carries the Region the function lives in
//! — so a Region label other than that one names no function URL and sits with the unserved rows.
//!
//! The harness (`Endpoint`, `given_configured_url`, `given_function`, `grant_public_access`,
//! `router_on`, `send`) is the one `function_url_data_plane` builds; `tests/all/main.rs` is this
//! binary's crate root, so it is reached through `crate::function_url_data_plane`.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_url_data_plane::{
    given_configured_url, given_function, grant_public_access, router_on, send, Answer, Endpoint,
};

/// The label a function URL endpoint host carries after its url id, as
/// `FunctionUrlConfig$FunctionUrl` is documented
/// (`<url-id>.lambda-url.<region>.on.aws`, `smithy_query(query="shape", shape="FunctionUrl")`).
const PLANE_LABEL: &str = "lambda-url";

/// The zone AWS serves a function URL endpoint host in, which a client that resolves AWS's own
/// hostnames addresses one by.
const AWS_ZONE: &str = "on.aws";

/// The zone a resolver on the machine this emulator runs on answers with the interface the core
/// binds its listeners on (RFC 6761 reserves `localhost` and every name under it), which is the
/// zone a host of this emulator's own can be written in
/// (`service_common::data_plane_addressing::LOOPBACK_ZONE`).
const LOOPBACK_ZONE: &str = "localhost";

/// The Region the functions below live in, which is the Region the control-plane endpoint the
/// harness addresses serves (`function_url_data_plane`'s own `lambda.us-east-1.amazonaws.com`)
/// — and therefore the Region label their endpoint hosts carry, a function URL endpoint being a
/// regional address.
const REGION: &str = "us-east-1";

/// The handler every function below runs: it reports the path and query the event carried, so the
/// answer is the RUN's and it says which function URL the request reached and which path within
/// it.
fn reporting_handler(marker: &str) -> String {
    format!(
        r#"
def lambda_handler(event, context):
    return {{"marker": "{marker}", "reached": event["rawPath"], "query": event.get("rawQueryString", "")}}
"#
    )
}

/// Create the function `function`, whose package RUNS, and a public `AuthType=NONE` URL on its
/// unpublished version: `NONE` "bypass[es] IAM authentication to create a public endpoint", and
/// the function's own resource-based policy is what admits the credential-less caller a consumer
/// of a published endpoint is.
async fn given_public_url(
    router: &MultiServiceRouter,
    function: &str,
    marker: &str,
) -> Endpoint {
    given_function(router, function, &reporting_handler(marker)).await;
    let endpoint = given_configured_url(router, function, None, "NONE", &Value::Null).await;
    grant_public_access(router, function, None).await;
    endpoint
}

/// The DOCUMENTED endpoint host of `endpoint`'s url id, written in `zone` under the Region label
/// `region` and carrying `port` when a row names one: the value a consumer holds as a host, with
/// the url id as its first label and [`PLANE_LABEL`] as its second. `upper_case` spells that same
/// name in upper case, which a DNS name is the same address in (RFC 4343).
fn endpoint_host(
    endpoint: &Endpoint,
    region: &str,
    zone: &str,
    port: &str,
    upper_case: bool,
) -> String {
    let host = format!("{}.{PLANE_LABEL}.{region}.{zone}{port}", endpoint.url_id);
    match upper_case {
        true => host.to_ascii_uppercase(),
        false => host,
    }
}

/// One request a consumer makes: addressed at `host`, carrying a path of its own and no
/// credential at all.
async fn consumer(router: &MultiServiceRouter, host: &str, path: &str) -> Answer {
    send(router, "GET", host, path, &[], &[]).await
}

/// Assert that `answer` is the run of the function `marker` names, told the path `reached` and
/// the query `query`.
fn assert_served_by(case: &str, answer: &Answer, marker: &str, reached: &str, query: &str) {
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: the address must reach the function URL, got {}",
        answer.summary()
    );
    let report = answer.json();
    assert_eq!(
        report.get("marker").and_then(Value::as_str),
        Some(marker),
        "case {case:?}: expected the answer of the function this URL is attached to \
         ({marker:?}), got {}",
        answer.summary()
    );
    assert_eq!(
        report.get("reached").and_then(Value::as_str),
        Some(reached),
        "case {case:?}: expected the handler to be told the path {reached:?} within the URL, \
         got {}",
        answer.summary()
    );
    assert_eq!(
        report.get("query").and_then(Value::as_str),
        Some(query),
        "case {case:?}: expected the handler to be told the query {query:?}, got {}",
        answer.summary()
    );
}

/// One row: which of the two URLs is addressed, how its endpoint host is written, and the path
/// the consumer supplies below it.
struct Row {
    case: &'static str,
    /// The marker of the function whose URL this row addresses.
    marker: &'static str,
    /// The Region label the host carries, which is the Region the function lives in: a
    /// function URL endpoint host is a REGIONAL address.
    region: &'static str,
    /// The zone the host is written in.
    zone: &'static str,
    /// The port the host carries, empty for a host carrying none.
    port: &'static str,
    /// Whether the host is spelled in upper case, which names the same address.
    upper_case: bool,
    /// The path the consumer supplies, and the path and query within the URL it must reach.
    path: &'static str,
    reached: &'static str,
    query: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the zone AWS serves the endpoint host in, at the URL's own root",
            marker: "FIRST",
            region: REGION,
            zone: AWS_ZONE,
            port: "",
            upper_case: false,
            path: "/",
            reached: "/",
            query: "",
        },
        Row {
            case: "the loopback zone a client on this machine resolves, with a nested path",
            marker: "FIRST",
            region: REGION,
            zone: LOOPBACK_ZONE,
            port: "",
            upper_case: false,
            path: "/orders/42",
            reached: "/orders/42",
            query: "",
        },
        Row {
            case: "a name under the loopback zone, with a path carrying a query",
            marker: "FIRST",
            region: REGION,
            zone: "edge.localhost",
            port: "",
            upper_case: false,
            path: "/orders?page=2&nonce=abc",
            reached: "/orders",
            query: "page=2&nonce=abc",
        },
        Row {
            case: "a host carrying the port a client dials",
            marker: "FIRST",
            region: REGION,
            zone: AWS_ZONE,
            port: ":443",
            upper_case: false,
            path: "/probe",
            reached: "/probe",
            query: "",
        },
        Row {
            case: "a path spelled like the reserved local addressing of another URL",
            marker: "FIRST",
            region: REGION,
            zone: AWS_ZONE,
            port: "",
            upper_case: false,
            path: "/_aws/lambda-url/elsewhere/orders",
            reached: "/_aws/lambda-url/elsewhere/orders",
            query: "",
        },
        Row {
            case: "the same endpoint host spelled in upper case, which names the same address",
            marker: "FIRST",
            region: REGION,
            zone: AWS_ZONE,
            port: "",
            upper_case: true,
            path: "/orders/42",
            reached: "/orders/42",
            query: "",
        },
        Row {
            case: "the other URL's endpoint host in the loopback zone, spelled in upper case",
            marker: "SECOND",
            region: REGION,
            zone: LOOPBACK_ZONE,
            port: "",
            upper_case: true,
            path: "/probe",
            reached: "/probe",
            query: "",
        },
        Row {
            case: "the other function URL's own endpoint host",
            marker: "SECOND",
            region: REGION,
            zone: AWS_ZONE,
            port: "",
            upper_case: false,
            path: "/probe",
            reached: "/probe",
            query: "",
        },
        Row {
            case: "the other function URL's endpoint host in the loopback zone",
            marker: "SECOND",
            region: REGION,
            zone: LOOPBACK_ZONE,
            port: "",
            upper_case: false,
            path: "/orders/7",
            reached: "/orders/7",
            query: "",
        },
    ]
}

/// RULE: a function URL endpoint host reaches the function URL its FIRST LABEL names, whatever
/// path the consumer supplies — and the address the control plane PUBLISHES for that same URL is
/// an authority this process answers at, which the same request proves.
#[tokio::test]
async fn an_endpoint_host_reaches_the_function_url_its_first_label_names() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let first = given_public_url(&router, "url-endpoint-host-first", "FIRST").await;
    let second = given_public_url(&router, "url-endpoint-host-second", "SECOND").await;

    // The PUBLISHED value is an address this process answers at: a `host[:port]` whose host
    // leads back to the interface the core binds on, read through the workspace's own reading of
    // that (`service_common::data_plane_addressing`), so an announced name nothing here resolves
    // fails before a single request is made.
    for (case, endpoint) in [("the first URL", &first), ("the second URL", &second)] {
        let authority = endpoint.announced_authority();
        assert!(
            ::service_common::data_plane_addressing::names_the_loopback_interface(
                endpoint.announced_host()
            ),
            "case {case:?}: the published authority must name an interface this emulator \
             answers on, got {authority:?}"
        );
        assert!(
            authority
                .rsplit_once(':')
                .is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok()),
            "case {case:?}: the published authority must name the port this emulator answers \
             that URL on, got {authority:?}"
        );
    }

    for row in rows() {
        let case = row.case;
        let endpoint = match row.marker {
            "FIRST" => &first,
            _ => &second,
        };
        let host = endpoint_host(endpoint, row.region, row.zone, row.port, row.upper_case);
        let answer = consumer(&router, &host, row.path).await;
        assert_served_by(case, &answer, row.marker, row.reached, row.query);
    }

    // The other half of the contract, on the same two URLs: the value the control plane
    // published is requested exactly as it was handed out — its authority, with the consumer's
    // own path below the base path it carries — and reaches the same function URL the endpoint
    // host above did.
    for (case, endpoint, marker) in [
        ("the first URL's published value", &first, "FIRST"),
        ("the second URL's published value", &second, "SECOND"),
    ] {
        let target = format!(
            "{base}/probe",
            base = endpoint.base_path.trim_end_matches('/')
        );
        let answer = consumer(&router, endpoint.announced_authority(), &target).await;
        assert_served_by(case, &answer, marker, "/probe", "");
    }
}

/// One host that names no function URL of this emulator, and why it names none.
struct Unserved {
    case: &'static str,
    host: String,
}

/// RULE, the half a served host cannot show: a host whose labels name no function URL this
/// emulator holds reaches none — so the endpoint host is read for the url id its first label
/// carries and the plane label behind it, and not for merely looking like an address.
#[tokio::test]
async fn a_host_that_names_no_function_url_of_this_emulator_reaches_none() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let endpoint = given_public_url(&router, "url-endpoint-host-only", "ONLY").await;

    // The positive control: the one host that does name this emulator's function URL.
    let served = consumer(
        &router,
        &endpoint_host(&endpoint, REGION, AWS_ZONE, "", false),
        "/probe",
    )
    .await;
    assert_served_by("the positive control", &served, "ONLY", "/probe", "");

    // A url id no configuration of this emulator holds: 32 hexadecimal digits, the shape this
    // service mints a url id in, naming nothing this store knows.
    let unheld = "0123456789abcdef0123456789abcdef";
    let unserved = vec![
        Unserved {
            case: "a well-formed endpoint host whose url id this emulator holds none for",
            host: format!("{unheld}.{PLANE_LABEL}.{REGION}.{AWS_ZONE}"),
        },
        Unserved {
            case: "the URL's own url id under a second label that is not the plane's",
            host: format!("{}.lambda.{REGION}.{AWS_ZONE}", endpoint.url_id),
        },
        Unserved {
            case: "the URL's own url id in a zone this emulator publishes no endpoint in",
            host: format!("{}.{PLANE_LABEL}.{REGION}.example.com", endpoint.url_id),
        },
        // A function URL endpoint is REGIONAL: the host carries the Region the function it is
        // attached to lives in, so the same url id under another Region's label names no
        // function URL at all.
        Unserved {
            case: "the URL's own url id under another Region's label",
            host: format!("{}.{PLANE_LABEL}.eu-west-2.{AWS_ZONE}", endpoint.url_id),
        },
        Unserved {
            case: "the URL's own url id with no Region label at all",
            host: format!("{}.{PLANE_LABEL}.{AWS_ZONE}", endpoint.url_id),
        },
    ];

    for row in unserved {
        let answer = consumer(&router, &row.host, "/probe").await;
        assert_ne!(
            answer.status,
            200,
            "case {:?}: a host naming no function URL of this emulator must not be served, got \
             {}",
            row.case,
            answer.summary()
        );
        assert!(
            !answer.text().contains("ONLY"),
            "case {:?}: expected none of the function's own bytes, got {}",
            row.case,
            answer.summary()
        );
    }
}
