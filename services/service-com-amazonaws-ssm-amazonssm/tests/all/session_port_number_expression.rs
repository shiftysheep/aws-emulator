// SPDX-License-Identifier: CC0-1.0

//! The PORT a session start may forward, end to end.
//!
//! RULE under test: **a session start is held to the `allowedPattern` the resolved session
//! document declares for each parameter it supplies a value for, so a port outside the
//! expression the published port-forwarding documents declare — a TCP port is a 16-bit number,
//! and those documents declare the expression that admits 0 through 65535 and nothing past it —
//! is refused `InvalidParameters` (HTTP 400), naming the parameter, the value the start
//! supplied and the expression it had to match, and no session is opened: nothing of
//! `DescribeSessions` reports one afterwards. A value the expression admits is served.**
//!
//! Why it matters beyond the refusal: a session opened for a port no machine has is a session
//! the real service never created, so every later read of the account's sessions reports one
//! AWS would not have, and a negative test written around that refusal passes wrongly.
//!
//! Every call goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router. The ONE thing seeded through the engine is a registered
//! managed node ([`crate::custom_inventory::register`]), because no call of this service
//! registers one; every document named here is one the catalogue publishes.
//!
//! The rows differ along what the rule generalises over: WHICH port parameter carries the value
//! (the port on the node, the local port the traffic is forwarded from, and the port on a
//! remote host reached from the node), WHICH document declares it (both published
//! port-forwarding documents and the SSH session document), and WHAT the value is — each
//! published bound of the port space (0 and 65535), one past the top of it (65536), a value far
//! past it, and text that is no number at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ssm_amazonssm::state::published_command_documents::PORT_NUMBER_PATTERN;

use crate::custom_inventory::register;
use crate::parameter_store::{call_in_region, error_code, error_message, router_with_engine, REGION};

/// The managed node every start below is addressed to: registered, so a start that is refused
/// can only be refused about the values it supplied.
const NODE: &str = "i-0abcdef0123456789";

/// The published session documents that forward a port, and the parameter of each that takes
/// one. `AWS-StartPortForwardingSessionToRemoteHost` also requires the host it forwards to, so
/// a start of it carries that value beside the port.
const PORT_FORWARDING: &str = "AWS-StartPortForwardingSession";
const REMOTE_HOST: &str = "AWS-StartPortForwardingSessionToRemoteHost";
const SSH: &str = "AWS-StartSSHSession";

/// A router with just this service mounted, and the engine the node is seeded through.
fn service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    router_with_engine()
}

/// `StartSession` as a client calls it.
async fn start(router: &MultiServiceRouter, request: &Value) -> (u16, Value) {
    call_in_region(router, REGION, "StartSession", request).await
}

/// Every session this endpoint reports in `state`.
async fn sessions(router: &MultiServiceRouter, state: &str) -> Vec<Value> {
    let (status, body) =
        call_in_region(router, REGION, "DescribeSessions", &json!({ "State": state })).await;
    assert_eq!(
        status, 200,
        "DescribeSessions({state}) must be served, got {status} with {body}"
    );
    body["Sessions"].as_array().cloned().unwrap_or_default()
}

/// The sentence a start states a value outside a parameter's own `allowedPattern` in: the
/// parameter, the value the start supplied and the expression it had to match, each in double
/// quotes, ended by a full stop.
fn not_matching(parameter: &str, value: &str, pattern: &str) -> String {
    format!("Parameter \"{parameter}\" has value \"{value}\" not matching \"{pattern}\".")
}

/// One row: the document, the parameter the port travels in, the value, and whether the
/// expression that document declares admits it.
struct Row {
    case: &'static str,
    document: &'static str,
    parameter: &'static str,
    value: &'static str,
    admitted: bool,
}

/// The `Parameters` a start of `document` carries for `parameter` = `value`, with the value
/// every other parameter of that document requires beside it.
fn parameters(document: &str, parameter: &str, value: &str) -> Value {
    let mut supplied = json!({ parameter: [value] });
    if document == REMOTE_HOST && parameter != "host" {
        supplied["host"] = json!(["10.0.0.7"]);
    }
    supplied
}

