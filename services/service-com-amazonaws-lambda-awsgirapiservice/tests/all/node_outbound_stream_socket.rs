// SPDX-License-Identifier: CC0-1.0

//! The OUTBOUND stream sockets a `nodejs*` handler opens itself, through `net`.
//!
//! RULE: a Lambda function has outbound network access, so a handler that opens a stream socket
//! to an address that answers CONNECTS and carries bytes both ways on it, and one that names a
//! host nothing resolves fails with the error code a host answers an unresolvable name with —
//! `ENOTFOUND` — rather than with a code no runtime has. The connection is carried to whatever
//! of this emulator answers at that address, which for a service's own endpoint host is this
//! emulator's own router.
//!
//! The rows differ along what the rule generalises over: an address that answers (and what the
//! handler reads back over the socket it opened), a name that resolves to nothing, and an
//! address of this machine with nothing listening on it — the three outcomes a connect has.
//!
//! The suite RUNS a handler, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call};
// The one .zip writer this crate's suites package a handler with, exported by the suite that
// first needed it rather than written again here.
use crate::node_invoke_run::package;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The Region the endpoint host of the answering row names.
const REGION: &str = "us-east-1";

/// The function every row runs, and a well-formed execution role ARN for it.
const FUNCTION: &str = "node-outbound-socket-probe";
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The handler every row runs: it opens its own socket to the address the row names, writes
/// what the row carries, and reports whether the socket connected and what it read back.
///
/// Nothing of the runtime's own HTTP client is used — the bytes are written to the socket and
/// read off it — so what this reports is what answers at that address.
const PROBE_HANDLER: &str = r##"
const net = require('net');

function dial(entry) {
    return new Promise((resolve) => {
        let settled = false;
        const done = (answer) => {
            if (!settled) {
                settled = true;
                resolve(answer);
            }
        };
        const socket = net.connect(entry.port, entry.host);
        socket.setEncoding('utf8');
        let read = '';
        socket.on('data', (chunk) => { read += chunk; });
        socket.on('connect', () => {
            if (entry.request === null) {
                done({ connected: true, peer: socket.remoteAddress, status: null, body: null });
                socket.destroy();
                return;
            }
            socket.write(entry.request);
        });
        socket.on('end', () => {
            const parts = read.split('\r\n\r\n');
            const head = parts[0].split('\r\n');
            done({
                connected: true,
                peer: socket.remoteAddress,
                status: head.length > 0 ? head[0] : '',
                body: parts.length > 1 ? parts[1] : ''
            });
        });
        socket.on('error', (error) => {
            done({ connected: false, code: error.code, syscall: error.syscall });
        });
    });
}

exports.handler = async (event) => {
    const answers = {};
    for (const entry of event.cases) {
        answers[entry.case] = await dial(entry);
    }
    return answers;
};
"##;

