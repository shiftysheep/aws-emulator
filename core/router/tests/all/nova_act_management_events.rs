// SPDX-License-Identifier: CC0-1.0

//! A Nova Act call in CloudTrail event history, across the services that serve one audit
//! question on one engine.
//!
//! RULE: a service that serves an API call records it as a management event of THAT service,
//! whatever the call answered, so `cloudtrail:LookupEvents` reports the call under its own
//! `eventName` with the serving service's `eventSource` — the call that was served and the one
//! its handler REFUSED alike, each joined to the response its caller got by the request id
//! that response named. A value the serving API withholds is withheld from the record too.
//! That is how a client answers "find the trace of this call", and how it tells "the attempt
//! was refused" from "nobody tried".
//!
//! Only a cross-service suite can pin this: the record is written by the service that SERVES
//! the call (Nova Act, restJson1) and read back through CloudTrail (awsJson1_1) — two
//! services over ONE engine, as `core/router/src/lib.rs` mounts them.
//!
//! Every call goes over the wire, on a router with request authentication off as every suite
//! in this crate runs it. Assembling the whole router costs stack (see `boot_serve.rs`), so
//! it is built — and the requests driven — on a sized thread.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region the calls below are signed for, and the Region their records are looked up in.
const REGION: &str = "us-east-1";

/// The access key id every call carries: a key IAM holds no record of, so it resolves to the
/// account's own identity, which carries no IAM policies and is allowed every action.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// The signing name of the service under audit.
const SIGNING_NAME: &str = "nova-act";

/// The `eventSource` CloudTrail stamps on a management event of this service: its endpoint
/// prefix in CloudTrail's `<prefix>.amazonaws.com` form.
const EVENT_SOURCE: &str = "nova-act.amazonaws.com";

/// The definition the served calls address.
const DEFINITION: &str = "audited-workflow";

/// A definition name no create of this suite ever used, which the refused read names.
const ABSENT: &str = "audited-absent";

/// The description the create carries: a value the serving API withholds from its records
/// (`WorkflowDescription` is `@sensitive`), so no record may carry it.
const WITHHELD_DESCRIPTION: &str = "a sentence no audit record may repeat";

/// What one call answered.
struct Answer {
    status: u16,
    request_id: String,
    body: bytes::Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&self.body).unwrap_or(Value::Null)
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// Dispatch one request signed for `signing_name` in [`REGION`].
fn dispatch(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: bytes::Bytes,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host.clone())
        .header(
            // The signature is never checked: this router runs with authentication off.
            // What the scope carries is the key id and the Region a handler reads.
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(body).expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let request_id = response
        .headers()
        .get("x-amzn-RequestId")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        request_id,
        body,
    }
}

/// One `restJson1` call to Nova Act.
fn nova_act(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    dispatch(
        router,
        runtime,
        SIGNING_NAME,
        method,
        path,
        &[("content-type", "application/json")],
        payload,
    )
}

/// `cloudtrail:LookupEvents` in [`REGION`], filtered on one attribute, answering each
/// reported event's envelope paired with its parsed `CloudTrailEvent` document.
fn lookup(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    attribute_key: &str,
    attribute_value: &str,
) -> Vec<(Value, Value)> {
    let answered = dispatch(
        router,
        runtime,
        "cloudtrail",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", "CloudTrail_20131101.LookupEvents"),
        ],
        bytes::Bytes::from(
            json!({
                "LookupAttributes": [{
                    "AttributeKey": attribute_key,
                    "AttributeValue": attribute_value,
                }],
                "MaxResults": 50,
            })
            .to_string(),
        ),
    );
    assert_eq!(
        answered.status,
        200,
        "LookupEvents({attribute_key}={attribute_value}) must succeed, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()["Events"]
        .as_array()
        .unwrap_or_else(|| panic!("LookupEvents reports an Events list, got {}", answered.text()))
        .iter()
        .map(|event| {
            let raw = event["CloudTrailEvent"]
                .as_str()
                .unwrap_or_else(|| panic!("an event carries its CloudTrailEvent: {event}"));
            let document: Value = serde_json::from_str(raw)
                .unwrap_or_else(|error| panic!("CloudTrailEvent is JSON ({error}): {raw}"));
            (event.clone(), document)
        })
        .collect()
}

