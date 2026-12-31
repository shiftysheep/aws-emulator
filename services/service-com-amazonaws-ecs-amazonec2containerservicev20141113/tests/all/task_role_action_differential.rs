// SPDX-License-Identifier: CC0-1.0

//! The PERMISSION DIFFERENTIAL a task role decides: a role withholding ONE action has exactly
//! that call refused while every other call its program makes still lands.
//!
//! RULE under test: **a container's AWS calls are signed as the task role, so each call is
//! judged on the policies in force on THAT role at launch: an action the role grants is carried
//! out by the service that owns it and is readable there afterwards, and an action it withholds
//! is refused — that call alone, leaving the program's other calls, and the task's own run,
//! exactly as they would have been.** The two halves are read where they land: the trace through
//! AWS X-Ray's own `GetTraceSummaries`, and the counter through Amazon CloudWatch's own
//! `GetMetricStatistics`; the program reports which of its two calls succeeded in the exit status
//! of its container, which `DescribeTasks` answers with.
//!
//! This is the rule a retired router suite drove
//! (`core/router/tests/all/ecs_container_publishes_its_telemetry.rs`), re-driven here, in the
//! crate that owns the task role and the launch, with AWS X-Ray mounted beside Amazon ECS, IAM,
//! AWS STS and Amazon CloudWatch on one engine exactly as `core/router/src/lib.rs` mounts them.
//! `tests/all/container_published_telemetry.rs` owns the publication itself; what this suite adds
//! is the DIFFERENTIAL, over the rows that withhold each of the two actions in turn.
//!
//! Nothing reaches into a state struct: the cluster and its capacity, the revisions and the
//! launches go through the Amazon ECS front door, the roles and their policies through IAM's own
//! `CreateRole`/`PutRolePolicy`, and every value asserted is read back through `DescribeTasks`,
//! X-Ray's `GetTraceSummaries` and CloudWatch's `GetMetricStatistics`. Every wait polls for its
//! CONDITION until a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{cluster_with_capacity, iam, list, ok, string, ACCOUNT, SIGNED_REGION};

/// The cluster every launch below runs in, and the one container of every revision.
const CLUSTER: &str = "roledifferential";
const CONTAINER: &str = "publisher";

/// The image every container starts from: the official AWS CLI image, whose own entry point is
/// that program, so each revision states the shell its program needs.
const IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";

/// The execution role every revision names, and the service principal Amazon ECS assumes a
/// task's roles as.
const EXECUTION_ROLE: &str = "differentialExecutionRole";
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The two actions the program's two calls need.
const TRACE_ACTION: &str = "xray:PutTraceSegments";
const METRIC_ACTION: &str = "cloudwatch:PutMetricData";

/// The metric the program publishes.
const METRIC: &str = "Writes";

/// How often a poll re-reads the emulator, and how long it keeps looking: generous, so a run
/// that never settles fails the case instead of hanging it. Nothing here asserts on elapsed time.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const POLL_BUDGET: Duration = Duration::from_secs(120);

/// The period a metric read aggregates into and the span it reads around the publish.
const PERIOD_SECS: i64 = 60;
const WINDOW_SECS: i64 = 300;

/// One row: which of the two actions the task role grants, the trace the program submits, and
/// what the row therefore expects.
struct Row {
    case: &'static str,
    family: &'static str,
    role: &'static str,
    /// The actions the role's one inline policy allows.
    granted: &'static [&'static str],
    /// The tail of the trace this row's program submits, so each row's X-Ray read is about its
    /// own task. The head is the instant the trace was made, as a trace id carries it.
    trace_suffix: &'static str,
    /// The namespace it publishes into, for the same reason.
    namespace: &'static str,
    /// The exit status the program composes: the first digit is whether the trace call
    /// succeeded, the second whether the metric call did.
    exit_code: i64,
    /// Whether X-Ray holds the trace afterwards, and whether CloudWatch holds the observation.
    trace_stored: bool,
    metric_stored: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a role granting both actions",
        family: "differentialboth",
        role: "differentialBothRole",
        granted: &[TRACE_ACTION, METRIC_ACTION],
        trace_suffix: "abcdef012345678912345678",
        namespace: "flint/both",
        exit_code: 11,
        trace_stored: true,
        metric_stored: true,
    },
    Row {
        case: "a role withholding the trace action",
        family: "differentialnotrace",
        role: "differentialNoTraceRole",
        granted: &[METRIC_ACTION],
        trace_suffix: "abcdef012345678912345679",
        namespace: "flint/notrace",
        // The trace call is refused, so its digit is 0 and the metric call's is 1.
        exit_code: 1,
        trace_stored: false,
        metric_stored: true,
    },
    Row {
        case: "a role withholding the metric action",
        family: "differentialnometric",
        role: "differentialNoMetricRole",
        granted: &[TRACE_ACTION],
        trace_suffix: "abcdef012345678912345680",
        namespace: "flint/nometric",
        exit_code: 10,
        trace_stored: true,
        metric_stored: false,
    },
];

/// The emulator the rows are driven through: Amazon ECS with the services that own what its
/// containers' calls reach.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_xray_awsxray::EmulatedService::new(
        engine,
    ));
    router
}

