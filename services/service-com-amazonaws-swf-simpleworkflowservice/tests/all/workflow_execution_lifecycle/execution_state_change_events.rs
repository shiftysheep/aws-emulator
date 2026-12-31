// SPDX-License-Identifier: CC0-1.0

//! The events a WORKFLOW EXECUTION's own state changes are published as, end to end over
//! the wire.
//!
//! THE RULE: Amazon SWF is an event source, so every change of a workflow execution's own
//! status — the start that opens a run, and the close that ends it, whatever made it — is
//! published onto the account's default EventBridge bus as `source` `aws.swf` /
//! `detail-type` `Simple Workflow Execution State Change`, naming the DOMAIN the run lives
//! in in the envelope's `resources` and carrying in the event `detail` the history event
//! that made the change (`eventId`, `eventType`) together with
//! `workflowExecutionDetail.executionInfo` — the same record `DescribeWorkflowExecution`
//! answers from, so `execution` is the `(workflowId, runId)` the start minted,
//! `executionStatus` is `OPEN` until the run closes and `CLOSED` with the matching
//! `closeStatus` afterwards, and `cancelRequested` is what the run carries. A default-bus
//! rule whose `EventPattern` selects that source and detail-type therefore delivers one
//! message per state change to its targets.
//!
//! The rows span what the rule generalises over: WHICH transition the change is (a client's
//! start, a client's terminate, a decider's complete, fail and cancel, a child run a
//! decision started, and the start-to-close timeout the clock owes), the domain the run
//! lives in, the workflow type it is of, and the optional members a start carries (`input`,
//! `tagList`). The recorded case — a start whose event a rule matching the workflow type
//! receives — is one row of the first table.
//!
//! Nothing here reads this crate's own state: EventBridge and Amazon SQS are mounted BESIDE
//! Amazon SWF on one engine, exactly as the assembled router mounts them, the rule and its
//! target are made through EventBridge's own API, and every event is read off the queue that
//! rule delivered it to.
//!
//! Nothing here sleeps for a publication either: each wait POLLS for the condition until a
//! generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents as eventbridge;
use service_com_amazonaws_sqs_amazonsqs as sqs;
use service_com_amazonaws_swf_simpleworkflowservice as swf;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call here is signed for, and so the Region the domains, the bus and the
/// queue below live in.
const REGION: &str = "us-east-1";

/// The `source` and the `detail-type` a workflow execution's state change is published
/// under, spelled out here rather than imported, so a wrong constant in the implementation
/// cannot make a test pass.
const EVENT_SOURCE: &str = "aws.swf";
const DETAIL_TYPE: &str = "Simple Workflow Execution State Change";

/// The task list every run here is started on, and the timeouts its type is registered
/// with: long enough that no row's run is reaped before it is closed on purpose.
const TASK_LIST: &str = "state-changes";
const EXECUTION_TIMEOUT: &str = "300";
const TASK_TIMEOUT: &str = "300";

/// How long a wait keeps looking for a published event before giving up. Generous: the
/// publication is made on the call's own path, so this is many times the work one row does
/// and still lets a broken case fail rather than hang.
const DELIVERY_BUDGET: Duration = Duration::from_secs(30);

/// How long a wait pauses between looks.
const LOOK_INTERVAL: Duration = Duration::from_millis(20);

/// How many `ReceiveMessage` rounds one drain makes: a receive answers at most ten
/// messages, and this is well above what one table publishes.
const MAX_RECEIVE_ROUNDS: usize = 12;

/// Amazon SWF, EventBridge and Amazon SQS over ONE shared engine, exactly as the assembled
/// router mounts them: the bus a state change is published onto and the queue a rule
/// delivers it to are each that service's own resource.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(swf::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(eventbridge::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(sqs::EmulatedService::new(engine));
    router
}

/// One `awsJson` RPC call against the service whose signing name is `signing_name`,
/// answering the status and the payload.
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    json_version: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header(
            "content-type",
            format!("application/x-amz-json-{json_version}"),
        )
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDSWFEVENTS/20260101/{REGION}/\
                 {signing_name}/aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed JSON request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = if response.body().is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, payload)
}

