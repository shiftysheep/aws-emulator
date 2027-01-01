// SPDX-License-Identifier: CC0-1.0

//! Which PERIOD window each reading of a flag-driven publisher's series lands in, once the flag
//! that decides the readings is rewritten mid-run.
//!
//! RULE: a `GetMetricStatistics` datapoint aggregates exactly the observations whose OWN time
//! stamps fall inside its `Period`-long window — "CloudWatch aggregates data points based on the
//! length of the period that you specify […] CloudWatch aggregates all data points with time
//! stamps that fall within each one-hour period" (`GetMetricStatistics`), and the stamp an
//! observation is folded under is the one its publish carried ("the time the metric data was
//! received", `MetricDatum$Timestamp`). So when the setting a workload reads per frame is
//! rewritten, the series it publishes splits on the frame that first read the new setting:
//!
//! * every window that OPENS at or after that frame holds post-rewrite frames alone, whichever
//!   period the reader laid it at, so its `Average` stands in the band the new setting implies;
//! * every window that CLOSES at or before it holds pre-rewrite frames alone, so its `Average`
//!   stands in the band the old setting implies;
//! * only the one window the rewrite falls INSIDE holds both — which is what it means for a
//!   datapoint to be keyed by the observations' own stamps rather than by when the read was made
//!   (the sibling suite [`crate::firing_alarm_minute_drilldown`] holds every window of the minute
//!   grid against the seconds it folded, that one included).
//!
//! Why it matters: the standard latency drill-down reads the series behind a breaching alarm at a
//! period of the reader's own choosing and keeps the newest datapoint to attribute the breach. If
//! a window that lies wholly after the change still folded readings from before it, that newest
//! datapoint would read as an average of the two regimes — under the threshold the alarm fired on
//! — and the breach could never be pinned on the dependency that caused it.
//!
//! The rows span what the rule generalises over: the PERIOD the windows are laid at (every
//! sub-minute value the model admits for a high-resolution series — "if the `StorageResolution`
//! field in the metric is 1, […] valid values are 1, 5, 10, 20, 30" — and the minute above them),
//! which SIDE of the change the window lies on (wholly after it, which every grid here holds, and
//! wholly before it, which the grids no wider than the span of frames published before the change
//! are held to hold), and WHICH series is read (the dependency's own, in its own namespace; the
//! end-to-end reading composed from it; and an internal component the change does not touch, which
//! stays in its own band throughout).
//!
//! Nothing here reaches into a state struct: the cluster, the revision and the launch go through
//! the ECS front door, the roles through IAM's own `CreateRole`/`PutRolePolicy`, the flag through
//! Systems Manager's own `PutParameter`, and every reading asserted is read back through
//! CloudWatch's own `GetMetricStatistics`. Every wait polls for its CONDITION until a generous
//! deadline passes, and nothing asserts how long anything took.
//!
//! Member and doc sources:
//! `smithy_query(query="operation",operation="GetMetricStatistics,PutMetricData")` for the read of
//! a window and the publish that fills it, and
//! `smithy_query(query="shape",shape="Datapoint,MetricDatum")` for `Average`/`SampleCount` and for
//! `Timestamp`/`StorageResolution`.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{cluster_with_capacity, iam, list, ok, string, ACCOUNT, SIGNED_REGION};

/// The cluster the publisher of THIS suite runs in, and the family its revision is registered
/// under. The sibling suite drives its own stack, over an engine of its own, under names of its
/// own.
const CLUSTER: &str = "flipwindows";
const FAMILY: &str = "flipwindows";

/// Where this suite's container delivers its own output.
const LOG_GROUP: &str = "/emulator/ecs/flipwindows";

/// The two settings this suite's workload reads per frame.
const LATENCY_FLAG: &str = "/flipwindows/prod/quartz-latency-mode";
const PUBLISH_FLAG: &str = "/flipwindows/prod/publish-dependency-metrics";

