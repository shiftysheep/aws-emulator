// SPDX-License-Identifier: CC0-1.0

//! This service is mounted through a constructor THIS crate compiles, and what it mounts
//! serves.
//!
//! RULE under test: **a service crate's mount entry point — the `EmulatedService::new` the
//! assembling crate calls — names the one shared engine concretely, so the operation set
//! behind it (every operation's handler, its wire codec and its boxed dispatch) is
//! monomorphised and compiled ONCE, by the crate that owns those operations, instead of once
//! more in every crate that mounts it.** A constructor left generic over the engine is
//! instantiated by whichever crate first names a concrete engine for it — the assembling
//! crate — which then compiles the whole emulator's operation set inside one compilation
//! unit.
//!
//! The rule is about how the code is COMPILED, so the census that holds every service crate
//! to it lives beside the assembled router
//! (`core/router/tests/all/every_service_is_mounted_through_a_constructor_its_own_crate_compiles.rs`).
//! What this suite adds is the half a census cannot show: that the service the specialised
//! constructor builds SERVES — mounted on a `MultiServiceRouter` over the one shared engine,
//! exactly as `core/router/src/lib.rs` mounts it, it answers a write, reports that write back
//! through a later read, and refuses a read of a name no write minted.
//!
//! The rows span what the rule generalises over for one service: a create, the read that
//! reports it, a second create under another name, the listing that reports both, and a read
//! of an absent name. Nothing here reads the clock or waits.

use std::collections::BTreeSet;
use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService;

/// IAM's API version, as its model's `awsQuery` envelope names it.
const API_VERSION: &str = "2010-05-08";

/// The Region these requests are signed for. IAM is global, so no resource names it.
const REGION: &str = "us-east-1";

/// This service mounted the way the assembled emulator mounts it: one shared engine, through
/// the constructor this crate compiles.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One `awsQuery` call of this service, answered as `(status, body)`.
async fn call(router: &MultiServiceRouter, action: &str, members: &[(&str, &str)]) -> (u16, String) {
    let mut body = format!("Action={action}&Version={API_VERSION}");
    for (name, value) in members {
        body.push('&');
        body.push_str(name);
        body.push('=');
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    body.push(char::from(byte));
                }
                other => body.push_str(&format!("%{other:02X}")),
            }
        }
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("iam.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iam/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// The text of every `<name>…</name>` element of an answer this emulator itself produced.
fn elements(body: &str, name: &str) -> Vec<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut held = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.find(&open) {
        rest = &rest[at + open.len()..];
        match rest.find(&close) {
            Some(end) => {
                held.push(rest[..end].to_string());
                rest = &rest[end + close.len()..];
            }
            None => break,
        }
    }
    held
}

#[tokio::test]
async fn the_mounted_service_serves_a_write_and_reports_it_back() {
    let router = emulator();

    // Two writes, so the read below reports what one write stored rather than the only record
    // there is.
    let names = ["mount-check-first", "mount-check-second"];
    for name in names {
        let (status, body) = call(&router, "CreateUser", &[("UserName", name)]).await;
        assert_eq!(
            status, 200,
            "case CreateUser {name:?}: expected 200, got {status} with {body}"
        );
        assert_eq!(
            elements(&body, "UserName"),
            vec![name.to_string()],
            "case CreateUser {name:?}: expected the answer to name the user it minted, got {body}"
        );
    }

    // Each write is reported back by its own read...
    for name in names {
        let (status, body) = call(&router, "GetUser", &[("UserName", name)]).await;
        assert_eq!(
            status, 200,
            "case GetUser {name:?}: expected 200, got {status} with {body}"
        );
        assert_eq!(
            elements(&body, "UserName"),
            vec![name.to_string()],
            "case GetUser {name:?}: expected the user the write stored, got {body}"
        );
    }

    // ...and by the listing, which reports both and nothing else of this run's making.
    let (status, body) = call(&router, "ListUsers", &[]).await;
    assert_eq!(
        status, 200,
        "case ListUsers: expected 200, got {status} with {body}"
    );
    let listed: BTreeSet<String> = elements(&body, "UserName").into_iter().collect();
    for name in names {
        assert!(
            listed.contains(name),
            "case ListUsers: expected {name:?} among the listed users, got {listed:?}"
        );
    }

    // A name no write minted is refused rather than invented, which is what shows the reads
    // above report STORED state.
    let (status, body) = call(&router, "GetUser", &[("UserName", "mount-check-absent")]).await;
    assert_eq!(
        status, 404,
        "case GetUser of a name no write minted: expected 404, got {status} with {body}"
    );
    assert!(
        body.contains("NoSuchEntity"),
        "case GetUser of a name no write minted: expected the modelled NoSuchEntity code, got \
         {body}"
    );
}
