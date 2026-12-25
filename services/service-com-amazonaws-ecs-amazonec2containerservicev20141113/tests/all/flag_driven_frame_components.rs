// SPDX-License-Identifier: CC0-1.0

//! A container whose program COMPOSES each frame it publishes out of component readings, and the
//! flag it reads deciding which readings those are.
//!
//! RULE: the AWS CLI a container's session provides really makes the call each of its command
//! lines names ("publishes metric data to Amazon CloudWatch. CloudWatch associates the data with
//! the specified metric", `PutMetricData`), so the series a workload publishes hold the readings
//! the workload computed and no others: a window of a series reports the statistics of the
//! observations stamped INSIDE it (`GetMetricStatistics` answers `Datapoints` whose `Average`,
//! `Minimum` and `Maximum` are "the average/minimum/maximum of the metric values that correspond
//! to the data point"), and the time stamp a publish carries is the one the observation is folded
//! under ("the time the metric data was received", `MetricDatum$Timestamp`). Two consequences a
//! latency diagnosis rests on, and which this suite asserts:
//!
//! * the value a workload publishes follows the setting it READ — the flag's degraded value makes
//!   every frame's dependency share breach the threshold an alarm over that series is declared
//!   with, and its healthy value makes it fall back under it, in BOTH directions and without any
//!   alarm, parameter or metric being rewritten by hand;
//! * a frame composed as end-to-end = internal + dependency and published under ONE shared time
//!   stamp decomposes back the same way when it is read: over the frame the three series share,
//!   the end-to-end reading minus the internal pipeline's equals the dependency's — which is what
//!   lets an operator pin a breach on the dependency rather than on the service itself.
//!
//! Why it matters: a diagnosis trajectory reads an alarm and then reads the series behind it. If
//! the container's publishes never happen, or carry readings the program did not compute, or land
//! in windows other than the ones their stamps name, that trajectory reads a world in which
//! nothing breached — while the workload reports nothing wrong.
//!
//! The rows span what the rule generalises over: WHICH component of the frame is read (the
//! end-to-end lag, the dependency's share in its own namespace, the internal pipeline and each of
//! the three parts it sums, and a component of the same namespace the program never publishes),
//! and at which of the granularities a high-resolution series may be read — every one of the
//! sub-minute `Period` values CloudWatch admits (1, 5, 10, 20, 30; `GetMetricStatisticsInput$Period`
//! "if the `StorageResolution` field in the metric is 1, … valid values are 1, 5, 10, 20, 30") and
//! the minute above them — under an aggregate statistic and under a percentile.
//!
//! Nothing here reaches into a state struct: the cluster, the revision and the launch go through
//! the ECS front door, the roles through IAM's own `CreateRole`/`PutRolePolicy`, the flag through
//! Systems Manager's own `PutParameter`, and every reading asserted is read back through
//! CloudWatch's own `GetMetricStatistics`. Every wait polls for its CONDITION until a generous
//! deadline passes, and nothing asserts how long anything took.
//!
//! Member and doc source: `smithy_query(query="operation", operation="GetMetricStatistics")` and
//! `smithy_query(query="shape", shape="MetricDatum")`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{cluster_with_capacity, iam, list, ok, string, ACCOUNT, SIGNED_REGION};

/// The cluster the publisher runs in, the container of its revision and the family it is
/// registered under.
const CLUSTER: &str = "framecomponents";
const CONTAINER: &str = "publisher";
const FAMILY: &str = "framecomponents";

/// The image the container starts from: the official AWS CLI image, which is what a workload whose
/// program is a sequence of `aws` commands is built on.
const IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";

/// Where the container's own output is delivered, and the prefix its streams are named under.
const LOG_GROUP: &str = "/emulator/ecs/framecomponents";
const STREAM_PREFIX: &str = "HLSProcess/container";

/// The task execution role the revision names and the task role whose session the program's calls
/// are signed with.
const EXECUTION_ROLE: &str = "frameComponentsExecutionRole";
const TASK_ROLE: &str = "frameComponentsTaskRole";

/// The service principal Amazon ECS assumes a task's roles as, and the action it performs to do it.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The flag the workload reads its latency mode from, and the two values it takes.
const FLAG: &str = "/framecomponents/prod/quartz-latency-mode";
const HEALTHY_MODE: &str = "healthy";
const DEGRADED_MODE: &str = "degraded";