/// The container of the publisher's revision, and the prefix its log streams are named under.
const CONTAINER: &str = "publisher";
const STREAM_PREFIX: &str = "HLSProcess/container";

/// The image the container starts from: the official AWS CLI image, which is what a workload whose
/// program is a sequence of `aws` commands is built on.
const IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";

/// The task execution role the revision names and the task role whose session the program's calls
/// are signed with.
const EXECUTION_ROLE: &str = "flagDrivenPublisherExecutionRole";
const TASK_ROLE: &str = "flagDrivenPublisherTaskRole";

/// The service principal Amazon ECS assumes a task's roles as, and the action it performs to do it.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The two values the latency-mode flag takes.
const HEALTHY_MODE: &str = "healthy";
pub(crate) const DEGRADED_MODE: &str = "degraded";

/// Where the frame's components are published, and where the dependency's own share of it is: a
/// workload reports what it is answerable for and what it waited on in namespaces of their own.
pub(crate) const NAMESPACE: &str = "FlipWindows/Flint";
pub(crate) const DEPENDENCY_NAMESPACE: &str = "FlipWindows/Flint/Dependencies";

/// The metric every component of the frame is published under, and the dependency's own metric.
pub(crate) const METRIC: &str = "Time";
pub(crate) const DEPENDENCY_METRIC: &str = "APILatency";

/// The dimensions a reading carries: the camera the frame came from and the component it was
/// measured on, and — on the dependency's series — the service and the call that was waited on.
const CAMERA_DIMENSION: &str = "Camera_name";
const CAMERA_ALL: &str = "ALL";
const OPERATION_DIMENSION: &str = "Operation";
const DEPENDENCY_SERVICE_DIMENSION: &str = "Service";
const DEPENDENCY_SERVICE: &str = "Quartz";
const DEPENDENCY_OPERATION: &str = "ReportPerson";

/// The components one frame is published under: the end-to-end lag, the internal pipeline the
/// workload itself is answerable for and the three parts that pipeline sums.
pub(crate) const END_TO_END: &str = "FrameQuartzLag";
const INTERNAL_PIPELINE: &str = "InternalPipelineTime";
const PROCESS_FRAME: &str = "ProcessFrame";
const MOTION_DETECTION: &str = "MotionDetection";
const HLS_START_LAG: &str = "HLSStartLag";

/// The unit every reading of a latency series carries.
const UNIT: &str = "Milliseconds";

/// The bands the frame's dependency wait is drawn from in each mode, in milliseconds: the degraded
/// band stands above the threshold an alarm over the series is declared with and the healthy one
/// well under it.
const DEGRADED_FLOOR: i64 = 18_000;
const DEGRADED_WIDTH: i64 = 2_000;
const HEALTHY_FLOOR: i64 = 2_000;
const HEALTHY_WIDTH: i64 = 2_500;

/// The bands the three parts of the internal pipeline are drawn from, which stay far under the
/// threshold in either mode: the workload itself is never the breach.
const PROCESS_FLOOR: i64 = 200;
const PROCESS_WIDTH: i64 = 300;
const MOTION_FLOOR: i64 = 300;
const MOTION_WIDTH: i64 = 400;
const HLS_FLOOR: i64 = 400;
const HLS_WIDTH: i64 = 500;

/// The narrowest and widest the internal pipeline can come out: the sums of the three bands' floors
/// and of their ceilings.
pub(crate) const INTERNAL_FLOOR: f64 = (PROCESS_FLOOR + MOTION_FLOOR + HLS_FLOOR) as f64;
pub(crate) const INTERNAL_CEILING: f64 =
    (PROCESS_FLOOR + PROCESS_WIDTH + MOTION_FLOOR + MOTION_WIDTH + HLS_FLOOR + HLS_WIDTH) as f64;

/// The band a DEGRADED frame's dependency wait falls in, and the band a HEALTHY one's does.
pub(crate) const DEGRADED_BAND: (f64, f64) =
    (DEGRADED_FLOOR as f64, (DEGRADED_FLOOR + DEGRADED_WIDTH) as f64);