/// The ONE reported event of `records` whose record names request `request_id` — the join a
/// client holding a response makes.
fn joined_by_request_id(
    case: &str,
    records: &[(Value, Value)],
    request_id: &str,
) -> (Value, Value) {
    let found: Vec<&(Value, Value)> = records
        .iter()
        .filter(|(_, document)| document.get("requestID") == Some(&json!(request_id)))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got {found:?}"
    );
    found[0].clone()
}

#[test]
fn nova_act_workflow_management_calls_are_in_cloudtrail_event_history() {
    std::thread::Builder::new()
        .name("nova-act-management-events".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("a current-thread runtime");

            // The three management calls this suite is about: a create that changes what the
            // account holds, a read that reports it, and a read its handler REFUSED.
            let created = nova_act(
                &router,
                &runtime,
                "PUT",
                "/workflow-definitions",
                Some(&json!({ "name": DEFINITION, "description": WITHHELD_DESCRIPTION })),
            );
            assert_eq!(
                created.status,
                201,
                "the create must be served, got {} with {:?}",
                created.status,
                created.text()
            );
            let read = nova_act(
                &router,
                &runtime,
                "GET",
                &format!("/workflow-definitions/{DEFINITION}"),
                None,
            );
            assert_eq!(
                read.status,
                200,
                "the read must be served, got {} with {:?}",
                read.status,
                read.text()
            );
            let refused = nova_act(
                &router,
                &runtime,
                "GET",
                &format!("/workflow-definitions/{ABSENT}"),
                None,
            );
            assert_eq!(
                refused.status,
                404,
                "a definition nothing created must be refused, got {} with {:?}",
                refused.status,
                refused.text()
            );

            // Every response named its own request, which is what joins a call to its record.
            for (case, request_id) in [
                ("the create", &created.request_id),
                ("the read", &read.request_id),
                ("the refused read", &refused.request_id),
            ] {
                assert!(
                    !request_id.is_empty(),
                    "case {case:?}: every response names the request it answered"
                );
            }

            // The create, found the way a client finds the record of its own call.
            let (created_event, create_record) = joined_by_request_id(
                "the create",
                &lookup(&router, &runtime, "EventName", "CreateWorkflowDefinition"),
                &created.request_id,
            );
            assert_eq!(
                (
                    create_record.get("eventName"),
                    create_record.get("eventSource"),
                    create_record.get("readOnly"),
                    create_record.get("awsRegion"),
                    create_record.get("managementEvent"),
                    create_record.get("errorCode"),
                    create_record.pointer("/requestParameters/name"),
                ),
                (
                    Some(&json!("CreateWorkflowDefinition")),
                    Some(&json!(EVENT_SOURCE)),
                    Some(&json!(false)),
                    Some(&json!(REGION)),
                    Some(&json!(true)),
                    None,
                    Some(&json!(DEFINITION)),
                ),
                "case \"the create\": expected the served call's own record, got {create_record}"
            );
            assert_eq!(
                created_event.get("EventSource"),
                Some(&json!(EVENT_SOURCE)),
                "case \"the create\": expected the envelope of its own record, got {created_event}"
            );
            // The value the serving API withholds is withheld from the record as well: the
            // member is present, carrying the redaction literal, and the sentence the caller
            // sent is nowhere in the record.
            assert_eq!(
                create_record.pointer("/requestParameters/description"),
                Some(&json!("HIDDEN_DUE_TO_SECURITY_REASONS")),
                "case \"the create\": expected the withheld member to carry the redaction \
                 literal, got {create_record}"
            );
            assert!(
                !create_record.to_string().contains(WITHHELD_DESCRIPTION),
                "case \"the create\": a record must not carry a withheld value, got \
                 {create_record}"
            );

            // The read beside it, recorded as the read it is.
            let (_, read_record) = joined_by_request_id(
                "the read",
                &lookup(&router, &runtime, "EventName", "GetWorkflowDefinition"),
                &read.request_id,
            );
            assert_eq!(
                (
                    read_record.get("readOnly"),
                    read_record.get("eventSource"),
                    read_record.get("errorCode"),
                    read_record.pointer("/requestParameters/workflowDefinitionName"),
                ),
                (
                    Some(&json!(true)),
                    Some(&json!(EVENT_SOURCE)),
                    None,
                    Some(&json!(DEFINITION)),
                ),
                "case \"the read\": expected the served read's own record, got {read_record}"
            );

            // And the refusal: the same event name, carrying the fault the caller was
            // answered with, so "the attempt was refused" is tellable from "nobody tried".
            let (_, refused_record) = joined_by_request_id(
                "the refused read",
                &lookup(&router, &runtime, "EventName", "GetWorkflowDefinition"),
                &refused.request_id,
            );
            assert_eq!(
                (
                    refused_record.get("eventSource"),
                    refused_record.get("errorCode"),
                    refused_record.pointer("/requestParameters/workflowDefinitionName"),
                ),
                (
                    Some(&json!(EVENT_SOURCE)),
                    Some(&json!("ResourceNotFoundException")),
                    Some(&json!(ABSENT)),
                ),
                "case \"the refused read\": expected the refusal's own record, got \
                 {refused_record}"
            );

            // The chain under a definition beside them: a run and the session on it are
            // calls of this service too, so each is recorded as the management event it is —
            // event history holds the management calls of a service whatever they address.
            let run = nova_act(
                &router,
                &runtime,
                "PUT",
                &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
                Some(&json!({
                    "modelId": "nova-act-v1",
                    "clientInfo": { "compatibilityVersion": 1 },
                })),
            );
            assert_eq!(
                run.status,
                201,
                "the run must be created, got {} with {:?}",
                run.status,
                run.text()
            );
            let run_id = run.json()["workflowRunId"]
                .as_str()
                .unwrap_or_else(|| panic!("the create answers a workflowRunId, got {}", run.text()))
                .to_string();
            let session = nova_act(
                &router,
                &runtime,
                "PUT",
                &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions"),
                Some(&json!({})),
            );
            assert_eq!(
                session.status,
                201,
                "the session must be created, got {} with {:?}",
                session.status,
                session.text()
            );
            assert!(
                !session.request_id.is_empty(),
                "every response names the request it answered"
            );
            // Each of the two is joined to its own response the same way the create was, so a
            // client holding either response finds that call's record and no other.
            for (case, event_name, request_id, parameter, value) in [
                (
                    "the run's create",
                    "CreateWorkflowRun",
                    &run.request_id,
                    "workflowDefinitionName",
                    DEFINITION.to_string(),
                ),
                (
                    "the session's create",
                    "CreateSession",
                    &session.request_id,
                    "workflowRunId",
                    run_id.clone(),
                ),
            ] {
                let (_, record) = joined_by_request_id(
                    case,
                    &lookup(&router, &runtime, "EventName", event_name),
                    request_id,
                );
                assert_eq!(
                    (
                        record.get("eventName"),
                        record.get("eventSource"),
                        record.get("readOnly"),
                        record.get("managementEvent"),
                        record.pointer(&format!("/requestParameters/{parameter}")),
                    ),
                    (
                        Some(&json!(event_name)),
                        Some(&json!(EVENT_SOURCE)),
                        Some(&json!(false)),
                        Some(&json!(true)),
                        Some(&json!(value)),
                    ),
                    "case {case:?}: expected the served call's own record, got {record}"
                );
            }
        })
        .expect("spawn the nova-act-management-events thread")
        .join()
        .expect("nova-act workflow management calls must be in CloudTrail event history");
}