/// RULE, the half a client reads: the expression the refusal quotes is the one the DOCUMENT
/// declares, so a client that fetches the document reads the very expression its values are
/// held to — which is what lets it correct the value without guessing.
#[tokio::test]
async fn the_document_declares_the_expression_the_refusal_quotes() {
    let (router, engine) = service();
    register(&engine, REGION, NODE);

    for document in [PORT_FORWARDING, REMOTE_HOST, SSH] {
        let (status, answered) =
            call_in_region(&router, REGION, "GetDocument", &json!({ "Name": document })).await;
        assert_eq!(
            status, 200,
            "case {document:?}: the document must be readable, got {status} with {answered}"
        );
        let body = answered["Content"]
            .as_str()
            .unwrap_or_else(|| panic!("case {document:?}: the read reports a body: {answered}"))
            .to_string();
        let content: Value = serde_json::from_str(&body)
            .unwrap_or_else(|why| panic!("case {document:?}: the body is JSON, got {why}"));
        let declared = content["parameters"]["portNumber"]["allowedPattern"].as_str();
        assert_eq!(
            declared,
            Some(PORT_NUMBER_PATTERN),
            "case {document:?}: expected the read body to declare the port expression, got \
             {content}"
        );
    }
}

/// RULE: every port parameter of a published port-forwarding document is held to the
/// expression that document declares, so a port past the port space is refused — naming the
/// parameter, the value and the expression — and no session is opened for it.
#[tokio::test]
async fn a_port_outside_the_documents_expression_opens_no_session() {
    let (router, engine) = service();
    register(&engine, REGION, NODE);

    let rows = [
        // The bottom of the port space, on the parameter the issue cited.
        Row {
            case: "the lowest port, on the node's own port",
            document: PORT_FORWARDING,
            parameter: "portNumber",
            value: "0",
            admitted: true,
        },
        // ... and the top of it.
        Row {
            case: "the highest port, on the node's own port",
            document: PORT_FORWARDING,
            parameter: "portNumber",
            value: "65535",
            admitted: true,
        },
        Row {
            case: "one past the highest port, on the node's own port",
            document: PORT_FORWARDING,
            parameter: "portNumber",
            value: "65536",
            admitted: false,
        },
        Row {
            case: "far past the highest port, on the node's own port",
            document: PORT_FORWARDING,
            parameter: "portNumber",
            value: "99999",
            admitted: false,
        },
        Row {
            case: "a value that is no number at all",
            document: PORT_FORWARDING,
            parameter: "portNumber",
            value: "http",
            admitted: false,
        },
        // The LOCAL port of the same document: the rule is the parameter's own declaration, so
        // it holds wherever that declaration is.
        Row {
            case: "the highest port, on the local port",
            document: PORT_FORWARDING,
            parameter: "localPortNumber",
            value: "65535",
            admitted: true,
        },
        Row {
            case: "one past the highest port, on the local port",
            document: PORT_FORWARDING,
            parameter: "localPortNumber",
            value: "65536",
            admitted: false,
        },
        // ... and the document that forwards a port of a host REACHED FROM the node, which the
        // issue did not cite.
        Row {
            case: "the highest port, on a remote host's port",
            document: REMOTE_HOST,
            parameter: "portNumber",
            value: "65535",
            admitted: true,
        },
        Row {
            case: "one past the highest port, on a remote host's port",
            document: REMOTE_HOST,
            parameter: "portNumber",
            value: "65536",
            admitted: false,
        },
        Row {
            case: "one past the highest port, on a remote host's local port",
            document: REMOTE_HOST,
            parameter: "localPortNumber",
            value: "65536",
            admitted: false,
        },
        // ... and the SSH session document, whose own port parameter states the same
        // expression.
        Row {
            case: "the highest port, on the SSH session's port",
            document: SSH,
            parameter: "portNumber",
            value: "65535",
            admitted: true,
        },
        Row {
            case: "one past the highest port, on the SSH session's port",
            document: SSH,
            parameter: "portNumber",
            value: "65536",
            admitted: false,
        },
    ];

    let mut opened = 0usize;
    for row in rows {
        let Row {
            case,
            document,
            parameter,
            value,
            admitted,
        } = row;
        let request = json!({
            "Target": NODE,
            "DocumentName": document,
            "Parameters": parameters(document, parameter, value),
        });
        let (status, body) = start(&router, &request).await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the start to be served, got {status} with {body}"
            );
            assert!(
                body["SessionId"].as_str().is_some_and(|id| !id.is_empty()),
                "case {case:?}: expected the served start to open a session, got {body}"
            );
            opened += 1;
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the start to be refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameters",
            "case {case:?}: expected the refusal to be about the parameters, got {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            not_matching(parameter, value, PORT_NUMBER_PATTERN),
            "case {case:?}: expected the refusal to name the parameter, the value and the \
             expression, got {message:?}"
        );
    }

    // What the account HOLDS afterwards: one session per served start and not one more, so no
    // refused start left a session behind.
    let active = sessions(&router, "Active").await;
    let history = sessions(&router, "History").await;
    assert_eq!(
        active.len() + history.len(),
        opened,
        "expected only the served starts to have opened a session, got {} active and {} in \
         history for {opened} served",
        active.len(),
        history.len()
    );
}