/// What a row expects the connect to have come to.
enum Expected {
    /// The socket connected, and the HTTP status line the server wrote on it.
    Answered(&'static str),
    /// The socket connected, which is all the row asks of it.
    Connected,
    /// Nothing connected: the node error code the failure carries.
    Refused(&'static str),
}

/// One row: the address the handler dials, what it writes on the socket, and what the connect
/// must come to.
struct Row {
    case: &'static str,
    host: String,
    port: u16,
    request: Option<String>,
    expected: Expected,
}

/// The rows: an endpoint of this emulator that answers, a name that resolves to nothing, and an
/// address of this machine with nothing bound to the port.
///
/// `published` is the address this function's own URL was announced on, which is an address of
/// this emulator that a client of the URL dials.
fn rows(published: (String, u16)) -> Vec<Row> {
    let endpoint = format!("sts.{REGION}.amazonaws.com");
    let body = "Action=GetCallerIdentity&Version=2011-06-15";
    vec![
        Row {
            case: "a socket to a service endpoint of this emulator",
            host: endpoint,
            port: 80,
            request: Some(format!(
                "POST / HTTP/1.1\r\nHost: sts.{REGION}.amazonaws.com\r\nContent-Type: \
                 application/x-www-form-urlencoded; charset=utf-8\r\nAccept: \
                 application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )),
            expected: Expected::Answered("HTTP/1.1 200 OK"),
        },
        Row {
            case: "a socket to the address this function's own URL is published on",
            host: published.0,
            port: published.1,
            request: None,
            expected: Expected::Connected,
        },
        Row {
            case: "a socket to a name that resolves to nothing",
            host: "a-host-this-emulator-publishes-nothing-for.example".to_string(),
            port: 443,
            request: None,
            expected: Expected::Refused("ENOTFOUND"),
        },
        Row {
            case: "a socket to an address of this machine with nothing bound to the port",
            host: "127.0.0.1".to_string(),
            // The discard port, which no listener of this emulator is opened on.
            port: 9,
            request: None,
            expected: Expected::Refused("ECONNREFUSED"),
        },
    ]
}

/// Lambda on one engine with the security token service mounted beside it, as the production
/// router mounts them: the request the handler writes on its own socket comes back into THIS
/// router, so what answers it is that service's own handler.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        ::service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// RULE, over the table: a handler's own stream socket connects to an address that answers and
/// carries bytes both ways on it, and a connect that cannot be made reports the error code a
/// host answers that failure with.
#[tokio::test]
async fn a_node_handlers_own_socket_connects_and_carries_bytes() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let router = emulator();
    let created = call(
        &router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "nodejs22.x",
            "Handler": "index.handler",
            "Timeout": 60,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(&[("index.js", PROBE_HANDLER)])),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "expected CreateFunction to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(&router, "the probe", FUNCTION).await;

    // The function's OWN URL, which this emulator announces on an address it answers at: a
    // client of the URL dials that address, and so does a handler that holds the URL.
    let published = call(
        &router,
        "POST",
        &format!("/2021-10-31/functions/{FUNCTION}/url"),
        &json!({ "AuthType": "NONE" }),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "expected CreateFunctionUrlConfig to answer 201, got {} {}",
        published.status,
        published.text()
    );
    let announced = published.json()["FunctionUrl"]
        .as_str()
        .expect("the announced function URL")
        .to_string();
    let authority = announced
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .expect("the authority the URL was announced on")
        .to_string();
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (
            host.to_string(),
            port.parse::<u16>().expect("the announced port"),
        ),
        None => (authority.clone(), 443),
    };

    let rows = rows((host, port));
    let cases: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "case": row.case,
                "host": row.host,
                "port": row.port,
                "request": row.request,
            })
        })
        .collect();
    let answered = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/invocations"),
        &json!({ "cases": cases }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "the handler must run to completion, got {}",
        answered.text()
    );
    let payload = answered.json();

    for row in &rows {
        let case = row.case;
        let held = &payload[case];
        match row.expected {
            Expected::Answered(status) => {
                assert_eq!(
                    held["connected"],
                    json!(true),
                    "case {case:?}: expected the socket to connect, got {held}"
                );
                assert_eq!(
                    held["status"],
                    json!(status),
                    "case {case:?}: expected {status:?} on the socket, got {held}"
                );
                assert!(
                    held["body"]
                        .as_str()
                        .is_some_and(|body| body.contains("GetCallerIdentityResult")
                            || body.contains("Account")),
                    "case {case:?}: expected the service's own answer on the socket, got {held}"
                );
            }
            Expected::Connected => {
                assert_eq!(
                    held["connected"],
                    json!(true),
                    "case {case:?}: expected the socket to connect, got {held}"
                );
            }
            Expected::Refused(code) => {
                assert_eq!(
                    held["connected"],
                    json!(false),
                    "case {case:?}: expected no connection, got {held}"
                );
                assert_eq!(
                    held["code"],
                    json!(code),
                    "case {case:?}: expected the failure to carry {code}, got {held}"
                );
            }
        }
    }
}
