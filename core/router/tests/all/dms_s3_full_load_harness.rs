// SPDX-License-Identifier: CC0-1.0

//! What every suite about a DMS full load into Amazon S3 needs to drive the two services:
//! the router carrying both over ONE engine ([`emulator`]), the request writers for each
//! wire ([`dms`], [`s3`]), the setup each run starts from (a provisioned replication
//! instance, a pair of `s3` endpoints, a created task) and the poll loops that wait for the
//! transitions the clock owes.
//!
//! They live here, ONCE, because a suite that writes its own drifts from the others: a
//! differently signed request, a differently built endpoint or a poll that waits on a
//! different condition changes what the suite is actually asserting — and because four
//! suites each carrying a copy of them is four copies of the same code in this crate's one
//! test binary, which is linked with every service crate in the workspace.
//!
//! The suites that call it: `dms_s3_full_load_task_run`,
//! `dms_s3_full_load_target_listing`, `dms_s3_full_load_target_object_read` and
//! `dms_table_accounting`. Each keeps only what its OWN rule is about — the
//! rows it is asserted over and the reads that rule is read through.
//!
//! It holds no `#[test]`: it is a module of this crate's one integration-test target, like
//! `query_wire` beside it, and the suites reach it as `use crate::dms_s3_full_load_harness::*;`.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request of these suites is signed for.
pub(crate) const REGION: &str = "us-east-1";

/// The long-term key every emulator publishes, which is what these calls are signed with.
/// The signature itself is never checked: this router runs with request authentication off,
/// as every suite in this crate runs it.
pub(crate) const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// The `X-Amz-Target` prefix of DMS, which is its Smithy service shape name.
pub(crate) const DMS_TARGET_PREFIX: &str = "AmazonDMSv20160101";

/// The one full-load object a table's rows arrive at an Amazon S3 target as.
pub(crate) const FULL_LOAD_OBJECT: &str = "LOAD00000001.csv";

/// What a reader answers where the value it was asked for is absent.
pub(crate) const MISSING: &str = "<missing>";

/// How long one poll of a clock-owed transition waits before asking again.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long a poll loop waits for a clock-owed transition before giving up. Far past every
/// span this emulator gives one, so a loaded machine does not fail a case the clock would
/// have settled.
pub(crate) const POLL_BUDGET: Duration = Duration::from_secs(120);

/// The two services these rules span, over ONE engine.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_databasemigrationservice_amazondmsv20160101::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`.
pub(crate) fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={AMBIENT_KEY}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// What one call answered.
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) headers: http::HeaderMap,
    pub(crate) body: Bytes,
}

impl Answer {
    /// The body as text.
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The body as JSON, `Null` when it is neither JSON nor present.
    pub(crate) fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// One response header, or a marker naming its absence.
    pub(crate) fn header(&self, name: &str) -> String {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or(MISSING)
            .to_string()
    }
}

/// Dispatch one request as it arrives on the wire.
pub(crate) async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answer {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(body).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// One DMS call, as an awsJson1_1 client makes it.
pub(crate) async fn dms(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    let target = format!("{DMS_TARGET_PREFIX}.{operation}");
    dispatch(
        router,
        "POST",
        &format!("dms.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &target),
            ("authorization", &authorization("dms")),
        ],
        Bytes::from(body.to_string()),
    )
    .await
}

/// One DMS call that has to succeed, answering its body as JSON.
pub(crate) async fn dms_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let answer = dms(router, operation, body).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected {operation} to answer 200, got {} with {:?}",
        answer.status,
        answer.text()
    );
    answer.json()
}

/// One Amazon S3 REST call, path-style as the emulator serves it.
pub(crate) async fn s3(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answer {
    let mut with_credential: Vec<(&str, &str)> = headers.to_vec();
    let credential = authorization("s3");
    with_credential.push(("authorization", &credential));
    dispatch(
        router,
        method,
        &format!("s3.{REGION}.amazonaws.com"),
        path,
        &with_credential,
        body,
    )
    .await
}

/// Create one bucket, which has to succeed.
pub(crate) async fn bucket(router: &MultiServiceRouter, case: &str, name: &str) {
    let created = s3(router, "PUT", &format!("/{name}"), &[], Bytes::new()).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateBucket({name}) must succeed, got {} with {:?}",
        created.status,
        created.text()
    );
}

/// Write one object, declaring `media_type` where the writing client declares one, which has
/// to succeed.
pub(crate) async fn stage(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    key: &str,
    media_type: Option<&str>,
    body: &str,
) {
    let headers: Vec<(&str, &str)> = match media_type {
        Some(media_type) => vec![("content-type", media_type)],
        None => Vec::new(),
    };
    let written = s3(
        router,
        "PUT",
        &format!("/{name}/{key}"),
        &headers,
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: PutObject({name}/{key}) must succeed, got {} with {:?}",
        written.status,
        written.text()
    );
}