/// One Amazon SWF call, answering the status and the payload.
async fn swf_call(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    json_call(router, "swf", "SimpleWorkflowService", "1.0", operation, body).await
}

/// One Amazon SWF call, which must be served.
async fn swf_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, payload) = swf_call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SWF {operation} must answer 200, got {status} with {payload}"
    );
    payload
}

/// One EventBridge call, which must be served.
async fn events_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, payload) = json_call(router, "events", "AWSEvents", "1.1", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: EventBridge {operation} must answer 200, got {status} with {payload}"
    );
    payload
}

/// One Amazon SQS call, which must be served.
async fn sqs_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, payload) = json_call(router, "sqs", "AmazonSQS", "1.0", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SQS {operation} must answer 200, got {status} with {payload}"
    );
    payload
}

/// A queue made through Amazon SQS itself and carrying the grant a rule's target needs —
/// EventBridge makes the target's `sqs:SendMessage` as its own service principal and relies
/// on the queue's resource-based policy — answering its url and the ARN a rule names it by.
async fn queue(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = sqs_ok(router, case, "CreateQueue", json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue must answer a QueueUrl, got {created}"))
        .to_string();
    let attributes = sqs_ok(
        router,
        case,
        "GetQueueAttributes",
        json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: GetQueueAttributes must answer a QueueArn, got {attributes}")
        })
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "events.amazonaws.com" },
            "Action": "sqs:SendMessage",
            "Resource": &arn,
        }],
    })
    .to_string();
    sqs_ok(
        router,
        case,
        "SetQueueAttributes",
        json!({ "QueueUrl": &url, "Attributes": { "Policy": policy } }),
    )
    .await;
    (url, arn)
}

/// A default-bus rule carrying `pattern`, delivering to a queue of its own, and that queue's
/// url — the wiring every test here watches the events through.
async fn watched_queue(router: &MultiServiceRouter, case: &str, name: &str, pattern: Value) -> String {
    let (url, queue_arn) = queue(router, case, name).await;
    events_ok(
        router,
        case,
        "PutRule",
        json!({ "Name": name, "State": "ENABLED", "EventPattern": pattern.to_string() }),
    )
    .await;
    let targeted = events_ok(
        router,
        case,
        "PutTargets",
        json!({ "Rule": name, "Targets": [{ "Id": "t1", "Arn": queue_arn }] }),
    )
    .await;
    assert_eq!(
        targeted["FailedEntryCount"].as_i64(),
        Some(0),
        "case {case:?}: PutTargets must accept the queue target, got {targeted}"
    );
    url
}

/// The pattern that selects every workflow-execution state change of this account.
fn every_state_change() -> Value {
    json!({ "source": [EVENT_SOURCE], "detail-type": [DETAIL_TYPE] })
}

/// Every event waiting on `url` right now, taken off the queue so a later drain reports only
/// what arrived after this one.
async fn drain(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let mut events = Vec::new();
    for _ in 0..MAX_RECEIVE_ROUNDS {
        let received = sqs_ok(
            router,
            case,
            "ReceiveMessage",
            json!({ "QueueUrl": url, "MaxNumberOfMessages": 10, "WaitTimeSeconds": 0 }),
        )
        .await;
        let messages = received["Messages"].as_array().cloned().unwrap_or_default();
        if messages.is_empty() {
            break;
        }
        for message in messages {
            if let Some(handle) = message["ReceiptHandle"].as_str() {
                sqs_ok(
                    router,
                    case,
                    "DeleteMessage",
                    json!({ "QueueUrl": url, "ReceiptHandle": handle }),
                )
                .await;
            }
            let body = message["Body"].as_str().unwrap_or_default();
            events.push(::serde_json::from_str::<Value>(body).unwrap_or_else(|error| {
                panic!("case {case:?}: a delivered event is JSON ({error}): {body}")
            }));
        }
    }
    events
}