pub(crate) const HEALTHY_BAND: (f64, f64) =
    (HEALTHY_FLOOR as f64, (HEALTHY_FLOOR + HEALTHY_WIDTH) as f64);

/// The threshold a latency alarm over the end-to-end series is declared with, which the degraded
/// band stands above and the healthy band under — the number the drill-down compares a window's
/// `Average` to.
const THRESHOLD: f64 = 15_000.0;

/// How long the workload waits between frames, in seconds.
const FRAME_INTERVAL_SECS: i64 = 1;

/// The periods the windows are laid at: every sub-minute value a high-resolution series may be read
/// at ("if the `StorageResolution` field in the metric is 1, […] valid values are 1, 5, 10, 20,
/// 30", `GetMetricStatisticsInput$Period`) and the minute above them, which is the granularity a
/// latency drill-down asks for.
const PERIODS_SECS: [i64; 6] = [1, 5, 10, 20, 30, 60];

/// The widest of those periods, which decides how long the run has to carry on past the rewrite
/// before every grid holds a window that opens after it.
const WIDEST_PERIOD_SECS: i64 = 60;

/// How many whole seconds past the rewrite the run carries on for: a window of the widest grid
/// opens at most that period after the rewrite, and the seconds on top only give that window more
/// than one frame to fold.
const CARRY_ON_SECS: i64 = WIDEST_PERIOD_SECS + 2;

/// How often a poll looks again, and how long it keeps looking. The deadline is only here so a
/// reading that never arrives fails the test instead of hanging it.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(200);
pub(crate) const POLL_BUDGET: Duration = Duration::from_secs(180);

/// How many frames the workload has to have published before the flag is rewritten, so the windows
/// before the rewrite are windows of a series that was really being published into. At one frame a
/// second that is also how many SECONDS of frames stand before the rewrite.
const FRAMES_BEFORE_THE_REWRITE: usize = 12;

/// The widest grid whose windows are guaranteed to have one lying WHOLLY before the rewrite: a span
/// of [`FRAMES_BEFORE_THE_REWRITE`] seconds of frames covers a whole window of any grid no wider
/// than half of it, wherever that grid's boundaries fall. A wider grid is read the same way — a
/// window of it that does lie wholly before the rewrite is held to the same band — but the run is
/// not stretched to guarantee one.
const GUARANTEED_CLOSED_PERIOD_SECS: i64 = (FRAMES_BEFORE_THE_REWRITE as i64) / 2;

/// How far back a read asks, in seconds: wide enough to hold the whole run's frames.
const READ_SPAN_SECS: i64 = 900;

/// The emulator these suites drive: Amazon ECS, the identity services that hold the task role and
/// mint the session its calls are signed with, Systems Manager for the two flags, CloudWatch for
/// the series and CloudWatch Logs for the container's own output — all over ONE shared engine.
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
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// One `x-amz-json-1.1` call to the service `signing_name` claims under `prefix`, which must
/// succeed.
async fn json_ok(
    router: &MultiServiceRouter,
    signing_name: &str,
    prefix: &str,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "host",
            format!("{signing_name}.{SIGNED_REGION}.amazonaws.com"),
        )
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{prefix}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /{signing_name}/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected {signing_name} {operation} to answer 200, got {status} with \
         {parsed}"
    );
    parsed
}

/// One `x-amz-json-1.0` CloudWatch call, which must succeed.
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

