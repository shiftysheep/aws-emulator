// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch log events a RUNNING application writes, driven end to end over the wire
//! this service speaks, against the emulator's own CloudWatch Logs.
//!
//! THE RULE: an application publishes its job's lifecycle into the log stream its CURRENT
//! `CloudWatchLoggingOption` names — from the instant the clock brings its job to RUNNING,
//! and into no stream that option no longer names. An application monitored through no
//! option, and one whose monitoring verbosity is coarser than the lines carry, publishes
//! nothing.
//!
//! The tables span what the rule generalises over — how the option in force came to be the
//! one in force (named by the create, re-pointed by an update before the run, attached by an
//! add), how many streams are monitored, the verbosity the application is monitored at, and
//! which lifecycle step the run is at (started, restarted, stopped) — so no row is the
//! recorded case and every row is asserted against the same rule.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::super::test_wire::{
    await_application_status, call, create_application, describe_application, router_on, send,
    ACCOUNT, REGION, ROLE,
};
use super::log_stream_reference;

/// The `X-Amz-Target` prefix of CloudWatch Logs, with the SigV4 signing name the router
/// resolves its route key from.
const LOGS_SERVICE: (&str, &str) = ("Logs_20140328", "logs");

/// How long a row waits for a log event the clock owes, and how often it looks again.
/// Generous: the wait tracks the host rather than bounding it.
const EVENTS_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The line a run's start is read by — the fixed part of the message the execution graph
/// writes when a job takes up its work.
const RUNNING_LINE: &str = "switched from state CREATED to RUNNING.";

/// The line a run's end is read by.
const CANCELED_LINE: &str = "switched from state RUNNING to CANCELED.";

/// This service over the SAME engine as CloudWatch Logs, so the stream an application is
/// pointed at is a stream the emulator's own CloudWatch Logs holds and the events this
/// service publishes are the events that service answers a read with.
fn router_with_logs() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(Arc::clone(&engine));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// Call one CloudWatch Logs operation, as `(http status, parsed body)`.
async fn logs(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    send(router, LOGS_SERVICE, operation, body).await
}

/// The log group a case monitors its application through.
fn group_of(application: &str) -> String {
    format!("/aws/kinesis-analytics/{application}")
}

/// The ARN of one log stream of that group — the value a `CloudWatchLoggingOption` carries.
fn stream_arn(application: &str, stream: &str) -> String {
    format!(
        "arn:aws:logs:{REGION}:{ACCOUNT}:log-group:{}:log-stream:{stream}",
        group_of(application)
    )
}