/// A replication instance that has finished provisioning, and its ARN.
pub(crate) async fn available_instance(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> String {
    let created = dms_ok(
        router,
        case,
        "CreateReplicationInstance",
        &json!({
            "ReplicationInstanceIdentifier": identifier,
            "ReplicationInstanceClass": "dms.t3.medium",
        }),
    )
    .await;
    let arn = text(&created, "/ReplicationInstance/ReplicationInstanceArn");
    let deadline = tokio::time::Instant::now() + POLL_BUDGET;
    loop {
        let described = dms_ok(
            router,
            case,
            "DescribeReplicationInstances",
            &json!({
                "Filters": [{ "Name": "replication-instance-arn", "Values": [arn] }],
            }),
        )
        .await;
        let status = text(&described, "/ReplicationInstances/0/ReplicationInstanceStatus");
        if status == "available" {
            return arn;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the replication instance never reached available, last {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// An s3 endpoint over `name`/`folder`, and its ARN.
pub(crate) async fn s3_endpoint(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    endpoint_type: &str,
    name: &str,
    folder: Option<&str>,
) -> String {
    let mut settings = json!({ "BucketName": name });
    if let Some(folder) = folder {
        settings["BucketFolder"] = json!(folder);
    }
    let created = dms_ok(
        router,
        case,
        "CreateEndpoint",
        &json!({
            "EndpointIdentifier": identifier,
            "EndpointType": endpoint_type,
            "EngineName": "s3",
            "S3Settings": settings,
        }),
    )
    .await;
    text(&created, "/Endpoint/EndpointArn")
}

/// What one task is created over: the identifier it carries, the instance it runs on, the two
/// endpoints it moves between, and the migration type and table mappings it carries.
pub(crate) struct TaskSetup<'a> {
    pub(crate) identifier: &'a str,
    pub(crate) instance_arn: &'a str,
    pub(crate) source_arn: &'a str,
    pub(crate) target_arn: &'a str,
    pub(crate) migration_type: &'a str,
    pub(crate) table_mappings: &'a str,
}

/// A replication task that has finished being created, and its ARN.
pub(crate) async fn ready_task(
    router: &MultiServiceRouter,
    case: &str,
    setup: &TaskSetup<'_>,
) -> String {
    let created = dms_ok(
        router,
        case,
        "CreateReplicationTask",
        &json!({
            "ReplicationTaskIdentifier": setup.identifier,
            "SourceEndpointArn": setup.source_arn,
            "TargetEndpointArn": setup.target_arn,
            "ReplicationInstanceArn": setup.instance_arn,
            "MigrationType": setup.migration_type,
            "TableMappings": setup.table_mappings,
        }),
    )
    .await;
    let arn = text(&created, "/ReplicationTask/ReplicationTaskArn");
    let deadline = tokio::time::Instant::now() + POLL_BUDGET;
    loop {
        let status = text(&described_task(router, case, &arn).await, "/Status");
        if status == "ready" {
            return arn;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the replication task never reached ready, last {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A `full-load` replication task that has finished being created, and its ARN — the one
/// migration type every suite but the task-run one is read over.
pub(crate) async fn full_load_task(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    instance_arn: &str,
    source_arn: &str,
    target_arn: &str,
    table_mappings: &str,
) -> String {
    ready_task(
        router,
        case,
        &TaskSetup {
            identifier,
            instance_arn,
            source_arn,
            target_arn,
            migration_type: "full-load",
            table_mappings,
        },
    )
    .await
}

/// One task, as `DescribeReplicationTasks` reports it.
pub(crate) async fn described_task(
    router: &MultiServiceRouter,
    case: &str,
    task_arn: &str,
) -> Value {
    let described = dms_ok(
        router,
        case,
        "DescribeReplicationTasks",
        &json!({
            "Filters": [{ "Name": "replication-task-arn", "Values": [task_arn] }],
        }),
    )
    .await;
    described
        .pointer("/ReplicationTasks/0")
        .cloned()
        .unwrap_or(Value::Null)
}

/// Poll the task until its run's full load reports itself complete, and answer the task.
///
/// The condition is the LOAD finishing, not the task stopping: whether the task then stops is
/// part of the rule a caller asserts for itself.
pub(crate) async fn loaded_task(
    router: &MultiServiceRouter,
    case: &str,
    task_arn: &str,
) -> Value {
    let deadline = tokio::time::Instant::now() + POLL_BUDGET;
    loop {
        let task = described_task(router, case, task_arn).await;
        if task
            .pointer("/ReplicationTaskStats/FullLoadProgressPercent")
            .and_then(Value::as_i64)
            == Some(100)
        {
            return task;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the task's full load never reported itself complete, last {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll the task until it reports a `running` status, and answer it.
pub(crate) async fn running_task(
    router: &MultiServiceRouter,
    case: &str,
    task_arn: &str,
) -> Value {
    let deadline = tokio::time::Instant::now() + POLL_BUDGET;
    loop {
        let task = described_task(router, case, task_arn).await;
        if text(&task, "/Status") == "running" {
            return task;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the task never reached running, last {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The string at `pointer` in `value`, or a marker naming its absence.
pub(crate) fn text(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or(MISSING)
        .to_string()
}

/// The integer at `pointer` in `value`.
pub(crate) fn number(value: &Value, pointer: &str) -> Option<i64> {
    value.pointer(pointer).and_then(Value::as_i64)
}

/// Every `<name>…</name>` span of an XML body, body text only — how an Amazon S3 listing is
/// read here.
pub(crate) fn xml_spans(body: &str, name: &str) -> Vec<String> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        let from = start + open.len();
        let Some(end) = rest[from..].find(&close) else {
            break;
        };
        found.push(rest[from..from + end].to_string());
        rest = &rest[from + end + close.len()..];
    }
    found
}

/// The first `<name>…</name>` span of an XML body, or a marker naming its absence.
pub(crate) fn xml_span(body: &str, name: &str) -> String {
    xml_spans(body, name)
        .into_iter()
        .next()
        .unwrap_or_else(|| MISSING.to_string())
}

/// The text of one XML element, with the entity escapes an Amazon S3 listing writes resolved:
/// an `ETag` is a quoted hash, and XML escapes the quotation marks it carries.
pub(crate) fn xml_text(body: &str, name: &str) -> String {
    xml_span(body, name)
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

/// `rest` with `folder` in front of it, where the endpoint carries one.
pub(crate) fn under(folder: Option<&str>, rest: &str) -> String {
    match folder {
        Some(folder) => format!("{folder}/{rest}"),
        None => rest.to_string(),
    }
}