/// The `runId` the event `event` is about, when it carries one.
fn event_run_id(event: &Value) -> Option<&str> {
    event["detail"]["workflowExecutionDetail"]["executionInfo"]["execution"]["runId"].as_str()
}

/// At least `want` events about the run `run_id`, looked for until the deadline passes
/// rather than waited out, so the answer is the one the service published however fast the
/// host runs. Every other event drained on the way is kept in `spare`, so nothing one row
/// published is lost to another row's look.
async fn delivered_for(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    run_id: &str,
    want: usize,
    spare: &mut Vec<Value>,
) -> Vec<Value> {
    let deadline = Instant::now() + DELIVERY_BUDGET;
    let mut mine: Vec<Value> = Vec::new();
    loop {
        let held: Vec<Value> = std::mem::take(spare);
        for event in held.into_iter().chain(drain(router, case, url).await) {
            if event_run_id(&event) == Some(run_id) {
                mine.push(event);
            } else {
                spare.push(event);
            }
        }
        if mine.len() >= want {
            return mine;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {want} state change(s) for the run {run_id:?} must be delivered, \
             got {mine:?} and drained {spare:?} beside them"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The one event in `events` whose `detail.eventType` is `event_type`, or a panic naming the
/// case.
fn only_change<'a>(case: &str, events: &'a [Value], event_type: &str) -> &'a Value {
    let matching: Vec<&Value> = events
        .iter()
        .filter(|candidate| candidate["detail"]["eventType"].as_str() == Some(event_type))
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "case {case:?}: exactly one {event_type} state change is published, got {events:?}"
    );
    matching[0]
}

/// Register `domain` and the workflow type `workflow_type` in it, with every default a start
/// needs. A domain this test already registered is left as it is — rows that share a domain
/// each name the type they need in it.
async fn seeded(
    router: &MultiServiceRouter,
    case: &str,
    domain: &str,
    workflow_type: (&str, &str),
) {
    let (status, payload) = swf_call(
        router,
        "RegisterDomain",
        json!({ "name": domain, "workflowExecutionRetentionPeriodInDays": "7" }),
    )
    .await;
    assert!(
        status == 200
            || payload["__type"]
                .as_str()
                .is_some_and(|code| code.ends_with("DomainAlreadyExistsFault")),
        "case {case:?}: RegisterDomain must either register {domain:?} or report that it is \
         already registered, got {status} with {payload}"
    );
    let (status, payload) = swf_call(
        router,
        "RegisterWorkflowType",
        json!({
            "domain": domain,
            "name": workflow_type.0,
            "version": workflow_type.1,
            "defaultTaskList": { "name": TASK_LIST },
            "defaultChildPolicy": "TERMINATE",
            "defaultExecutionStartToCloseTimeout": EXECUTION_TIMEOUT,
            "defaultTaskStartToCloseTimeout": TASK_TIMEOUT,
        }),
    )
    .await;
    assert!(
        status == 200
            || payload["__type"]
                .as_str()
                .is_some_and(|code| code.ends_with("TypeAlreadyExistsFault")),
        "case {case:?}: RegisterWorkflowType must either register {workflow_type:?} or report \
         that it is already registered, got {status} with {payload}"
    );
}

/// Start one run and answer the `runId` the service minted for it.
async fn start_run(
    router: &MultiServiceRouter,
    case: &str,
    domain: &str,
    workflow_id: &str,
    workflow_type: (&str, &str),
    extra: Value,
) -> String {
    let mut body = json!({
        "domain": domain,
        "workflowId": workflow_id,
        "workflowType": { "name": workflow_type.0, "version": workflow_type.1 },
    });
    if let (Some(target), Some(source)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    let started = swf_ok(router, case, "StartWorkflowExecution", body).await;
    started["runId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: StartWorkflowExecution must mint a runId, got {started}"))
        .to_string()
}