/// Create one role through IAM's OWN API, trusting Amazon ECS to assume it, with `actions` as its
/// one inline policy; answer its ARN.
async fn create_role(router: &MultiServiceRouter, name: &str, actions: &[&str], case: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": ECS_TASKS_PRINCIPAL },
            "Action": ASSUME_ROLE,
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", "inline".to_string()),
            ("PolicyDocument", document),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// The program a row's container runs: it submits its trace and publishes its counter, and ends
/// with a status whose first digit is whether the first call succeeded and whose second is
/// whether the second did — so the differential is readable off the container itself.
fn program(row: &Row, now: i64) -> String {
    let segment = json!({
        "id": "53995c3f42cd8ad8",
        "name": CONTAINER,
        "trace_id": trace_id(row, now),
        "start_time": now as f64,
        "end_time": now as f64 + 1.0,
    })
    .to_string();
    format!(
        "if aws xray put-trace-segments --trace-segment-documents '{segment}'; \
         then X=1; else X=0; fi; \
         if aws cloudwatch put-metric-data --namespace {namespace} --metric-name {METRIC} \
         --value 1 --unit Count; then C=1; else C=0; fi; \
         exit $X$C",
        namespace = row.namespace,
    )
}

/// The trace a row submits: an X-Ray trace id is the instant it was made followed by that
/// trace's own tail (`1-<epoch seconds in hex>-<24 hex digits>`).
fn trace_id(row: &Row, now: i64) -> String {
    format!("1-{now:08x}-{}", row.trace_suffix)
}

/// The instant this run's traces and observations are made at, read once so the window every
/// read asks about covers them.
fn epoch_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is past the epoch")
        .as_secs() as i64
}

/// Register one revision of `row`'s family whose single essential container runs that program.
async fn register(
    router: &MultiServiceRouter,
    row: &Row,
    execution_role: &str,
    task_role: &str,
    now: i64,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": row.family,
            "executionRoleArn": execution_role,
            "taskRoleArn": task_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 128,
                "essential": true,
                "entryPoint": ["sh", "-c"],
                "command": [program(row, now)],
            }],
        }),
        row.case,
    )
    .await;
}

/// Read one task again until its `lastStatus` is `STOPPED`, and answer it.
async fn stopped_task(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let body = ok(
            router,
            "DescribeTasks",
            json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
            case,
        )
        .await;
        let tasks = list(&body, "tasks", case);
        if let Some(task) = tasks.first() {
            if task["lastStatus"] == json!("STOPPED") {
                return task.clone();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the task to stop, got {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One X-Ray call over its own REST front door, which must succeed.
async fn xray(router: &MultiServiceRouter, path: &str, body: Value, case: &str) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", format!("xray.{SIGNED_REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /xray/aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected X-Ray {path} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// Whether AWS X-Ray holds the trace `trace_id`, read through its own `GetTraceSummaries` over a
/// window generous enough that the read is never a race with the clock.
async fn xray_holds(router: &MultiServiceRouter, trace_id: &str, case: &str) -> bool {
    let now = epoch_now();
    let answered = xray(
        router,
        "/TraceSummaries",
        json!({ "StartTime": now - WINDOW_SECS, "EndTime": now + PERIOD_SECS }),
        case,
    )
    .await;
    answered["TraceSummaries"]
        .as_array()
        .is_some_and(|summaries| {
            summaries
                .iter()
                .any(|summary| summary["Id"] == json!(trace_id))
        })
}

/// One CloudWatch call over its own front door, which must succeed.
async fn cloudwatch(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("monitoring.{SIGNED_REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("GraniteServiceVersion20100801.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /monitoring/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected CloudWatch {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// How many observations Amazon CloudWatch holds for a row's namespace.
async fn metric_datapoints(router: &MultiServiceRouter, namespace: &str, case: &str) -> usize {
    let now = epoch_now();
    let answered = cloudwatch(
        router,
        "GetMetricStatistics",
        json!({
            "Namespace": namespace,
            "MetricName": METRIC,
            "StartTime": now - WINDOW_SECS,
            "EndTime": now + PERIOD_SECS,
            "Period": PERIOD_SECS,
            "Statistics": ["Sum"],
        }),
        case,
    )
    .await;
    answered["Datapoints"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

#[tokio::test]
async fn a_task_role_withholding_one_action_has_exactly_that_call_refused() {
    let case = "the task-role permission differential";
    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, case).await;
    let execution_role = create_role(
        &router,
        EXECUTION_ROLE,
        &["ecr:GetAuthorizationToken", "logs:CreateLogStream"],
        case,
    )
    .await;

    let now = epoch_now();
    for row in ROWS {
        let task_role = create_role(&router, row.role, row.granted, row.case).await;
        register(&router, row, &execution_role, &task_role, now).await;
        let launched = ok(
            &router,
            "RunTask",
            json!({ "cluster": CLUSTER, "taskDefinition": row.family, "launchType": "EC2" }),
            row.case,
        )
        .await;
        let tasks = list(&launched, "tasks", row.case);
        let task_arn = string(
            tasks
                .first()
                .unwrap_or_else(|| panic!("case {:?}: expected a task back, got {launched}", row.case)),
            "taskArn",
            row.case,
        );

        // The status the program composed says which of its two calls the role let through.
        let stopped = stopped_task(&router, &task_arn, row.case).await;
        let containers = list(&stopped, "containers", row.case);
        let exit_code = containers
            .first()
            .and_then(|container| container["exitCode"].as_i64());
        assert_eq!(
            exit_code,
            Some(row.exit_code),
            "case {:?}: expected the container to end with {} (trace digit then metric digit), \
             got {stopped}",
            row.case,
            row.exit_code
        );

        // And each service that OWNS one of those calls holds exactly what the role allowed.
        assert_eq!(
            xray_holds(&router, &trace_id(row, now), row.case).await,
            row.trace_stored,
            "case {:?}: expected X-Ray to hold the trace: {}",
            row.case,
            row.trace_stored
        );
        let datapoints = metric_datapoints(&router, row.namespace, row.case).await;
        assert_eq!(
            datapoints > 0,
            row.metric_stored,
            "case {:?}: expected CloudWatch to hold the observation: {}, got {datapoints} \
             datapoint(s)",
            row.case,
            row.metric_stored
        );
    }
}
