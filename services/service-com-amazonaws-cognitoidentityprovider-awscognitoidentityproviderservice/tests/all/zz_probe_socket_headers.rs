// SPDX-License-Identifier: CC0-1.0

//! The wire form of a hosted OAuth2 answer on a REAL connection to this emulator's data port.
//!
//! `hosted_oauth2_answer_wire_form` pins what the token endpoint ANSWERS; this pins that the
//! answer survives the transport that carries it to a client — the media type among it — because
//! a response field is only worth stating if it reaches the client that reads it:
//!
//! > A client that dials the address this emulator is served at and posts a grant to the pool's
//! > hosted token endpoint reads back the JSON document, its status, and the
//! > `Content-Type: application/json;charset=UTF-8` the endpoint states (RFC 9110 §5.1: a field
//! > name is case-insensitive, so a client finds it under the spelling it looks for).
//!
//! Driven over a socket the core serves (`emulator_server::serve_on_ephemeral_port`, the same
//! front door `cargo run` binds) rather than in process, because the transport — not the
//! handler — is what writes the response's fields on the wire.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use crate::pool_issuer_address::{authorization, member, TARGET_PREFIX};

/// The Region the pool of this suite lives in.
const REGION: &str = "us-west-2";

/// How long one read of the answer may block, so a client that is answered nothing ends the
/// test rather than waiting on the socket. Generous: the answer is served in process.
const READ_DEADLINE: Duration = Duration::from_secs(5);

/// Call `operation` through the in-process router, requiring success.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let response = router
        .dispatch(
            http::Request::builder()
                .method("POST")
                .uri("/")
                .header("host", format!("cognito-idp.{REGION}.amazonaws.com"))
                .header("content-type", "application/x-amz-json-1.1")
                .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
                .header("authorization", authorization(REGION))
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "{operation} answered a body that is not JSON ({error}): {:?}",
            String::from_utf8_lossy(response.body())
        )
    });
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// RULE: the answer a served connection reads from the pool's hosted token endpoint carries the
/// media type that endpoint states, beside its status and its JSON document.
#[test]
fn the_hosted_token_endpoint_types_its_answer_on_a_served_connection() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("a runtime the emulator is served on");
    let (port, client_id) = runtime.block_on(async {
        let mut router = MultiServiceRouter::new();
        router.register_service(cognito_idp::EmulatedService::new(Arc::new(
            engine::InMemoryEngine::new(),
        )));
        // Signature verification belongs to the emulator, not to this check.
        router.set_request_authentication(false);

        let user_pool_id = member(
            "the served pool",
            &ok(&router, "CreateUserPool", &json!({ "PoolName": "served-wire-pool" })).await
                ["UserPool"],
            "Id",
        );
        let client_id = member(
            "the served pool",
            &ok(
                &router,
                "CreateUserPoolClient",
                &json!({
                    "UserPoolId": user_pool_id,
                    "ClientName": "served-wire-client",
                    "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
                }),
            )
            .await["UserPoolClient"],
            "ClientId",
        );
        ok(
            &router,
            "CreateUserPoolDomain",
            &json!({ "UserPoolId": user_pool_id, "Domain": "served-wire" }),
        )
        .await;

        let (endpoint, _served) = emulator_server::serve_on_ephemeral_port(router).await;
        let port: u16 = endpoint
            .rsplit(':')
            .next()
            .and_then(|port| port.parse().ok())
            .expect("the served endpoint names a port");
        (port, client_id)
    });

    // A refresh grant presenting a token this server never issued: the endpoint's own refusal,
    // which carries a JSON document and is typed like every other answer of this endpoint.
    let body = format!(
        "grant_type=refresh_token&client_id={client_id}&refresh_token=not-a-token-this-server-issued"
    );
    let request = format!(
        "POST /oauth2/token HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: \
         application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    );
    let mut socket =
        TcpStream::connect(("127.0.0.1", port)).expect("the served data port accepts a connection");
    socket
        .set_read_timeout(Some(READ_DEADLINE))
        .expect("a read deadline");
    socket
        .write_all(request.as_bytes())
        .expect("the request is written to the connection");
    let mut answered = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        match socket.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                answered.extend_from_slice(&chunk[..read]);
                // The answer is one message: its fields and the document they describe.
                if answered.windows(4).any(|pair| pair == b"\r\n\r\n")
                    && answered.ends_with(b"}")
                {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let answer = String::from_utf8_lossy(&answered).to_string();
    let shown = answer.replace("\r\n", " | ");

    // A field name is case-insensitive (RFC 9110 §5.1), so the assertion reads the answer the
    // way a client does rather than pinning the spelling the transport wrote.
    let lowered = answer.to_ascii_lowercase();
    assert!(
        lowered.starts_with("http/1.1 400 "),
        "expected the endpoint's own refusal of a token it never issued, got {shown}"
    );
    assert!(
        lowered.contains("content-type: application/json;charset=utf-8"),
        "expected the answer typed application/json;charset=UTF-8, got {shown}"
    );
    assert!(
        answer.contains(r#"{"error":"invalid_grant"}"#),
        "expected the refusal document the endpoint states, got {shown}"
    );
}