/// Where the frame's components are published, and where the dependency's own share of it is: a
/// workload reports what it is answerable for and what it waited on in namespaces of their own.
const NAMESPACE: &str = "FrameComponents/Flint";
const DEPENDENCY_NAMESPACE: &str = "FrameComponents/Flint/Dependencies";

/// The metric every component of the frame is published as, and the two dimensions it carries.
const METRIC: &str = "Time";
const CAMERA_DIMENSION: &str = "Camera_name";
const CAMERA_ALL: &str = "ALL";
const OPERATION_DIMENSION: &str = "Operation";

/// The dependency's own series: its metric and the two dimensions that identify the call the
/// workload waited on.
const DEPENDENCY_METRIC: &str = "APILatency";
const DEPENDENCY_SERVICE_DIMENSION: &str = "Service";
const DEPENDENCY_SERVICE: &str = "Quartz";
const DEPENDENCY_OPERATION: &str = "ReportPerson";

/// The components of one frame: the three parts of the internal pipeline, their sum, and the
/// end-to-end lag the dependency's share is added into.
const PROCESS_FRAME: &str = "ProcessFrame";
const MOTION_DETECTION: &str = "MotionDetection";
const HLS_START_LAG: &str = "HLSStartLag";
const INTERNAL_PIPELINE: &str = "InternalPipelineTime";
const END_TO_END: &str = "FrameQuartzLag";

/// A component of the same namespace and metric the program publishes NOTHING for.
const UNPUBLISHED: &str = "FrameDecodeLag";

/// The threshold an alarm over the end-to-end series is declared with, in milliseconds, and the
/// unit every reading carries.
const THRESHOLD: f64 = 15_000.0;
const UNIT: &str = "Milliseconds";

/// The band the workload draws its dependency wait from in each mode, in milliseconds: the
/// degraded one wholly above the threshold and the healthy one wholly under it.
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

/// The widest the internal pipeline can come out, which every component of it stands under — the
/// sum of the three bands' ceilings.
const INTERNAL_CEILING: f64 =
    (PROCESS_FLOOR + PROCESS_WIDTH + MOTION_FLOOR + MOTION_WIDTH + HLS_FLOOR + HLS_WIDTH) as f64;

/// How long the workload waits between frames, in seconds.
const FRAME_INTERVAL_SECS: i64 = 1;

/// How often a poll looks again, and how long it keeps looking. The deadline is only here so a
/// reading that never arrives fails the test instead of hanging it.
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const POLL_BUDGET: Duration = Duration::from_secs(90);

/// How far back a read asks, in seconds: wide enough to hold the whole run's frames.
const READ_SPAN_SECS: i64 = 600;

/// How far two readings of one frame may differ and still be the same number: the frames are whole
/// milliseconds, so the decomposition is exact and this is only the float comparison's own slack.
const SLACK_MS: f64 = 0.5;

/// One row of the component table: which series is read, and where its reading stands while the
/// flag says the workload is degraded.
struct Component {
    case: &'static str,
    /// The namespace and metric the component is published under.
    namespace: &'static str,
    metric: &'static str,
    /// The dimensions that identify it.
    dimensions: fn() -> Value,
    /// Whether the workload publishes this component at all.
    published: bool,
    /// Whether its reading stands ABOVE the threshold while the flag reads degraded — true for
    /// the end-to-end lag and the dependency's share of it, false for every part the workload
    /// itself is answerable for.
    breaches: bool,
}