/// Create one role through IAM's own API, with a trust policy that lets Amazon ECS assume it and
/// `actions` as its one inline policy, and answer its ARN.
async fn create_role(
    router: &MultiServiceRouter,
    name: &str,
    actions: &[&str],
    case: &str,
) -> String {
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

/// One publish of the frame's component `component`, reading the value out of the shell variable
/// `held` and stamping it with the frame's own instant.
fn publish_component(component: &str, held: &str) -> String {
    format!(
        "aws cloudwatch put-metric-data --namespace {NAMESPACE} --metric-name {METRIC} \
         --dimensions {CAMERA_DIMENSION}={CAMERA_ALL} {OPERATION_DIMENSION}={component} \
         --value ${held} --unit {UNIT} --timestamp $TS --storage-resolution 1 --no-cli-pager; "
    )
}

/// The program the container runs: each pass reads BOTH flags, draws the frame's dependency wait
/// from the band the latency flag implies and its own three parts from theirs, sums them, and
/// publishes every component of the frame under ONE time stamp — the shape of a frame publisher's
/// loop. Nothing in it ends the loop: it is a workload.
fn program(latency_flag: &str, publish_flag: &str) -> String {
    let mut text = String::from("while true; do ");
    text.push_str(&format!(
        "MODE=$(aws ssm get-parameter --name {latency_flag} --query Parameter.Value --output text \
         --no-cli-pager); "
    ));
    text.push_str(&format!(
        "PUBDEP=$(aws ssm get-parameter --name {publish_flag} --query Parameter.Value \
         --output text --no-cli-pager); "
    ));
    text.push_str(&format!(
        "if [ \"$MODE\" = {DEGRADED_MODE} ]; \
         then DEP=$(({DEGRADED_FLOOR} + RANDOM % {DEGRADED_WIDTH})); \
         else DEP=$(({HEALTHY_FLOOR} + RANDOM % {HEALTHY_WIDTH})); fi; "
    ));
    text.push_str(&format!(
        "PROCESS=$(({PROCESS_FLOOR} + RANDOM % {PROCESS_WIDTH})); "
    ));
    text.push_str(&format!(
        "MOTION=$(({MOTION_FLOOR} + RANDOM % {MOTION_WIDTH})); "
    ));
    text.push_str(&format!("HLS=$(({HLS_FLOOR} + RANDOM % {HLS_WIDTH})); "));
    text.push_str("INTERNAL=$((PROCESS + MOTION + HLS)); ");
    text.push_str("FRAME=$((INTERNAL + DEP)); ");
    text.push_str("TS=$(date -u +%s); ");
    text.push_str("echo \"MODE=$MODE PUBDEP=$PUBDEP DEP=$DEP FRAME=$FRAME TS=$TS\"; ");
    text.push_str(&publish_component(PROCESS_FRAME, "PROCESS"));
    text.push_str(&publish_component(MOTION_DETECTION, "MOTION"));
    text.push_str(&publish_component(HLS_START_LAG, "HLS"));
    text.push_str(&publish_component(INTERNAL_PIPELINE, "INTERNAL"));
    text.push_str(&publish_component(END_TO_END, "FRAME"));
    text.push_str(&format!(
        "if [ \"$PUBDEP\" = true ]; then \
         aws cloudwatch put-metric-data --namespace {DEPENDENCY_NAMESPACE} \
         --metric-name {DEPENDENCY_METRIC} \
         --dimensions {DEPENDENCY_SERVICE_DIMENSION}={DEPENDENCY_SERVICE} \
         {OPERATION_DIMENSION}={DEPENDENCY_OPERATION} --value $DEP --unit {UNIT} \
         --timestamp $TS --storage-resolution 1 --no-cli-pager; fi; "
    ));
    text.push_str(&format!("sleep {FRAME_INTERVAL_SECS}; done"));
    text
}

/// Stand the publisher's estate up and launch it, with the latency flag reading healthy: the log
/// group, both flags, the two roles, the revision whose container runs [`program`] and the task
/// that runs it. Answers the emulator the whole of it lives in.
///
/// Shared by the two suites of this concern, so each drives the SAME workload over an engine of its
/// own ([`emulator`]) rather than a copy of it.
pub(crate) async fn launch_the_publisher(
    cluster: &str,
    family: &str,
    log_group: &str,
    latency_flag: &str,
    publish_flag: &str,
    case: &str,
) -> MultiServiceRouter {
    let router = emulator();
    cluster_with_capacity(&router, cluster, case).await;
    json_ok(
        &router,
        "logs",
        "Logs_20140328",
        "CreateLogGroup",
        json!({ "logGroupName": log_group }),
        case,
    )
    .await;
    for (name, value) in [(latency_flag, HEALTHY_MODE), (publish_flag, "true")] {
        json_ok(
            &router,
            "ssm",
            "AmazonSSM",
            "PutParameter",
            json!({ "Name": name, "Value": value, "Type": "String" }),
            case,
        )
        .await;
    }
    let execution_role = create_role(
        &router,
        EXECUTION_ROLE,
        &["logs:CreateLogStream", "logs:PutLogEvents"],
        case,
    )
    .await;
    let task_role = create_role(
        &router,
        TASK_ROLE,
        &["cloudwatch:PutMetricData", "ssm:GetParameter"],
        case,
    )
    .await;
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "executionRoleArn": execution_role,
            "taskRoleArn": task_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 512,
                "essential": true,
                "entryPoint": ["sh", "-c"],
                "command": [program(latency_flag, publish_flag)],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": log_group,
                        "awslogs-region": SIGNED_REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
        case,
    )
    .await;
    let launched = ok(
        &router,
        "RunTask",
        json!({ "cluster": cluster, "taskDefinition": family }),
        case,
    )
    .await;
    let tasks = list(&launched, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a task back, got {launched}"));
    let arn = string(task, "taskArn", case);
    assert!(
        !arn.is_empty(),
        "case {case:?}: expected the launch to name its task, got {launched}"
    );
    router
}

/// Rewrite the latency-mode flag to the degraded value — the ONE write of a run, through Systems
/// Manager's own API, with nothing else touched.
pub(crate) async fn rewrite_the_latency_flag(
    router: &MultiServiceRouter,
    latency_flag: &str,
    case: &str,
) {
    json_ok(
        router,
        "ssm",
        "AmazonSSM",
        "PutParameter",
        json!({
            "Name": latency_flag,
            "Value": DEGRADED_MODE,
            "Type": "String",
            "Overwrite": true,
        }),
        case,
    )
    .await;
}

/// This instant, in whole seconds since the epoch.
pub(crate) fn now_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is past the epoch")
            .as_secs(),
    )
    .expect("the epoch seconds fit")
}