/// Create the log group and the streams a case points its application at, in the emulator's
/// own CloudWatch Logs — the account's own resources, which this service writes into and
/// never creates.
async fn create_log_destinations(router: &MultiServiceRouter, application: &str, streams: &[&str]) {
    let group = group_of(application);
    let (status, answered) = logs(router, "CreateLogGroup", &json!({"logGroupName": group})).await;
    assert_eq!(
        status, 200,
        "case {application:?}: CreateLogGroup must be served, got {status} {answered}"
    );
    for stream in streams {
        let (status, answered) = logs(
            router,
            "CreateLogStream",
            &json!({"logGroupName": group, "logStreamName": stream}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {application:?}: CreateLogStream {stream:?} must be served, got {status} \
             {answered}"
        );
    }
}

/// Every event message one stream holds, oldest first, as a client reading the application's
/// log sees them.
async fn events_in(router: &MultiServiceRouter, application: &str, stream: &str) -> Vec<String> {
    let (status, answered) = logs(
        router,
        "GetLogEvents",
        &json!({
            "logGroupName": group_of(application),
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {application:?}: GetLogEvents on {stream:?} must be served, got {status} {answered}"
    );
    answered["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event["message"].as_str().map(str::to_string))
        .collect()
}

/// Look again until `stream` holds at least `wanted` events carrying `line`, and answer every
/// message it held then — the last look's messages when the deadline passed without them,
/// which is what the assertion then reports.
///
/// The events are owed by the clock, so what a row waits for is the CONDITION: a slow host
/// waits longer rather than failing.
async fn await_events_carrying(
    router: &MultiServiceRouter,
    application: &str,
    stream: &str,
    line: &str,
    wanted: usize,
) -> Vec<String> {
    let give_up_at = Instant::now() + EVENTS_DEADLINE;
    loop {
        let held = events_in(router, application, stream).await;
        if held.iter().filter(|message| message.contains(line)).count() >= wanted
            || Instant::now() >= give_up_at
        {
            return held;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A `CreateApplication` body for an application that can be STARTED: it carries inline code
/// content, since an application stored with none has no valid configuration to start.
fn create_body(application: &str, streams: &[&str], log_level: Option<&str>) -> Value {
    let mut configuration = json!({
        "ApplicationCodeConfiguration": {
            "CodeContentType": "PLAINTEXT",
            "CodeContent": {"TextContent": "-- the application's code"},
        }
    });
    if let Some(log_level) = log_level {
        configuration["FlinkApplicationConfiguration"] = json!({
            "MonitoringConfiguration": {
                "ConfigurationType": "CUSTOM",
                "LogLevel": log_level,
                "MetricsLevel": "APPLICATION",
            }
        });
    }
    let mut body = json!({
        "ApplicationName": application,
        "RuntimeEnvironment": "FLINK-1_20",
        "ApplicationMode": "STREAMING",
        "ServiceExecutionRole": ROLE,
        "ApplicationConfiguration": configuration,
    });
    if !streams.is_empty() {
        body["CloudWatchLoggingOptions"] = Value::Array(
            streams
                .iter()
                .map(|stream| json!({"LogStreamARN": stream_arn(application, stream)}))
                .collect(),
        );
    }
    body
}

/// Start an application that must start, and wait for the clock to bring it to RUNNING.
async fn start_and_await_running(router: &MultiServiceRouter, case: &str, application: &str) {
    let (status, answered) = call(
        router,
        "StartApplication",
        &json!({"ApplicationName": application}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartApplication must be served, got {status} {answered}"
    );
    await_application_status(router, case, application, "RUNNING").await;
}

/// The `CloudWatchLoggingOptionId` and `LogStreamARN` of every option the application is
/// described with, in the order reported.
async fn described_options(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
) -> Vec<(String, String)> {
    let detail = describe_application(router, case, application).await;
    detail["CloudWatchLoggingOptionDescriptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|option| {
            (
                option["CloudWatchLoggingOptionId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                option["LogStreamARN"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// How the option in force came to be the one in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pointed {
    /// Named by the create and left alone.
    ByTheCreate,
    /// Named by the create and re-pointed to another stream by `UpdateApplication`, by the
    /// id the create assigned it.
    RePointedByAnUpdate,
    /// Attached after the create by `AddApplicationCloudWatchLoggingOption`.
    ByAnAdd,
}

/// One row: an application, the streams its group holds, how the option in force was
/// pointed, and which of those streams the lines must land in.
struct Case {
    application: &'static str,
    streams: &'static [&'static str],
    pointed: Pointed,
    /// The streams the run's lines must be published into.
    expected: &'static [&'static str],
    /// The streams that must stay empty.
    silent: &'static [&'static str],
}

/// A running application's job lines go into the stream its current option names, whichever
/// way that option came to be the one in force, and into no other stream of the group.
#[tokio::test]
async fn a_running_application_publishes_its_job_lines_into_the_streams_its_options_name() {
    let rows = [
        Case {
            application: "logs-job-created",
            streams: &["only"],
            pointed: Pointed::ByTheCreate,
            expected: &["only"],
            silent: &[],
        },
        Case {
            application: "logs-job-repointed",
            streams: &["first-target", "second-target"],
            pointed: Pointed::RePointedByAnUpdate,
            expected: &["second-target"],
            silent: &["first-target"],
        },
        Case {
            application: "logs-job-added",
            streams: &["attached", "untouched"],
            pointed: Pointed::ByAnAdd,
            expected: &["attached"],
            silent: &["untouched"],
        },
        Case {
            application: "logs.job_two-streams",
            streams: &["a", "b"],
            pointed: Pointed::ByTheCreate,
            expected: &["a", "b"],
            silent: &[],
        },
    ];

    for row in rows {
        let case = row.application;
        let router = router_with_logs();
        create_log_destinations(&router, case, row.streams).await;

        // The option the row's application is created with: every stream for a row whose
        // option is named by the create, the FIRST one for a row that re-points it, and none
        // at all for a row that attaches it afterwards.
        let created_with: &[&str] = match row.pointed {
            Pointed::ByTheCreate => row.streams,
            Pointed::RePointedByAnUpdate => &row.streams[..1],
            Pointed::ByAnAdd => &[],
        };
        create_application(&router, case, &create_body(case, created_with, None)).await;

        match row.pointed {
            Pointed::ByTheCreate => {}
            Pointed::RePointedByAnUpdate => {
                let options = described_options(&router, case, case).await;
                let (option_id, _) = options
                    .first()
                    .unwrap_or_else(|| panic!("case {case:?}: expected the created option"));
                let (status, answered) = call(
                    &router,
                    "UpdateApplication",
                    &json!({
                        "ApplicationName": case,
                        "CurrentApplicationVersionId": 1,
                        "CloudWatchLoggingOptionUpdates": [{
                            "CloudWatchLoggingOptionId": option_id,
                            "LogStreamARNUpdate": stream_arn(case, row.expected[0]),
                        }],
                    }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the re-pointing update must be served, got {status} {answered}"
                );
            }
            Pointed::ByAnAdd => {
                let (status, answered) = call(
                    &router,
                    "AddApplicationCloudWatchLoggingOption",
                    &json!({
                        "ApplicationName": case,
                        "CurrentApplicationVersionId": 1,
                        "CloudWatchLoggingOption": {
                            "LogStreamARN": stream_arn(case, row.expected[0]),
                        },
                    }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the added option must be served, got {status} {answered}"
                );
            }
        }

        start_and_await_running(&router, case, case).await;

        for stream in row.expected {
            let held = await_events_carrying(&router, case, stream, RUNNING_LINE, 1).await;
            let running: Vec<&String> = held
                .iter()
                .filter(|message| message.contains(RUNNING_LINE))
                .collect();
            assert_eq!(
                running.len(),
                1,
                "case {case:?}: expected one {RUNNING_LINE:?} line in {stream:?}, got {held:?}"
            );
            let event: Value = serde_json::from_str(running[0]).unwrap_or_else(|error| {
                panic!("case {case:?}: a log event is a JSON document ({error}), got {running:?}")
            });
            assert_eq!(
                event["applicationARN"].as_str(),
                Some(
                    format!("arn:aws:kinesisanalytics:{REGION}:{ACCOUNT}:application/{case}")
                        .as_str()
                ),
                "case {case:?}: the line names the application it is about, got {event}"
            );
            assert_eq!(
                event["messageType"].as_str(),
                Some("INFO"),
                "case {case:?}: a job lifecycle line is reported at INFO, got {event}"
            );
            // The line is about the run: it names a job id, and the submission line that
            // precedes it names the SAME one.
            let message = event["message"].as_str().unwrap_or_default().to_string();
            let job_id = message
                .split_once('(')
                .and_then(|(_, rest)| rest.split_once(')'))
                .map(|(id, _)| id.to_string())
                .unwrap_or_default();
            assert_eq!(
                job_id.len(),
                32,
                "case {case:?}: the line names the run's own job id, got {message:?}"
            );
            assert!(
                held.iter()
                    .any(|held| held.contains(&format!("Received JobGraph submission {job_id}"))),
                "case {case:?}: the run's submission is published too, got {held:?}"
            );
        }

        for stream in row.silent {
            let held = events_in(&router, case, stream).await;
            assert!(
                held.is_empty(),
                "case {case:?}: {stream:?} is not the stream the option names, got {held:?}"
            );
        }
    }
}

/// An application whose option is re-pointed WHILE it runs publishes the restarted job into
/// the new stream, and the stream it was re-pointed away from gains nothing more.
#[tokio::test]
async fn re_pointing_a_running_application_moves_its_job_lines_to_the_new_stream() {
    let case = "logs-job-moved";
    let router = router_with_logs();
    create_log_destinations(&router, case, &["before", "after"]).await;
    create_application(&router, case, &create_body(case, &["before"], None)).await;
    start_and_await_running(&router, case, case).await;
    let first_run = await_events_carrying(&router, case, "before", RUNNING_LINE, 1).await;
    assert_eq!(
        first_run
            .iter()
            .filter(|message| message.contains(RUNNING_LINE))
            .count(),
        1,
        "case {case:?}: the first run is published where the option then pointed, got \
         {first_run:?}"
    );

    let options = described_options(&router, case, case).await;
    let (option_id, _) = options
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the created option"));
    let (status, answered) = call(
        &router,
        "UpdateApplication",
        &json!({
            "ApplicationName": case,
            "ConditionalToken": describe_application(&router, case, case).await["ConditionalToken"],
            "CloudWatchLoggingOptionUpdates": [{
                "CloudWatchLoggingOptionId": option_id,
                "LogStreamARNUpdate": stream_arn(case, "after"),
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the re-pointing update must be served, got {status} {answered}"
    );
    await_application_status(&router, case, case, "RUNNING").await;

    // The restart cancels the job that was running and runs a new one, both in the stream the
    // option now names.
    let restarted = await_events_carrying(&router, case, "after", RUNNING_LINE, 1).await;
    assert!(
        restarted.iter().any(|message| message.contains(CANCELED_LINE))
            && restarted.iter().any(|message| message.contains(RUNNING_LINE)),
        "case {case:?}: the restart is published in the stream the option now names, got \
         {restarted:?}"
    );
    assert_eq!(
        events_in(&router, case, "before").await,
        first_run,
        "case {case:?}: the stream the option was re-pointed away from gains nothing"
    );
}

/// Stopping a running application reports its job cancelled, naming the run that was going.
#[tokio::test]
async fn stopping_a_running_application_publishes_its_job_cancellation() {
    let case = "logs-job-stopped";
    let router = router_with_logs();
    create_log_destinations(&router, case, &["lifecycle"]).await;
    create_application(&router, case, &create_body(case, &["lifecycle"], None)).await;
    start_and_await_running(&router, case, case).await;
    let running = await_events_carrying(&router, case, "lifecycle", RUNNING_LINE, 1).await;
    let started = running
        .iter()
        .find(|message| message.contains(RUNNING_LINE))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the run's line, got {running:?}"));

    let (status, answered) = call(
        &router,
        "StopApplication",
        &json!({"ApplicationName": case}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StopApplication must be served, got {status} {answered}"
    );
    await_application_status(&router, case, case, "READY").await;

    let held = await_events_carrying(&router, case, "lifecycle", CANCELED_LINE, 1).await;
    let canceled = held
        .iter()
        .find(|message| message.contains(CANCELED_LINE))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the cancellation, got {held:?}"));
    // The cancellation is about the run that was going, so it names the same job id.
    let job_id = |message: &str| {
        message
            .split_once('(')
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(id, _)| id.to_string())
            .unwrap_or_default()
    };
    assert_eq!(
        job_id(&canceled),
        job_id(&started),
        "case {case:?}: the cancellation names the run it ended, got {canceled:?} after \
         {started:?}"
    );
}

/// Start a companion application monitored at the service's own verbosity in the SAME
/// emulator, and wait for ITS job line.
///
/// The positive condition a row expecting NO line waits for: the companion's transition is
/// started after the row's own, so once the companion's line is in its stream the hand-over
/// of the row's transition has already run and the row reads its stream after the writes
/// rather than before them. Nothing here waits a fixed time.
async fn await_publishing_has_happened(router: &MultiServiceRouter, case: &str) {
    let companion = format!("{case}-companion");
    create_log_destinations(router, &companion, &["published"]).await;
    create_application(
        router,
        &companion,
        &create_body(&companion, &["published"], None),
    )
    .await;
    start_and_await_running(router, &companion, &companion).await;
    let held = await_events_carrying(router, &companion, "published", RUNNING_LINE, 1).await;
    assert!(
        held.iter().any(|message| message.contains(RUNNING_LINE)),
        "case {case:?}: the companion's own run must be published, got {held:?}"
    );
}

/// What an application publishes turns on the verbosity it is monitored at and on there
/// being a stream at all: a job lifecycle line is an INFO line, so an application monitored
/// at a coarser level publishes none of it, and one monitored through no option publishes
/// nowhere — and both still run.
#[tokio::test]
async fn the_verbosity_in_force_decides_whether_the_job_lines_are_published() {
    // The `LogLevel` enum, every value of it
    // (`smithy_query(query="shape",shape="LogLevel")`), paired with whether a line of INFO is
    // published at that verbosity; `None` is an application whose create named no monitoring
    // configuration at all, which runs at the service's own default.
    let rows: [(&str, Option<&str>, bool); 5] = [
        ("logs-level-debug", Some("DEBUG"), true),
        ("logs-level-info", Some("INFO"), true),
        ("logs-level-warn", Some("WARN"), false),
        ("logs-level-error", Some("ERROR"), false),
        ("logs-level-default", None, true),
    ];
    for (case, log_level, published) in rows {
        let router = router_with_logs();
        create_log_destinations(&router, case, &["monitored"]).await;
        create_application(&router, case, &create_body(case, &["monitored"], log_level)).await;
        start_and_await_running(&router, case, case).await;
        // A row that expects the lines waits for the CONDITION; one that expects none waits
        // for the companion's lines instead and then reads its own stream once, so no row
        // waits out a deadline for something that is never coming.
        let held = if published {
            await_events_carrying(&router, case, "monitored", RUNNING_LINE, 1).await
        } else {
            await_publishing_has_happened(&router, case).await;
            events_in(&router, case, "monitored").await
        };
        assert_eq!(
            held.iter().any(|message| message.contains(RUNNING_LINE)),
            published,
            "case {case:?}: at {log_level:?} the INFO lines must be published={published}, got \
             {held:?}"
        );
    }

    // An application monitored through no option at all: nothing is published, and the
    // application still reaches RUNNING.
    let case = "logs-level-unmonitored";
    let router = router_with_logs();
    create_log_destinations(&router, case, &["nobody-points-here"]).await;
    create_application(&router, case, &create_body(case, &[], None)).await;
    start_and_await_running(&router, case, case).await;
    await_publishing_has_happened(&router, case).await;
    let held = events_in(&router, case, "nobody-points-here").await;
    assert!(
        held.is_empty(),
        "case {case:?}: an unmonitored application publishes nowhere, got {held:?}"
    );
}

/// One row of the ARN table: the case's name, the value, and the destination it names.
type ArnRow = (&'static str, String, Option<(&'static str, String, &'static str)>);

/// The destination a `LogStreamARN` names: both the Region and the group-and-stream pair,
/// and nothing at all for a value that names no log stream.
#[test]
fn a_log_stream_arn_resolves_its_region_group_and_stream_and_nothing_else_does() {
    let longest_group = "g".repeat(512);
    let past_the_group_bound = "g".repeat(513);
    let rows: [ArnRow; 8] = [
        (
            "a log stream of a group",
            format!("arn:aws:logs:us-east-1:{ACCOUNT}:log-group:/aws/kda/one:log-stream:errors"),
            Some(("us-east-1", "/aws/kda/one".to_string(), "errors")),
        ),
        (
            "a log stream in another Region and partition",
            format!(
                "arn:aws-us-gov:logs:us-gov-west-1:{ACCOUNT}:log-group:gov:log-stream:operator"
            ),
            Some(("us-gov-west-1", "gov".to_string(), "operator")),
        ),
        (
            "the longest group name CloudWatch Logs holds",
            format!("arn:aws:logs:eu-west-2:{ACCOUNT}:log-group:{longest_group}:log-stream:s"),
            Some(("eu-west-2", longest_group.clone(), "s")),
        ),
        (
            "a group name past that bound",
            format!(
                "arn:aws:logs:eu-west-2:{ACCOUNT}:log-group:{past_the_group_bound}:log-stream:s"
            ),
            None,
        ),
        (
            "the log GROUP, which names no stream to write into",
            format!("arn:aws:logs:us-east-1:{ACCOUNT}:log-group:/aws/kda/one"),
            None,
        ),
        (
            "a log stream with no name",
            format!("arn:aws:logs:us-east-1:{ACCOUNT}:log-group:/aws/kda/one:log-stream:"),
            None,
        ),
        (
            "a resource of another service",
            format!("arn:aws:firehose:us-east-1:{ACCOUNT}:deliverystream/one"),
            None,
        ),
        ("not an ARN at all", "errors".to_string(), None),
    ];
    for (case, arn, expected) in rows {
        let resolved = log_stream_reference(&arn);
        let expected = expected
            .map(|(region, group, stream)| (region.to_string(), group, stream.to_string()));
        assert_eq!(
            resolved, expected,
            "case {case:?}: expected {expected:?} for {arn:?}, got {resolved:?}"
        );
    }
}