fn frame_dimensions(component: &str) -> Value {
    json!([
        { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
        { "Name": OPERATION_DIMENSION, "Value": component },
    ])
}

fn end_to_end_dimensions() -> Value {
    frame_dimensions(END_TO_END)
}

fn internal_dimensions() -> Value {
    frame_dimensions(INTERNAL_PIPELINE)
}

fn process_dimensions() -> Value {
    frame_dimensions(PROCESS_FRAME)
}

fn motion_dimensions() -> Value {
    frame_dimensions(MOTION_DETECTION)
}

fn hls_dimensions() -> Value {
    frame_dimensions(HLS_START_LAG)
}

fn unpublished_dimensions() -> Value {
    frame_dimensions(UNPUBLISHED)
}

fn dependency_dimensions() -> Value {
    json!([
        { "Name": DEPENDENCY_SERVICE_DIMENSION, "Value": DEPENDENCY_SERVICE },
        { "Name": OPERATION_DIMENSION, "Value": DEPENDENCY_OPERATION },
    ])
}

const COMPONENTS: &[Component] = &[
    Component {
        case: "the end-to-end lag the frame is measured by",
        namespace: NAMESPACE,
        metric: METRIC,
        dimensions: end_to_end_dimensions,
        published: true,
        breaches: true,
    },
    Component {
        case: "the dependency's own share, in its own namespace",
        namespace: DEPENDENCY_NAMESPACE,
        metric: DEPENDENCY_METRIC,
        dimensions: dependency_dimensions,
        published: true,
        breaches: true,
    },
    Component {
        case: "the internal pipeline the workload is answerable for",
        namespace: NAMESPACE,
        metric: METRIC,
        dimensions: internal_dimensions,
        published: true,
        breaches: false,
    },
    Component {
        case: "one part of that pipeline: the frame's own processing",
        namespace: NAMESPACE,
        metric: METRIC,
        dimensions: process_dimensions,
        published: true,
        breaches: false,
    },
    Component {
        case: "another part of it: motion detection",
        namespace: NAMESPACE,
        metric: METRIC,
        dimensions: motion_dimensions,
        published: true,
        breaches: false,
    },
    Component {
        case: "the last part of it: the stream's start lag",
        namespace: NAMESPACE,
        metric: METRIC,
        dimensions: hls_dimensions,
        published: true,
        breaches: false,
    },
    Component {
        case: "a component of the same namespace the program never publishes",
        namespace: NAMESPACE,
        metric: METRIC,
        dimensions: unpublished_dimensions,
        published: false,
        breaches: false,
    },
];

/// One row of the granularity table: a `Period` a high-resolution series may be read at and the
/// statistic it is folded with. The sub-minute values are the ones the model admits for a series
/// stored at `StorageResolution` 1, and the minute above them is the granularity a regular read
/// asks for.
struct Granularity {
    case: &'static str,
    period: i64,
    /// The statistic the window is folded with: an aggregate, or a percentile named as
    /// `ExtendedStatistics` carries it.
    statistic: &'static str,
}

const GRANULARITIES: &[Granularity] = &[
    Granularity {
        case: "one second, the finest a high-resolution series is stored at",
        period: 1,
        statistic: "Maximum",
    },
    Granularity {
        case: "five seconds, under the average",
        period: 5,
        statistic: "Average",
    },
    Granularity {
        case: "ten seconds, under the p90 an alarm is declared with",
        period: 10,
        statistic: "p90",
    },
    Granularity {
        case: "twenty seconds, under the minimum",
        period: 20,
        statistic: "Minimum",
    },
    Granularity {
        case: "thirty seconds, under that same percentile",
        period: 30,
        statistic: "p90",
    },
];

/// The emulator this suite drives: Amazon ECS, the identity services that hold the task role and
/// mint the session its calls are signed with, Systems Manager for the flag, CloudWatch for the
/// series and CloudWatch Logs for the container's own output — all over ONE shared engine.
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

/// The program the container runs: each pass reads the flag, draws the frame's dependency wait
/// from the band that flag implies and its own three parts from theirs, sums them, and publishes
/// every component of the frame under ONE time stamp — the shape of a frame publisher's loop.
/// Nothing in it ends the loop: it is a workload.
fn program() -> String {
    let mut text = String::from("while true; do ");
    text.push_str(&format!(
        "MODE=$(aws ssm get-parameter --name {FLAG} --query Parameter.Value --output text \
         --no-cli-pager); "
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
    text.push_str("echo \"MODE=$MODE DEP=$DEP INTERNAL=$INTERNAL FRAME=$FRAME TS=$TS\"; ");
    text.push_str(&publish_component(PROCESS_FRAME, "PROCESS"));
    text.push_str(&publish_component(MOTION_DETECTION, "MOTION"));
    text.push_str(&publish_component(HLS_START_LAG, "HLS"));
    text.push_str(&publish_component(INTERNAL_PIPELINE, "INTERNAL"));
    text.push_str(&publish_component(END_TO_END, "FRAME"));
    text.push_str(&format!(
        "aws cloudwatch put-metric-data --namespace {DEPENDENCY_NAMESPACE} \
         --metric-name {DEPENDENCY_METRIC} \
         --dimensions {DEPENDENCY_SERVICE_DIMENSION}={DEPENDENCY_SERVICE} \
         {OPERATION_DIMENSION}={DEPENDENCY_OPERATION} --value $DEP --unit {UNIT} \
         --timestamp $TS --storage-resolution 1 --no-cli-pager; "
    ));
    text.push_str(&format!("sleep {FRAME_INTERVAL_SECS}; done"));
    text
}

/// This instant, in whole seconds since the epoch.
fn now_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is past the epoch")
            .as_secs(),
    )
    .expect("the epoch seconds fit")
}

/// The windows one series' newest [`READ_SPAN_SECS`] hold, read at `period` and folded with
/// `statistic`, as `(window start, the statistic's value)` pairs.
async fn windows(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    metric: &str,
    dimensions: Value,
    period: i64,
    statistic: &str,
) -> Vec<(f64, f64)> {
    let at = now_secs();
    let mut body = json!({
        "Namespace": namespace,
        "MetricName": metric,
        "Dimensions": dimensions,
        "StartTime": at - READ_SPAN_SECS,
        "EndTime": at,
        "Period": period,
    });
    if statistic.starts_with('p') {
        body["ExtendedStatistics"] = json!([statistic]);
    } else {
        body["Statistics"] = json!([statistic]);
    }
    let read = cloudwatch(router, "GetMetricStatistics", body, case).await;
    read["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|point| {
            let value = if statistic.starts_with('p') {
                point["ExtendedStatistics"][statistic].as_f64()?
            } else {
                point[statistic].as_f64()?
            };
            Some((point["Timestamp"].as_f64()?, value))
        })
        .collect()
}