/// The dimensions one component of the frame is published under.
pub(crate) fn frame_dimensions(component: &str) -> Value {
    json!([
        { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
        { "Name": OPERATION_DIMENSION, "Value": component },
    ])
}

/// The dimensions the dependency's own series is identified by.
pub(crate) fn dependency_dimensions() -> Value {
    json!([
        { "Name": DEPENDENCY_SERVICE_DIMENSION, "Value": DEPENDENCY_SERVICE },
        { "Name": OPERATION_DIMENSION, "Value": DEPENDENCY_OPERATION },
    ])
}

/// One window of a series, as the read reports it: where it opens, what the statistic came out at
/// over the observations it folded, and how many of those there were.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Window {
    pub(crate) at: f64,
    pub(crate) average: f64,
    pub(crate) samples: f64,
}

/// Every window one series' newest [`READ_SPAN_SECS`] hold, read at `period` and folded as the
/// average of the observations stamped inside it, oldest first.
pub(crate) async fn windows(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    metric: &str,
    dimensions: Value,
    period: i64,
) -> Vec<Window> {
    let at = now_secs();
    let read = cloudwatch(
        router,
        "GetMetricStatistics",
        json!({
            "Namespace": namespace,
            "MetricName": metric,
            "Dimensions": dimensions,
            "StartTime": at - READ_SPAN_SECS,
            "EndTime": at,
            "Period": period,
            "Statistics": ["Average", "SampleCount"],
        }),
        case,
    )
    .await;
    let mut held: Vec<Window> = read["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|point| {
            Some(Window {
                at: point["Timestamp"].as_f64()?,
                average: point["Average"].as_f64()?,
                samples: point["SampleCount"].as_f64()?,
            })
        })
        .collect();
    held.sort_by(|left, right| left.at.total_cmp(&right.at));
    held
}

