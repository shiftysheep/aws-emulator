// SPDX-License-Identifier: CC0-1.0

//! The wire form of a pool's hosted OAuth2 answers on a REAL connection to this emulator's
//! served port.
//!
//! `hosted_oauth2_answer_wire_form` pins what those endpoints ANSWER; this pins that the
//! answer SURVIVES the transport that carries it to a client, because a response field is only
//! worth stating if it reaches the client that reads it:
//!
//! > 1. A client that dials the address this emulator is served at and posts a grant to a
//! >    pool's hosted token endpoint reads back the JSON document, its status, and the
//! >    `Content-Type: application/json;charset=UTF-8` the endpoint states — on the grant it
//! >    serves and on the refusals it gives alike.
//! > 2. A client whose bearer credential that pool's user-info endpoint refuses reads back the
//! >    `WWW-Authenticate: Bearer realm=<the pool's issuer>, error=<ERROR>` challenge of RFC
//! >    6750 §3 beside the refusal's status and document.
//!
//! A field name is case-insensitive (RFC 9110 §5.1), so each assertion reads the answer the way
//! a client does rather than pinning the spelling the transport wrote.
//!
//! Driven over a socket the core serves (`emulator_server::serve_on_ephemeral_port`, the same
//! front door `cargo run` binds) rather than in process, because the transport — not the
//! handler — is what writes the response's fields on the wire. The rows span both endpoints,
//! both classes of token answer (the served grant and a refusal) and the refusal class the
//! challenge names.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use crate::pool_issuer_address::{authorization, member, GOOD_PASSWORD, TARGET_PREFIX};

/// The Region the pool of this suite lives in.
const REGION: &str = "us-west-2";

/// The domain the pool's hosted authorization server is reached under, which is the path
/// prefix this emulator also serves those endpoints at.
const DOMAIN: &str = "served-wire";

/// The user the sign-in of this suite authenticates.
const USERNAME: &str = "wren";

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

/// The pool this suite's connections address, its app client, the refresh token of a sign-in
/// made through it, and the port the emulator serves on.
struct Served {
    port: u16,
    user_pool_id: String,
    client_id: String,
    refresh_token: String,
}

/// Create the pool, its app client, its domain and a signed-in user, then serve the emulator
/// on a port of its own.
async fn served() -> Served {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    // Signature verification belongs to the emulator, not to this check.
    router.set_request_authentication(false);

    let user_pool_id = member(
        "the served pool",
        &ok(&router, "CreateUserPool", &json!({ "PoolName": "served-wire-pool" })).await["UserPool"],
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
        &json!({ "UserPoolId": user_pool_id, "Domain": DOMAIN }),
    )
    .await;
    ok(
        &router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        &router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await["AuthenticationResult"]
        .clone();
    let refresh_token = member("the served sign-in", &signed_in, "RefreshToken");

    let (endpoint, _served) = emulator_server::serve_on_ephemeral_port(router).await;
    let port: u16 = endpoint
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .expect("the served endpoint names a port");
    Served {
        port,
        user_pool_id,
        client_id,
        refresh_token,
    }
}

/// Send one request over a connection to the served port and read the whole answer back as
/// text, headers and document together.
fn exchanged(port: u16, request: &str) -> String {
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
                if answered.windows(4).any(|pair| pair == b"\r\n\r\n") && answered.ends_with(b"}") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&answered).to_string()
}

/// One form-encoded `POST` to a path of the pool's authorization server.
fn form_request(port: u16, path: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: \
         application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    )
}

/// The answer rendered for an assertion message, with the field separators made visible.
fn shown(answer: &str) -> String {
    answer.replace("\r\n", " | ")
}

/// RULE 1: every JSON answer of the pool's hosted token endpoint carries the media type that
/// endpoint states, beside its status and its document, on a served connection.
#[test]
fn the_hosted_token_endpoint_types_every_answer_on_a_served_connection() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("a runtime the emulator is served on");
    let served = runtime.block_on(served());

    // The rows differ along WHAT the endpoint answered: the grant it serves for the sign-in
    // above, and a refusal of a token it never issued.
    let rows: [(&str, String, &str); 2] = [
        (
            "the refresh grant it serves",
            format!(
                "grant_type=refresh_token&client_id={}&refresh_token={}",
                served.client_id, served.refresh_token
            ),
            "200",
        ),
        (
            "a refresh grant presenting a token this server never issued",
            format!(
                "grant_type=refresh_token&client_id={}&refresh_token=not-a-token-this-server-issued",
                served.client_id
            ),
            "400",
        ),
    ];

    for (case, body, status) in rows {
        // Both addresses the endpoint answers at: the path a client that followed the pool's
        // discovery document builds, and the domain-prefixed one this emulator also serves.
        for path in ["/oauth2/token", &format!("/{DOMAIN}/oauth2/token")] {
            let answer = exchanged(served.port, &form_request(served.port, path, &body));
            let lowered = answer.to_ascii_lowercase();
            assert!(
                lowered.starts_with(&format!("http/1.1 {status} ")),
                "case {case:?} at {path}: expected HTTP {status}, got {}",
                shown(&answer)
            );
            assert!(
                lowered.contains("content-type: application/json;charset=utf-8"),
                "case {case:?} at {path}: expected the answer typed application/json;charset=UTF-8, \
                 got {}",
                shown(&answer)
            );
            assert!(
                answer.contains("{\""),
                "case {case:?} at {path}: expected the JSON document the media type states, got {}",
                shown(&answer)
            );
        }
    }
}

/// RULE 2: a refusal of the pool's hosted user-info endpoint carries the bearer challenge that
/// names the realm it was refused in and the error class, on a served connection.
#[test]
fn the_hosted_user_info_endpoint_challenges_a_refused_credential_on_a_served_connection() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("a runtime the emulator is served on");
    let served = runtime.block_on(served());

    // The realm the refusal names: the issuer of the pool whose authorization server refused
    // the request, which names that pool — the exact spelling of that issuer is
    // `pool_issuer_address`'s own rule, and `hosted_oauth2_answer_wire_form` pins the whole
    // challenge value; what this row adds is that the challenge reaches the client at all.
    let challenge_prefix = "www-authenticate: bearer realm=";

    // The path that names the pool, which is what lets the refusal state the protection space
    // it refused the credential in.
    let path = format!("/{DOMAIN}/oauth2/userInfo");
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer \
         not-a-jwt\r\nContent-Length: 0\r\n\r\n",
        served.port
    );
    let answer = exchanged(served.port, &request);
    let lowered = answer.to_ascii_lowercase();
    assert!(
        lowered.starts_with("http/1.1 401 "),
        "expected the endpoint's refusal of a value that is no token of its form, got {}",
        shown(&answer)
    );
    let stated = lowered
        .split("\r\n")
        .find(|field| field.starts_with(challenge_prefix))
        .unwrap_or_else(|| {
            panic!(
                "expected a challenge field beginning {challenge_prefix:?} on the refusal, got {}",
                shown(&answer)
            )
        })
        .to_string();
    assert!(
        stated.contains(&served.user_pool_id.to_ascii_lowercase()),
        "expected the challenge to name the refusing pool {:?} as its realm, got {stated:?}",
        served.user_pool_id
    );
    assert!(
        stated.ends_with(", error=invalid_token"),
        "expected the challenge to name the error class of the refusal, got {stated:?}"
    );
    assert!(
        answer.contains(r#""error":"invalid_token""#),
        "expected the refusal document the endpoint states, got {}",
        shown(&answer)
    );
}