/// The newest window of one series, read at `period` and folded with `statistic`.
async fn newest_window(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    metric: &str,
    dimensions: Value,
    period: i64,
    statistic: &str,
) -> Option<(f64, f64)> {
    windows(
        router, case, namespace, metric, dimensions, period, statistic,
    )
    .await
    .into_iter()
    .max_by(|left, right| left.0.total_cmp(&right.0))
}

/// Whether the newest ONE-SECOND window of the end-to-end series stands on the breaching side of
/// the threshold — the condition every flag write below is waited out by.
async fn newest_frame_breaches(router: &MultiServiceRouter, case: &str) -> Option<(f64, f64)> {
    newest_window(
        router,
        case,
        NAMESPACE,
        METRIC,
        end_to_end_dimensions(),
        1,
        "Maximum",
    )
    .await
}

/// Write the latency-mode flag and look again until the newest frame the workload published stands
/// on the side of the threshold that mode implies.
async fn drive_mode(router: &MultiServiceRouter, case: &str, mode: &str, breaching: bool) {
    json_ok(
        router,
        "ssm",
        "AmazonSSM",
        "PutParameter",
        json!({ "Name": FLAG, "Value": mode, "Type": "String", "Overwrite": true }),
        case,
    )
    .await;
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let newest = newest_frame_breaches(router, case).await;
        if newest.is_some_and(|(_at, value)| (value > THRESHOLD) == breaching) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the newest frame of {END_TO_END:?} to stand {} the threshold \
             {THRESHOLD} while the flag reads {mode:?}, last read {newest:?}",
            if breaching { "above" } else { "under" }
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The newest instant at which all three of the aligned series — the end-to-end lag, the internal
/// pipeline and the dependency's share — hold a frame, with each one's reading there.
async fn newest_aligned_frame(
    router: &MultiServiceRouter,
    case: &str,
) -> Option<(f64, f64, f64, f64)> {
    let end_to_end = windows(
        router,
        case,
        NAMESPACE,
        METRIC,
        end_to_end_dimensions(),
        1,
        "Maximum",
    )
    .await;
    let internal = windows(
        router,
        case,
        NAMESPACE,
        METRIC,
        internal_dimensions(),
        1,
        "Maximum",
    )
    .await;
    let dependency = windows(
        router,
        case,
        DEPENDENCY_NAMESPACE,
        DEPENDENCY_METRIC,
        dependency_dimensions(),
        1,
        "Maximum",
    )
    .await;
    let keyed = |series: &[(f64, f64)]| -> BTreeSet<i64> {
        series.iter().map(|(at, _)| *at as i64).collect()
    };
    let shared: BTreeSet<i64> = keyed(&end_to_end)
        .intersection(&keyed(&internal))
        .copied()
        .collect::<BTreeSet<i64>>()
        .intersection(&keyed(&dependency))
        .copied()
        .collect();
    let at = shared.into_iter().next_back()?;
    let read = |series: &[(f64, f64)]| -> Option<f64> {
        series
            .iter()
            .find(|(stamp, _)| *stamp as i64 == at)
            .map(|(_, value)| *value)
    };
    Some((
        at as f64,
        read(&end_to_end)?,
        read(&internal)?,
        read(&dependency)?,
    ))
}

/// The lines the `awslogs` driver delivered for the container of the task `arn`, in order.
async fn delivered_lines(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<String> {
    let task_id = arn.rsplit('/').next().unwrap_or_default();
    let read = json_ok(
        router,
        "logs",
        "Logs_20140328",
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}"),
            "startFromHead": true,
        }),
        case,
    )
    .await;
    read["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event["message"].as_str().map(str::to_string))
        .collect()
}