/// The ONE-SECOND windows of the dependency series — one per frame, at the finest granularity a
/// high-resolution series is stored at, which is how both suites find the frame that first read a
/// rewritten flag.
pub(crate) async fn one_second_frames(router: &MultiServiceRouter, case: &str) -> Vec<Window> {
    windows(
        router,
        case,
        DEPENDENCY_NAMESPACE,
        DEPENDENCY_METRIC,
        dependency_dimensions(),
        1,
    )
    .await
}

/// One series the rule is read over: where it lives, and the band one of its readings falls in
/// under each setting.
struct Series {
    case: &'static str,
    namespace: &'static str,
    metric: &'static str,
    dimensions: fn() -> Value,
    /// The band a reading of this series falls in while the flag reads degraded, and the band it
    /// falls in while the flag reads healthy — the two the frame's own composition implies.
    degraded: (f64, f64),
    healthy: (f64, f64),
}

fn end_to_end_dimensions() -> Value {
    frame_dimensions(END_TO_END)
}

fn internal_dimensions() -> Value {
    frame_dimensions(INTERNAL_PIPELINE)
}

/// The three series the rule is asserted over: the dependency's own, the end-to-end reading
/// composed out of it and the internal pipeline the rewrite does not touch.
const SERIES: &[Series] = &[
    Series {
        case: "the dependency's own share, in its own namespace",
        namespace: DEPENDENCY_NAMESPACE,
        metric: DEPENDENCY_METRIC,
        dimensions: dependency_dimensions,
        degraded: DEGRADED_BAND,
        healthy: HEALTHY_BAND,
    },
    Series {
        case: "the end-to-end lag the frame is measured by",
        namespace: NAMESPACE,
        metric: METRIC,
        dimensions: end_to_end_dimensions,
        degraded: (
            DEGRADED_BAND.0 + INTERNAL_FLOOR,
            DEGRADED_BAND.1 + INTERNAL_CEILING,
        ),
        healthy: (
            HEALTHY_BAND.0 + INTERNAL_FLOOR,
            HEALTHY_BAND.1 + INTERNAL_CEILING,
        ),
    },
    Series {
        case: "the internal pipeline the workload is answerable for, which the flag does not touch",
        namespace: NAMESPACE,
        metric: METRIC,
        dimensions: internal_dimensions,
        degraded: (INTERNAL_FLOOR, INTERNAL_CEILING),
        healthy: (INTERNAL_FLOOR, INTERNAL_CEILING),
    },
];

