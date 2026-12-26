// SPDX-License-Identifier: CC0-1.0

//! A tools session mounts only a filesystem whose access point EXISTS.
//!
//! THE RULE under test: a `filesystemConfigurations` entry names an access point another
//! service owns, so a start resolves it against that service's own store — a session whose
//! configuration names an Amazon EFS access point that service holds none of is refused and
//! no session is started, while one naming an access point it holds starts and reports the
//! mount it was asked for.
//!
//! The rows span what the rule generalises over: which start carries the configuration
//! (`StartCodeInterpreterSession` and `StartBrowserSession` both do), whether the access
//! point exists, where in the list the unresolvable entry sits, and an access point the
//! owner once held and has since deleted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_efs_magnolioapiservice_v20150201 as efs;

use super::harness::{create_code_interpreter, create_efs_access_point, label};

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// The code interpreter the sessions below are started on.
const INTERPRETER: &str = "aws.codeinterpreter.v1";

/// The browser the sessions below are started on.
const BROWSER: &str = "aws.browser.v1";

/// The emulator: the AgentCore data plane under test, over the one shared engine that also
/// carries the store of the service that OWNS access points.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    create_code_interpreter(&engine, INTERPRETER);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request; the SigV4 credential scope is what routes it to this service.
async fn send(router: &MultiServiceRouter, path: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://bedrock-agentcore.{REGION}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        serde_json::from_slice(response.body()).unwrap_or(Value::Null),
    )
}

/// `StartCodeInterpreterSession` and `StartBrowserSession`, each with the filesystems the
/// request asks to mount.
async fn start_code_interpreter_session(
    router: &MultiServiceRouter,
    mounts: Value,
) -> (u16, Value) {
    send(
        router,
        &format!("/code-interpreters/{}/sessions/start", label(INTERPRETER)),
        json!({"filesystemConfigurations": mounts}),
    )
    .await
}

async fn start_browser_session(router: &MultiServiceRouter, mounts: Value) -> (u16, Value) {
    send(
        router,
        &format!("/browsers/{}/sessions/start", label(BROWSER)),
        json!({"filesystemConfigurations": mounts}),
    )
    .await
}

/// One EFS mount, as `EfsConfiguration` models it.
fn efs_mount(access_point_arn: &str, mount_path: &str) -> Value {
    json!({"efsConfiguration": {
        "accessPointArn": access_point_arn,
        "mountPath": mount_path,
        "fileSystemArn": format!("arn:aws:elasticfilesystem:{REGION}:000000000000:file-system/fs-0123456789abcdef0"),
    }})
}

/// One S3 mount, the union's other member: no component of this emulator owns an `s3files`
/// access point, so nothing is resolved for it.
fn s3_mount(mount_path: &str) -> Value {
    json!({"s3FilesConfiguration": {
        "accessPointArn": format!("arn:aws:s3files:{REGION}:000000000000:file-system/fs-0123456789abcdef0/access-point/fsap-0123456789abcdef0"),
        "mountPath": mount_path,
        "fileSystemArn": format!("arn:aws:s3files:{REGION}:000000000000:file-system/fs-0123456789abcdef0"),
    }})
}

/// An access point ARN of the published form that no access point exists for.
fn unknown_access_point(id: &str) -> String {
    format!("arn:aws:elasticfilesystem:{REGION}:000000000000:access-point/{id}")
}

/// How many code-interpreter sessions and browser sessions this emulator holds, so a refused
/// start can be shown to have started nothing.
fn session_counts(engine: &engine::InMemoryEngine) -> (usize, usize) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    (
        store
            .code_interpreters
            .values()
            .map(|held| held.sessions.len())
            .sum(),
        store.browsers.values().map(|held| held.sessions.len()).sum(),
    )
}

#[tokio::test]
async fn a_session_mounts_only_a_filesystem_whose_access_point_exists() {
    let (router, engine) = emulator();
    let held = create_efs_access_point(&engine, REGION, "fsap-00000000000000001");
    let deleted = create_efs_access_point(&engine, REGION, "fsap-00000000000000002");
    // The owner has accepted the delete of the second one, so it is gone as far as anything
    // mounting it is concerned.
    {
        let state = efs::state::service_state(&*engine).expect("the Amazon EFS state");
        let mut store = state.lock();
        store.begin_access_point_deletion("fsap-00000000000000002", std::time::SystemTime::now());
        if let Some(record) = store.access_points.get_mut("fsap-00000000000000002") {
            record.deleted_at = Some(std::time::SystemTime::now());
        }
    }

    // (case, the filesystems the start asks to mount, whether a session is started)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("no filesystem at all", json!([]), true),
        (
            "one access point the owner holds",
            json!([efs_mount(&held, "/mnt/efs")]),
            true,
        ),
        (
            "an access point nothing ever created",
            json!([efs_mount(&unknown_access_point("fsap-0123456789abcdef0"), "/mnt/efs")]),
            false,
        ),
        (
            "an access point the owner has deleted",
            json!([efs_mount(&deleted, "/mnt/efs")]),
            false,
        ),
        (
            "an unresolvable entry after a resolvable one",
            json!([
                efs_mount(&held, "/mnt/one"),
                efs_mount(&unknown_access_point("fsap-fedcba98765432100"), "/mnt/two"),
            ]),
            false,
        ),
        (
            "an S3 entry, whose access point no component here owns",
            json!([s3_mount("/mnt/s3")]),
            true,
        ),
    ];

    for (case, mounts, starts) in rows {
        for surface in ["code interpreter", "browser"] {
            let (interpreters_before, browsers_before) = session_counts(&engine);
            let (status, answered) = if surface == "code interpreter" {
                start_code_interpreter_session(&router, mounts.clone()).await
            } else {
                start_browser_session(&router, mounts.clone()).await
            };
            let (interpreters_after, browsers_after) = session_counts(&engine);
            let started = if surface == "code interpreter" {
                interpreters_after - interpreters_before
            } else {
                browsers_after - browsers_before
            };
            if starts {
                assert_eq!(
                    status, 200,
                    "case {case:?} on the {surface} start: expected HTTP 200, got {status} with \
                     {answered:?}"
                );
                assert_eq!(
                    started, 1,
                    "case {case:?} on the {surface} start: expected one session started, got \
                     {started}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?} on the {surface} start: expected the start to be refused, got \
                 {status} with {answered:?}"
            );
            assert_eq!(
                answered
                    .get("__type")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                "ValidationException",
                "case {case:?} on the {surface} start: expected a ValidationException, got \
                 {answered:?}"
            );
            assert_eq!(
                answered["fieldList"][0]["name"].as_str().unwrap_or_default(),
                "filesystemConfigurations",
                "case {case:?} on the {surface} start: expected the refusal to name the member \
                 that failed, got {answered:?}"
            );
            assert_eq!(
                started, 0,
                "case {case:?} on the {surface} start: expected no session started, got {started}"
            );
        }
    }
}