/// The ARN Amazon SWF knows `domain` by, read back from the service that owns it rather than
/// built here.
async fn domain_arn(router: &MultiServiceRouter, case: &str, domain: &str) -> String {
    let described = swf_ok(router, case, "DescribeDomain", json!({ "name": domain })).await;
    described["domainInfo"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeDomain must report the domain ARN, got {described}"))
        .to_string()
}

/// The `executionInfo` `DescribeWorkflowExecution` answers for one run.
async fn described_info(
    router: &MultiServiceRouter,
    case: &str,
    domain: &str,
    workflow_id: &str,
    run_id: &str,
) -> Value {
    let described = swf_ok(
        router,
        case,
        "DescribeWorkflowExecution",
        json!({
            "domain": domain,
            "execution": { "workflowId": workflow_id, "runId": run_id },
        }),
    )
    .await;
    described["executionInfo"].clone()
}

/// Assert the ENVELOPE every state change of this service carries.
fn assert_envelope(case: &str, event: &Value, domain_arn: &str) {
    assert_eq!(
        event["source"].as_str(),
        Some(EVENT_SOURCE),
        "case {case:?}: the source of an Amazon SWF event is {EVENT_SOURCE}, got {event}"
    );
    assert_eq!(
        event["detail-type"].as_str(),
        Some(DETAIL_TYPE),
        "case {case:?}: the detail-type of a workflow execution's state change is \
         {DETAIL_TYPE}, got {event}"
    );
    assert_eq!(
        event["resources"],
        json!([domain_arn]),
        "case {case:?}: the envelope names the domain the run lives in, got {event}"
    );
    assert_eq!(
        event["account"].as_str(),
        Some(engine::EMULATOR_ACCOUNT_ID),
        "case {case:?}: the envelope names the account the run belongs to, got {event}"
    );
    assert_eq!(
        event["region"].as_str(),
        Some(REGION),
        "case {case:?}: the envelope names the Region the call was made in, got {event}"
    );
    assert!(
        event["id"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: the envelope carries a non-empty id, got {event}"
    );
    assert!(
        event["time"]
            .as_str()
            .is_some_and(|time| time.ends_with('Z') && time.contains('T')),
        "case {case:?}: the envelope carries an RFC3339 time ending in Z, got {event}"
    );
}

/// One row of the start table: a run opened under its own domain, type and optional members.
struct StartRow {
    case: &'static str,
    domain: &'static str,
    workflow_id: &'static str,
    workflow_type: (&'static str, &'static str),
    /// The optional start members this row carries beside the required ones.
    extra: fn() -> Value,
    /// The `tagList` the published `executionInfo` must carry, or `None` where the row
    /// carries no tag at all and the member is absent.
    tags: Option<Vec<&'static str>>,
}

#[tokio::test]
async fn every_started_run_is_published_as_a_state_change_on_the_default_bus() {
    // The rows differ in what the rule generalises over: the domain the run lives in, the
    // type it is of, the shape of its `workflowId`, and the optional members the start
    // carries — the recorded case (a plain start whose type a rule matches) is the first.
    let rows = [
        StartRow {
            case: "a plain start",
            domain: "events-domain",
            workflow_id: "order-1",
            workflow_type: ("order", "1.0"),
            extra: || json!({}),
            tags: None,
        },
        StartRow {
            case: "a start carrying input and tags",
            domain: "events-domain",
            workflow_id: "order-2",
            workflow_type: ("order", "1.0"),
            extra: || json!({ "input": "{\"size\":3}", "tagList": ["red", "blue"] }),
            tags: Some(vec!["red", "blue"]),
        },
        StartRow {
            case: "a start of another type in the same domain",
            domain: "events-domain",
            workflow_id: "shipment-1",
            workflow_type: ("shipment", "2.1"),
            extra: || json!({ "tagList": ["only-one"] }),
            tags: Some(vec!["only-one"]),
        },
        StartRow {
            case: "a start in another domain",
            domain: "other-events-domain",
            workflow_id: "order-1",
            workflow_type: ("order", "1.0"),
            extra: || json!({ "input": "" }),
            tags: None,
        },
    ];

    let router = emulator();
    let url = watched_queue(&router, "setup", "swf-starts", every_state_change()).await;
    let mut spare: Vec<Value> = Vec::new();
    for row in &rows {
        seeded(&router, row.case, row.domain, row.workflow_type).await;
        let arn = domain_arn(&router, row.case, row.domain).await;
        let run_id = start_run(
            &router,
            row.case,
            row.domain,
            row.workflow_id,
            row.workflow_type,
            (row.extra)(),
        )
        .await;

        let events = delivered_for(&router, row.case, &url, &run_id, 1, &mut spare).await;
        let event = only_change(row.case, &events, "WorkflowExecutionStarted");
        assert_envelope(row.case, event, &arn);

        let detail = &event["detail"];
        assert_eq!(
            detail["eventId"].as_i64(),
            Some(1),
            "case {:?}: the start is the run's first history event, got {detail}",
            row.case
        );
        let info = &detail["workflowExecutionDetail"]["executionInfo"];
        assert_eq!(
            info["execution"],
            json!({ "workflowId": row.workflow_id, "runId": run_id }),
            "case {:?}: the change names the execution the start minted, got {detail}",
            row.case
        );
        assert_eq!(
            info["workflowType"],
            json!({ "name": row.workflow_type.0, "version": row.workflow_type.1 }),
            "case {:?}: the change names the type that was started, got {detail}",
            row.case
        );
        assert_eq!(
            info["executionStatus"].as_str(),
            Some("OPEN"),
            "case {:?}: a started run is OPEN, got {detail}",
            row.case
        );
        assert!(
            info.get("closeStatus").is_none() && info.get("closeTimestamp").is_none(),
            "case {:?}: an OPEN run has neither closeStatus nor closeTimestamp, got {detail}",
            row.case
        );
        assert_eq!(
            info["cancelRequested"].as_bool(),
            Some(false),
            "case {:?}: nothing has asked this run to cancel, got {detail}",
            row.case
        );
        match &row.tags {
            Some(tags) => assert_eq!(
                info["tagList"],
                json!(tags),
                "case {:?}: the change carries the run's tags, got {detail}",
                row.case
            ),
            None => assert!(
                info.get("tagList").is_none(),
                "case {:?}: a run with no tags carries no tagList, got {detail}",
                row.case
            ),
        }

        // The published record is the one a read of the same run reports, not a second copy
        // of it.
        let described = described_info(&router, row.case, row.domain, row.workflow_id, &run_id).await;
        assert_eq!(
            info["execution"], described["execution"],
            "case {:?}: the published execution must be the one Describe reports, got {info} \
             and {described}",
            row.case
        );
        assert_eq!(
            info["executionStatus"], described["executionStatus"],
            "case {:?}: the published status must be the one Describe reports, got {info} and \
             {described}",
            row.case
        );
    }
}

/// One row of the close table: how the run is closed, and what the change must report.
struct CloseRow {
    case: &'static str,
    workflow_id: &'static str,
    /// The decision that closes the run, or `None` where the close is a terminate.
    decision: Option<fn() -> Value>,
    /// The `eventType` the close records.
    event_type: &'static str,
    /// The `closeStatus` the close leaves.
    close_status: &'static str,
}

#[tokio::test]
async fn every_way_a_run_closes_is_published_with_the_close_status_it_left() {
    // The rows span the ways a run's status moves to CLOSED by a call: an operator's
    // terminate and each of the decider's own closing decisions.
    let rows = [
        CloseRow {
            case: "an operator's terminate",
            workflow_id: "closed-by-terminate",
            decision: None,
            event_type: "WorkflowExecutionTerminated",
            close_status: "TERMINATED",
        },
        CloseRow {
            case: "a decider's complete",
            workflow_id: "closed-by-complete",
            decision: Some(|| {
                json!({
                    "decisionType": "CompleteWorkflowExecution",
                    "completeWorkflowExecutionDecisionAttributes": { "result": "done" },
                })
            }),
            event_type: "WorkflowExecutionCompleted",
            close_status: "COMPLETED",
        },
        CloseRow {
            case: "a decider's fail",
            workflow_id: "closed-by-fail",
            decision: Some(|| {
                json!({
                    "decisionType": "FailWorkflowExecution",
                    "failWorkflowExecutionDecisionAttributes": { "reason": "no stock" },
                })
            }),
            event_type: "WorkflowExecutionFailed",
            close_status: "FAILED",
        },
        CloseRow {
            case: "a decider's cancel",
            workflow_id: "closed-by-cancel",
            decision: Some(|| {
                json!({
                    "decisionType": "CancelWorkflowExecution",
                    "cancelWorkflowExecutionDecisionAttributes": { "details": "asked for" },
                })
            }),
            event_type: "WorkflowExecutionCanceled",
            close_status: "CANCELED",
        },
    ];

    let router = emulator();
    let url = watched_queue(&router, "setup", "swf-closes", every_state_change()).await;
    let domain = "close-events-domain";
    let workflow_type = ("order", "1.0");
    seeded(&router, "setup", domain, workflow_type).await;
    let arn = domain_arn(&router, "setup", domain).await;
    let mut spare: Vec<Value> = Vec::new();

    for row in &rows {
        let run_id = start_run(
            &router,
            row.case,
            domain,
            row.workflow_id,
            workflow_type,
            json!({}),
        )
        .await;
        match row.decision {
            Some(decision) => {
                let task = swf_ok(
                    &router,
                    row.case,
                    "PollForDecisionTask",
                    json!({ "domain": domain, "taskList": { "name": TASK_LIST } }),
                )
                .await;
                let token = task["taskToken"].as_str().unwrap_or_else(|| {
                    panic!("case {:?}: a decision task must be waiting, got {task}", row.case)
                });
                swf_ok(
                    &router,
                    row.case,
                    "RespondDecisionTaskCompleted",
                    json!({ "taskToken": token, "decisions": [decision()] }),
                )
                .await;
            }
            None => {
                swf_ok(
                    &router,
                    row.case,
                    "TerminateWorkflowExecution",
                    json!({ "domain": domain, "workflowId": row.workflow_id }),
                )
                .await;
            }
        }

        // Two state changes for this run: the start that opened it and the close that ended
        // it.
        let events = delivered_for(&router, row.case, &url, &run_id, 2, &mut spare).await;
        only_change(row.case, &events, "WorkflowExecutionStarted");
        let event = only_change(row.case, &events, row.event_type);
        assert_envelope(row.case, event, &arn);

        let detail = &event["detail"];
        let info = &detail["workflowExecutionDetail"]["executionInfo"];
        assert_eq!(
            info["executionStatus"].as_str(),
            Some("CLOSED"),
            "case {:?}: a closed run is CLOSED, got {detail}",
            row.case
        );
        assert_eq!(
            info["closeStatus"].as_str(),
            Some(row.close_status),
            "case {:?}: the change reports how the run ended, got {detail}",
            row.case
        );
        assert!(
            info["closeTimestamp"].is_number(),
            "case {:?}: a closed run carries the instant it closed, got {detail}",
            row.case
        );
        assert_eq!(
            info["execution"]["runId"].as_str(),
            Some(run_id.as_str()),
            "case {:?}: the change names the run that closed, got {detail}",
            row.case
        );

        // The change is identified by the history event that made it, so a consumer can line
        // the event up with the run's own log.
        let history = swf_ok(
            &router,
            row.case,
            "GetWorkflowExecutionHistory",
            json!({
                "domain": domain,
                "execution": { "workflowId": row.workflow_id, "runId": &run_id },
            }),
        )
        .await;
        let closing = history["events"]
            .as_array()
            .unwrap_or_else(|| panic!("case {:?}: the history is a list, got {history}", row.case))
            .iter()
            .find(|event| event["eventType"].as_str() == Some(row.event_type))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the run's history holds its {} event, got {history}",
                    row.case, row.event_type
                )
            });
        assert_eq!(
            detail["eventId"].as_i64(),
            closing["eventId"].as_i64(),
            "case {:?}: the change names the history event that made it, got {detail} and \
             {closing}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_child_run_a_decision_started_is_published_naming_its_parent() {
    let case = "a child run started by a decision";
    let router = emulator();
    let url = watched_queue(&router, case, "swf-children", every_state_change()).await;
    let domain = "child-events-domain";
    let workflow_type = ("order", "1.0");
    seeded(&router, case, domain, workflow_type).await;
    let arn = domain_arn(&router, case, domain).await;

    let parent_run = start_run(&router, case, domain, "parent-1", workflow_type, json!({})).await;
    let task = swf_ok(
        &router,
        case,
        "PollForDecisionTask",
        json!({ "domain": domain, "taskList": { "name": TASK_LIST } }),
    )
    .await;
    let token = task["taskToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a decision task must be waiting, got {task}"));
    swf_ok(
        &router,
        case,
        "RespondDecisionTaskCompleted",
        json!({
            "taskToken": token,
            "decisions": [{
                "decisionType": "StartChildWorkflowExecution",
                "startChildWorkflowExecutionDecisionAttributes": {
                    "workflowId": "child-1",
                    "workflowType": { "name": workflow_type.0, "version": workflow_type.1 },
                },
            }],
        }),
    )
    .await;

    // The child's own run id comes from the parent's history, which is where the service
    // records the run it started.
    let history = swf_ok(
        &router,
        case,
        "GetWorkflowExecutionHistory",
        json!({
            "domain": domain,
            "execution": { "workflowId": "parent-1", "runId": &parent_run },
        }),
    )
    .await;
    let child_run = history["events"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find_map(|event| {
            event["childWorkflowExecutionStartedEventAttributes"]["workflowExecution"]["runId"]
                .as_str()
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: the parent's history names the child run, got {history}")
        })
        .to_string();

    let mut spare: Vec<Value> = Vec::new();
    let events = delivered_for(&router, case, &url, &child_run, 1, &mut spare).await;
    let event = only_change(case, &events, "WorkflowExecutionStarted");
    assert_envelope(case, event, &arn);
    let info = &event["detail"]["workflowExecutionDetail"]["executionInfo"];
    assert_eq!(
        info["execution"],
        json!({ "workflowId": "child-1", "runId": child_run }),
        "case {case:?}: the change names the child run that was opened, got {event}"
    );
    assert_eq!(
        info["parent"],
        json!({ "workflowId": "parent-1", "runId": parent_run }),
        "case {case:?}: the change names the run that started the child, got {event}"
    );
}

#[tokio::test]
async fn the_timeout_the_clock_owes_a_run_is_published_when_it_is_materialised() {
    let case = "a run the clock timed out";
    let router = emulator();
    let url = watched_queue(&router, case, "swf-timeouts", every_state_change()).await;
    let domain = "timeout-events-domain";
    let workflow_type = ("order", "1.0");
    swf_ok(
        &router,
        case,
        "RegisterDomain",
        json!({ "name": domain, "workflowExecutionRetentionPeriodInDays": "7" }),
    )
    .await;
    swf_ok(
        &router,
        case,
        "RegisterWorkflowType",
        json!({
            "domain": domain,
            "name": workflow_type.0,
            "version": workflow_type.1,
            "defaultTaskList": { "name": TASK_LIST },
            "defaultChildPolicy": "TERMINATE",
            // The shortest budget a run can be given, so the close this test waits for falls
            // due at once rather than on this service's long default.
            "defaultExecutionStartToCloseTimeout": "1",
            "defaultTaskStartToCloseTimeout": TASK_TIMEOUT,
        }),
    )
    .await;
    let arn = domain_arn(&router, case, domain).await;
    let run_id = start_run(&router, case, domain, "abandoned-1", workflow_type, json!({})).await;

    // Nobody polls or answers this run: its start-to-close budget runs out on its own, and
    // the read below is what materialises — and so announces — the close the clock owed it.
    let deadline = Instant::now() + DELIVERY_BUDGET;
    let mut spare: Vec<Value> = Vec::new();
    let mut mine: Vec<Value> = Vec::new();
    loop {
        described_info(&router, case, domain, "abandoned-1", &run_id).await;
        let held: Vec<Value> = std::mem::take(&mut spare);
        for event in held.into_iter().chain(drain(&router, case, &url).await) {
            if event_run_id(&event) == Some(run_id.as_str()) {
                mine.push(event);
            } else {
                spare.push(event);
            }
        }
        if mine
            .iter()
            .any(|event| event["detail"]["eventType"].as_str() == Some("WorkflowExecutionTimedOut"))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the timeout of the run {run_id:?} must be published, got {mine:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }

    let event = only_change(case, &mine, "WorkflowExecutionTimedOut");
    assert_envelope(case, event, &arn);
    let info = &event["detail"]["workflowExecutionDetail"]["executionInfo"];
    assert_eq!(
        info["executionStatus"].as_str(),
        Some("CLOSED"),
        "case {case:?}: a timed-out run is CLOSED, got {event}"
    );
    assert_eq!(
        info["closeStatus"].as_str(),
        Some("TIMED_OUT"),
        "case {case:?}: the change reports the timeout the clock made due, got {event}"
    );
}

#[tokio::test]
async fn a_rule_selecting_one_workflow_type_receives_only_that_type_s_changes() {
    let case = "a rule on one workflow type";
    let router = emulator();
    let domain = "pattern-events-domain";
    let selected = ("order", "1.0");
    let other = ("shipment", "2.1");
    // The pattern the recorded client wrote: the source, the detail-type and the workflow
    // type the rule cares about, matched inside the event's own detail.
    let url = watched_queue(
        &router,
        case,
        "swf-order-starts",
        json!({
            "source": [EVENT_SOURCE],
            "detail-type": [DETAIL_TYPE],
            "detail": {
                "workflowExecutionDetail": {
                    "executionInfo": { "workflowType": { "name": [selected.0] } },
                },
            },
        }),
    )
    .await;
    seeded(&router, case, domain, selected).await;
    seeded(&router, case, domain, other).await;

    let selected_run = start_run(&router, case, domain, "order-9", selected, json!({})).await;
    let other_run = start_run(&router, case, domain, "shipment-9", other, json!({})).await;

    let mut spare: Vec<Value> = Vec::new();
    let events = delivered_for(&router, case, &url, &selected_run, 1, &mut spare).await;
    only_change(case, &events, "WorkflowExecutionStarted");
    assert!(
        spare.iter().all(|event| event_run_id(event) != Some(other_run.as_str())),
        "case {case:?}: the rule selects only the type its pattern names, got {spare:?}"
    );
}

#[tokio::test]
async fn a_start_the_service_refused_publishes_nothing() {
    let case = "a start of a domain that was never registered";
    let router = emulator();
    let url = watched_queue(&router, case, "swf-refusals", every_state_change()).await;

    let (status, payload) = swf_call(
        &router,
        "StartWorkflowExecution",
        json!({
            "domain": "no-such-domain",
            "workflowId": "order-1",
            "workflowType": { "name": "order", "version": "1.0" },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a start naming no stored domain is refused, got {status} with {payload}"
    );

    // A refused start opened no run, so there is no state change to announce. The queue is
    // drained after a run that WAS started reaches it, so this is a verdict on an emulator
    // that has published everything it was going to.
    let domain = "refusal-events-domain";
    let workflow_type = ("order", "1.0");
    seeded(&router, case, domain, workflow_type).await;
    let run_id = start_run(&router, case, domain, "order-1", workflow_type, json!({})).await;
    let mut spare: Vec<Value> = Vec::new();
    let events = delivered_for(&router, case, &url, &run_id, 1, &mut spare).await;
    only_change(case, &events, "WorkflowExecutionStarted");
    assert!(
        spare.is_empty(),
        "case {case:?}: nothing but the started run's own change is published, got {spare:?}"
    );
}