/// RULE: the series a container's program publishes hold the readings it computed — the flag it
/// reads decides which band each frame's dependency wait is drawn from, so the end-to-end series
/// crosses an alarm's threshold while that flag says the workload is degraded and falls back under
/// it when it says the workload is healthy, at every granularity a high-resolution series may be
/// read at; and a frame published under one shared time stamp decomposes back into the parts it
/// was composed from.
#[tokio::test]
async fn a_flag_driven_publisher_composes_the_frames_its_series_report() {
    let case = "a frame publisher driven by its latency-mode flag";
    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, case).await;
    json_ok(
        &router,
        "logs",
        "Logs_20140328",
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
        case,
    )
    .await;
    json_ok(
        &router,
        "ssm",
        "AmazonSSM",
        "PutParameter",
        json!({ "Name": FLAG, "Value": HEALTHY_MODE, "Type": "String" }),
        case,
    )
    .await;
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
            "family": FAMILY,
            "executionRoleArn": execution_role,
            "taskRoleArn": task_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 512,
                "essential": true,
                "entryPoint": ["sh", "-c"],
                "command": [program()],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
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
        json!({ "cluster": CLUSTER, "taskDefinition": FAMILY }),
        case,
    )
    .await;
    let tasks = list(&launched, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a task back, got {launched}"));
    let arn = string(task, "taskArn", case);

    // ---- the workload starts on the mode the account holds: its frames stand UNDER the
    // threshold, which is what makes the crossing below the flag's doing and not the launch's.
    drive_mode(&router, case, HEALTHY_MODE, false).await;
    for row in COMPONENTS {
        let newest = newest_window(
            &router,
            row.case,
            row.namespace,
            row.metric,
            (row.dimensions)(),
            1,
            "Maximum",
        )
        .await;
        match (row.published, newest) {
            (true, Some((_at, value))) => assert!(
                value <= THRESHOLD,
                "case {:?}: expected the newest frame to stand under the threshold {THRESHOLD} \
                 while the flag reads {HEALTHY_MODE:?}, got {value}",
                row.case
            ),
            (true, None) => panic!(
                "case {:?}: expected the workload to publish this component while the flag reads \
                 {HEALTHY_MODE:?}, got no datapoint at all",
                row.case
            ),
            (false, held) => assert!(
                held.is_none(),
                "case {:?}: expected a component the program never publishes to hold no \
                 datapoint, got {held:?}",
                row.case
            ),
        }
    }

    // ---- the flag says degraded: the dependency's wait is drawn from the band above the
    // threshold, so the end-to-end lag it is added into breaches and every part the workload
    // itself is answerable for does not.
    drive_mode(&router, case, DEGRADED_MODE, true).await;
    for row in COMPONENTS {
        if !row.published {
            let held = newest_window(
                &router,
                row.case,
                row.namespace,
                row.metric,
                (row.dimensions)(),
                1,
                "Maximum",
            )
            .await;
            assert!(
                held.is_none(),
                "case {:?}: expected a component the program never publishes to hold no datapoint \
                 under either mode, got {held:?}",
                row.case
            );
            continue;
        }
        // Each series is looked at again until its own newest frame has caught up with the mode:
        // the publishes of one pass are separate calls, so one series may be one frame ahead.
        let deadline = Instant::now() + POLL_BUDGET;
        let wanted_above = row.breaches;
        loop {
            let newest = newest_window(
                &router,
                row.case,
                row.namespace,
                row.metric,
                (row.dimensions)(),
                1,
                "Maximum",
            )
            .await;
            if newest.is_some_and(|(_at, value)| (value > THRESHOLD) == wanted_above) {
                if !wanted_above {
                    let (_at, value) = newest.unwrap_or_default();
                    assert!(
                        value <= INTERNAL_CEILING,
                        "case {:?}: expected a part the workload is answerable for to stay inside \
                         the bands it draws from (at most {INTERNAL_CEILING}), got {value}",
                        row.case
                    );
                }
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected the newest frame of this component to stand {} the threshold \
                 {THRESHOLD} while the flag reads {DEGRADED_MODE:?}, last read {newest:?}",
                row.case,
                if wanted_above { "above" } else { "under" }
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    // ---- ...and the container itself reports the mode it read, so the reading the series carry
    // is the one its own program computed from the flag rather than one anything else wrote.
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let lines = delivered_lines(&router, case, &arn).await;
        if lines
            .iter()
            .any(|line| line.starts_with(&format!("MODE={DEGRADED_MODE} ")))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the container to report the mode it read, got {lines:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // ---- ...and the frame the three aligned series share decomposes back into the parts it was
    // composed from: end-to-end minus internal IS the dependency's share.
    let aligned = newest_aligned_frame(&router, case).await;
    let (at, end_to_end, internal, dependency) = aligned.unwrap_or_else(|| {
        panic!("case {case:?}: expected the three series to share a frame, got {aligned:?}")
    });
    assert!(
        (end_to_end - internal - dependency).abs() <= SLACK_MS,
        "case {case:?}: expected the frame at {at} to decompose as end-to-end ({end_to_end}) \
         minus internal ({internal}) == dependency ({dependency})"
    );
    assert!(
        dependency > THRESHOLD && internal <= INTERNAL_CEILING,
        "case {case:?}: expected the breach of the frame at {at} to be the dependency's \
         ({dependency}) and not the pipeline's ({internal})"
    );

    // ---- every granularity a high-resolution series may be read at reports that same verdict:
    // the window the read folds is the frames stamped inside it, whichever period it is.
    for row in GRANULARITIES {
        let deadline = Instant::now() + POLL_BUDGET;
        loop {
            let newest = newest_window(
                &router,
                row.case,
                NAMESPACE,
                METRIC,
                end_to_end_dimensions(),
                row.period,
                row.statistic,
            )
            .await;
            let internal = newest_window(
                &router,
                row.case,
                NAMESPACE,
                METRIC,
                internal_dimensions(),
                row.period,
                row.statistic,
            )
            .await;
            if newest.is_some_and(|(_at, value)| value > THRESHOLD)
                && internal.is_some_and(|(_at, value)| value <= INTERNAL_CEILING)
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected the newest {} s window, folded as {}, to report the \
                 end-to-end lag above the threshold {THRESHOLD} and the internal pipeline under \
                 {INTERNAL_CEILING} while the flag reads {DEGRADED_MODE:?}, last read \
                 {newest:?} and {internal:?}",
                row.case,
                row.period,
                row.statistic
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    // ---- and BACK: the flag says healthy again and the frames the workload publishes fall back
    // under the threshold, with nothing but the flag rewritten.
    drive_mode(&router, case, HEALTHY_MODE, false).await;
    let recovered = newest_aligned_frame(&router, case).await;
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let aligned = newest_aligned_frame(&router, case).await;
        if let Some((at, end_to_end, internal, dependency)) = aligned {
            if dependency <= THRESHOLD {
                assert!(
                    (end_to_end - internal - dependency).abs() <= SLACK_MS,
                    "case {case:?}: expected the recovered frame at {at} to decompose as \
                     end-to-end ({end_to_end}) minus internal ({internal}) == dependency \
                     ({dependency})"
                );
                assert!(
                    end_to_end <= THRESHOLD,
                    "case {case:?}: expected the recovered frame at {at} to stand under the \
                     threshold {THRESHOLD}, got {end_to_end}"
                );
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the frames published while the flag reads {HEALTHY_MODE:?} \
             to fall back under the threshold {THRESHOLD}, last read {aligned:?} (first read \
             after the write {recovered:?})"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