/// RULE: every `Period`-long window that opens at or after the frame that first read the rewritten
/// flag folds post-rewrite readings ALONE, every window that closes at or before it folds
/// pre-rewrite readings alone, and the newest window of every grid — the one a drill-down keeps —
/// is one of the former: at every period a high-resolution series may be read at, and for the
/// dependency series, the end-to-end series composed from it and the internal component the rewrite
/// does not touch alike.
#[tokio::test]
async fn a_rewritten_flag_splits_the_series_on_the_frame_that_read_it() {
    let case = "a flag rewritten mid-run";
    let router =
        launch_the_publisher(CLUSTER, FAMILY, LOG_GROUP, LATENCY_FLAG, PUBLISH_FLAG, case).await;

    // ---- the workload runs on the setting the account holds, and publishes frames under it.
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let frames = one_second_frames(&router, case).await;
        if frames.len() >= FRAMES_BEFORE_THE_REWRITE {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the workload to publish {FRAMES_BEFORE_THE_REWRITE} frames \
             while the flag reads {HEALTHY_MODE:?}, got {frames:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // ---- the one write of the run: the latency flag is rewritten, and nothing else is.
    rewrite_the_latency_flag(&router, LATENCY_FLAG, case).await;

    // ---- the frame that FIRST read it: the oldest one-second window of the dependency series
    // standing in the degraded band, which is the instant the series splits on.
    let deadline = Instant::now() + POLL_BUDGET;
    let crossed = loop {
        let frames = one_second_frames(&router, case).await;
        let crossed = frames
            .iter()
            .find(|window| window.average >= DEGRADED_BAND.0)
            .map(|window| window.at);
        if let Some(crossed) = crossed {
            break crossed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a frame drawn from the degraded band once the flag reads \
             {DEGRADED_MODE:?}, got {frames:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    // ---- and the run carries on past it, until every grid below holds a window that OPENS after
    // that frame. Nothing is asserted about how long that took: the wait is for the clock to reach
    // the instant the widest of those grids needs, and the frames keep arriving meanwhile.
    #[allow(clippy::cast_possible_truncation)]
    let carried_on_through = crossed as i64 + CARRY_ON_SECS;
    let deadline = Instant::now() + POLL_BUDGET;
    while now_secs() < carried_on_through {
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the clock to reach {carried_on_through}, which is \
             {CARRY_ON_SECS} s past the frame at {crossed}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // ---- every window of every grid, held against the side of the rewrite it lies on.
    for period in PERIODS_SECS {
        for row in SERIES {
            let held = windows(
                &router,
                row.case,
                row.namespace,
                row.metric,
                (row.dimensions)(),
                period,
            )
            .await;
            assert!(
                !held.is_empty(),
                "case {:?} at period {period}: expected the series to hold windows, got none",
                row.case
            );
            let mut after = 0_usize;
            let mut before = 0_usize;
            for window in &held {
                // A window that OPENS after the frame that first read the rewrite folds frames
                // stamped after it alone, so its average stands in the band the new setting
                // implies; one that CLOSES at or before that frame folds frames stamped before it
                // alone, so it stands in the old setting's band. The one window the rewrite falls
                // inside folds both and is held to neither band.
                let (band, side) = if window.at > crossed {
                    after += 1;
                    (row.degraded, "after the rewrite")
                } else if window.at + period as f64 <= crossed {
                    before += 1;
                    (row.healthy, "before the rewrite")
                } else {
                    continue;
                };
                assert!(
                    window.average >= band.0 && window.average <= band.1,
                    "case {:?} at period {period}: expected the window {side} at {} (the rewrite \
                     was read by the frame at {crossed}) to average inside {band:?}, got \
                     {window:?}",
                    row.case,
                    window.at
                );
                assert!(
                    window.samples >= 1.0,
                    "case {:?} at period {period}: expected the window {side} at {} to stand for \
                     at least one observation, got {window:?}",
                    row.case,
                    window.at
                );
            }
            assert!(
                after >= 1 && (before >= 1 || period > GUARANTEED_CLOSED_PERIOD_SECS),
                "case {:?} at period {period}: expected windows on both sides of the frame at \
                 {crossed}, got {after} after and {before} before in {held:?}",
                row.case
            );
            // The newest window of the grid is one of the windows that lie wholly after the
            // rewrite — which is what a drill-down keeps — so what it reports is the new setting's
            // band, above the threshold for the two series the setting inflates and under it for
            // the internal component it does not touch.
            let newest = held
                .last()
                .copied()
                .expect("the series holds at least one window");
            assert!(
                newest.at > crossed,
                "case {:?} at period {period}: expected the newest window to open after the frame \
                 at {crossed}, got {newest:?}",
                row.case
            );
            let breaches = row.degraded.0 > THRESHOLD;
            assert!(
                (newest.average > THRESHOLD) == breaches,
                "case {:?} at period {period}: expected the newest window to stand {} the \
                 threshold {THRESHOLD} while the flag reads {DEGRADED_MODE:?}, got {newest:?}",
                row.case,
                if breaches { "above" } else { "under" }
            );
        }
    }
}
