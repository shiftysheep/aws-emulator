// SPDX-License-Identifier: CC0-1.0

//! What a Spark session's DRIVER leaves in the CloudWatch Logs group its monitoring
//! configuration names, read back the way a client reads it: over the same router the emulator
//! boots, with CloudWatch Logs mounted beside Athena on ONE engine, so what is asserted is what
//! `DescribeLogStreams` and `FilterLogEvents` really answer for the group the session was
//! started with.
//!
//! THE RULE UNDER TEST: a session whose `MonitoringConfiguration` enables CloudWatch logging
//! for a named log group delivers its driver's console output INTO that group — in the streams
//! `<LogStreamNamePrefix>/workgroups/<workgroup>/sessions/<session id>/SPARK_DRIVER/stdout`
//! and `.../stderr`, each event a JSON object carrying the line under `log` — and the group it
//! delivers to is the one the configuration named when the session was STARTED, so a workgroup
//! whose default logging is moved afterwards moves nothing for a session already running. A
//! configuration that does not enable CloudWatch logging, or that names no group, delivers
//! nothing, and a delivery changes nothing about the group itself, its encryption key included.
//!
//! The rows differ along what the rule generalises over: the stream prefix (none, one ending in
//! a hyphen, a nested one), which log types the configuration asks for, whether the
//! configuration came from the start or from the workgroup's own default, the workgroup the
//! session runs in, and whether the group holds a customer managed key.
//!
//! Nothing here waits for a fixed span: every wait POLLS for the condition it is waiting on
//! under a deadline far above the span the delivery is due after, so a loaded host cannot turn
//! a slow delivery into a failure.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    APACHE_SPARK_ENGINE_VERSION, CALCULATION_STATE_COMPLETED, CALCULATION_STATE_FAILED,
    DRIVER_STDERR_LOG_TYPE, DRIVER_STDOUT_LOG_TYPE, LOG_RECORD_LINE_MEMBER,
    LOG_RECORD_STREAM_MEMBER, PYSPARK_ENGINE_VERSION, SPARK_DRIVER_WORKER_TYPE,
    SPARK_LOGGER_PACKAGE, SPARK_LOG_LEVEL_INFO,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{athena_request, aws_json_request, ACCOUNT_ACCESS_KEY_ID};

/// The Region every request below is signed for and addressed to, which is the Region the
/// shared harness signs for (`crate::harness::SIGNING_REGION`).
const REGION: &str = "us-east-1";

/// The execution role the Spark workgroups below access user resources through, inside the
/// modelled `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// Where those workgroups write their results, which is the working directory their sessions
/// run under.
const OUTPUT_LOCATION: &str = "s3://athena-results/session-driver-logs/";

/// How long a poll for a delivery keeps looking, and how long it waits between looks.
///
/// The deadline is far above the span a session's resources — and so its driver's first output
/// — are due after (`state::SESSION_CREATION`), so the CONDITION is what is waited on rather
/// than a span of the host's own speed.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 1_200;

/// Athena and CloudWatch Logs — and KMS, for the row whose group holds a customer managed key
/// — mounted on ONE shared engine: a session's driver output is delivered through CloudWatch
/// Logs' own ingest path, so what a client reads back is what that service holds.
struct Pairing {
    router: MultiServiceRouter,
}

impl Pairing {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        crate::results_bucket::hold_results_bucket(&engine, OUTPUT_LOCATION);
        router.register_service(
            service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// The status and parsed body of one dispatched request.
    async fn answer(&self, request: http::Request<bytes::Bytes>) -> (u16, Value) {
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One awsJson1_1 call to the service signing as `service` under `prefix`.
    ///
    /// The request is built by the shared harness ([`crate::harness::aws_json_request`]), which
    /// is the one builder of that front door for this whole test binary — so the signing and
    /// credential shape of a call to another service is spelled once rather than per suite.
    async fn json(&self, service: &str, prefix: &str, operation: &str, body: &Value) -> (u16, Value) {
        self.answer(aws_json_request(service, prefix, operation, body))
            .await
    }

    /// One Athena call that must answer 200. Athena speaks `restJson1`, so its request is built
    /// by the shared harness, which holds this service's route table (`crate::harness`).
    async fn athena(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, payload) = self
            .answer(athena_request(ACCOUNT_ACCESS_KEY_ID, operation, &body))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must answer 200, got {status} with {payload}"
        );
        payload
    }

    /// One CloudWatch Logs call that must answer 200.
    async fn logs(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, payload) = self.json("logs", "Logs_20140328", operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} {body} must answer 200, got {status} with {payload}"
        );
        payload
    }

    /// A customer managed key carrying `policy`, answering its ARN.
    async fn created_key(&self, case: &str, policy: &str) -> String {
        let (status, payload) = self
            .json(
                "kms",
                "TrentService",
                "CreateKey",
                &json!({ "Policy": policy, "BypassPolicyLockoutSafetyCheck": true }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateKey must answer 200, got {status} with {payload}"
        );
        payload["KeyMetadata"]["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a created key carries an Arn, got {payload}"))
            .to_string()
    }

    /// Hold the log group `name`, optionally under `kms_key_id` — the group a client creates
    /// before it points a session at it.
    async fn given_log_group(&self, case: &str, name: &str, kms_key_id: Option<&str>) {
        let mut body = json!({ "logGroupName": name });
        if let (Some(body), Some(key)) = (body.as_object_mut(), kms_key_id) {
            body.insert("kmsKeyId".to_string(), json!(key));
        }
        self.logs(case, "CreateLogGroup", &body).await;
    }

    /// Create a Spark enabled workgroup on `engine_version`, with `monitoring` as its own
    /// default monitoring configuration where the row gives one.
    async fn given_spark_work_group(
        &self,
        case: &str,
        name: &str,
        engine_version: &str,
        monitoring: Option<Value>,
    ) {
        let mut configuration = json!({
            "EngineVersion": { "SelectedEngineVersion": engine_version },
            "ExecutionRole": EXECUTION_ROLE,
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
            // A workgroup that ENFORCES its configuration owns its sessions' log destination
            // and refuses a start that states one of its own, so a suite whose rows state the
            // configuration on the START creates the workgroup the way the documented
            // monitoring setup does: not enforcing.
            "EnforceWorkGroupConfiguration": false,
        });
        if let (Some(configuration), Some(monitoring)) =
            (configuration.as_object_mut(), monitoring)
        {
            configuration.insert("MonitoringConfiguration".to_string(), monitoring);
        }
        self.athena(
            case,
            "CreateWorkGroup",
            json!({ "Name": name, "Configuration": configuration }),
        )
        .await;
    }

    /// Start one session in `work_group`, carrying `monitoring` where the row names one on the
    /// start itself, and answer its `SessionId`.
    async fn started_session(
        &self,
        case: &str,
        work_group: &str,
        monitoring: Option<Value>,
    ) -> String {
        let mut body = json!({
            "WorkGroup": work_group,
            "EngineConfiguration": { "CoordinatorDpuSize": 1, "MaxConcurrentDpus": 4 },
        });
        if let (Some(body), Some(monitoring)) = (body.as_object_mut(), monitoring) {
            body.insert("MonitoringConfiguration".to_string(), monitoring);
        }
        let started = self.athena(case, "StartSession", body).await;
        started["SessionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a start answers a SessionId, got {started}"))
            .to_string()
    }

    /// Every stream `group` holds whose name starts with `prefix`, in the order CloudWatch Logs
    /// reports them — or every stream it holds at all, for an empty prefix.
    async fn streams(&self, case: &str, group: &str, prefix: &str) -> Vec<String> {
        let mut body = json!({ "logGroupName": group });
        if let (Some(body), false) = (body.as_object_mut(), prefix.is_empty()) {
            body.insert("logStreamNamePrefix".to_string(), json!(prefix));
        }
        let page = self.logs(case, "DescribeLogStreams", &body).await;
        page["logStreams"]
            .as_array()
            .map(|streams| {
                streams
                    .iter()
                    .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Poll until `group` holds at least `wanted` streams under `prefix`, answering them.
    ///
    /// A stream is OPENED before the lines that filled it are put, so a count of streams says
    /// nothing about the events in them: a caller that needs the lines waits on
    /// [`Self::awaited_events_in`] instead.
    async fn awaited_streams(
        &self,
        case: &str,
        group: &str,
        prefix: &str,
        wanted: usize,
    ) -> Vec<String> {
        let mut last = Vec::new();
        for _ in 0..POLL_LOOKS {
            last = self.streams(case, group, prefix).await;
            if last.len() >= wanted {
                return last;
            }
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
        panic!(
            "case {case:?}: expected at least {wanted} stream(s) under {prefix:?} of {group}, \
             last read {last:?}"
        )
    }

    /// Poll until every stream of `wanted` carries at least one event under `prefix` of
    /// `group`, answering every event the group then holds there.
    ///
    /// The CONDITION the delivery is waited on: a stream exists from the moment it is opened,
    /// so what tells a finished delivery from one still in flight is the events in it.
    async fn awaited_events_in(
        &self,
        case: &str,
        group: &str,
        prefix: &str,
        wanted: &[String],
    ) -> Vec<(String, String)> {
        let mut last = Vec::new();
        for _ in 0..POLL_LOOKS {
            last = self.events(case, group, prefix).await;
            if wanted
                .iter()
                .all(|stream| last.iter().any(|(held, _)| held == stream))
            {
                return last;
            }
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
        panic!(
            "case {case:?}: expected an event in each of {wanted:?} under {prefix:?} of {group}, \
             last read {last:?}"
        )
    }

    /// The `(stream, message)` of every event `group` holds under `prefix`.
    async fn events(&self, case: &str, group: &str, prefix: &str) -> Vec<(String, String)> {
        let page = self
            .logs(
                case,
                "FilterLogEvents",
                &json!({ "logGroupName": group, "logStreamNamePrefix": prefix }),
            )
            .await;
        page["events"]
            .as_array()
            .map(|events| {
                events
                    .iter()
                    .filter_map(|event| {
                        Some((
                            event["logStreamName"].as_str()?.to_string(),
                            event["message"].as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Poll until some event `group` holds under `prefix` carries `line` under its `log`
    /// member, answering the stream it was delivered to.
    async fn awaited_line(&self, case: &str, group: &str, prefix: &str, line: &str) -> String {
        let mut last = Vec::new();
        for _ in 0..POLL_LOOKS {
            last = self.events(case, group, prefix).await;
            for (stream, message) in &last {
                if carried_line(case, message) == line {
                    return stream.clone();
                }
            }
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
        panic!(
            "case {case:?}: expected an event carrying {line:?} under {prefix:?} of {group}, \
             last read {last:?}"
        )
    }

    /// Poll until some event `group` holds under `prefix` carries `marker` somewhere in its
    /// `log` member, answering every event the group then holds there.
    ///
    /// The CONDITION a reader of the group waits on when it keys on WHAT a record says rather
    /// than on one whole line of it ([`Self::awaited_line`] waits on a line it knows in full).
    async fn awaited_records_naming(
        &self,
        case: &str,
        group: &str,
        prefix: &str,
        marker: &str,
    ) -> Vec<(String, String)> {
        let mut last = Vec::new();
        for _ in 0..POLL_LOOKS {
            last = self.events(case, group, prefix).await;
            if last
                .iter()
                .any(|(_, message)| carried_line(case, message).contains(marker))
            {
                return last;
            }
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
        panic!(
            "case {case:?}: expected an event naming {marker:?} under {prefix:?} of {group}, \
             last read {last:?}"
        )
    }

    /// The `kmsKeyId` CloudWatch Logs reports for `group`, or `None` when it reports none.
    async fn group_key(&self, case: &str, group: &str) -> Option<String> {
        let page = self
            .logs(
                case,
                "DescribeLogGroups",
                &json!({ "logGroupNamePrefix": group }),
            )
            .await;
        page["logGroups"][0]
            .get("kmsKeyId")
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// Submit `code` into `session_id` and answer its `CalculationExecutionId`.
    async fn submitted(&self, case: &str, session_id: &str, code: &str) -> String {
        let submitted = self
            .athena(
                case,
                "StartCalculationExecution",
                json!({ "SessionId": session_id, "CodeBlock": code }),
            )
            .await;
        submitted["CalculationExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a submission answers an id, got {submitted}")
            })
            .to_string()
    }

    /// Poll the calculation `id` until it reports `wanted`.
    async fn settled_in(&self, case: &str, id: &str, wanted: &str) {
        let mut last = Value::Null;
        for _ in 0..POLL_LOOKS {
            last = self
                .athena(
                    case,
                    "GetCalculationExecution",
                    json!({ "CalculationExecutionId": id }),
                )
                .await;
            if last["Status"]["State"].as_str() == Some(wanted) {
                return;
            }
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
        panic!("case {case:?}: the calculation {id} never reported {wanted:?}, last read {last:?}");
    }
}

/// The line one delivered event carries: every event is a JSON object whose `log` member is the
/// container's line, which is what a client reading the group reads.
fn carried_line(case: &str, message: &str) -> String {
    let line = carried_member(case, message, LOG_RECORD_LINE_MEMBER);
    assert!(
        !line.trim().is_empty(),
        "case {case:?}: an event's line is never empty, got {message:?}"
    );
    line
}

/// The value one delivered event carries under `member`.
fn carried_member(case: &str, message: &str, member: &str) -> String {
    let parsed: Value = serde_json::from_str(message).unwrap_or_else(|error| {
        panic!("case {case:?}: every event must be a JSON object, got {message:?} ({error})")
    });
    parsed[member]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: every event carries a {member}, got {message:?}")
        })
        .to_string()
}

/// The stream `log_type` of one session's driver is delivered to, as the recorded keying names
/// it: `<prefix>/workgroups/<workgroup>/sessions/<session id>/SPARK_DRIVER/<log type>`.
///
/// Spelled out here rather than read off the service's own reading of it: what is under test IS
/// the name a client finds the session's driver output under.
fn driver_stream(prefix: Option<&str>, work_group: &str, session_id: &str, log_type: &str) -> String {
    let keyed =
        format!("workgroups/{work_group}/sessions/{session_id}/{SPARK_DRIVER_WORKER_TYPE}/{log_type}");
    match prefix {
        Some(prefix) => format!("{prefix}/{keyed}"),
        None => keyed,
    }
}

/// The prefix a client tails one session's whole driver output under: everything above the
/// console stream's own segment.
fn session_prefix(prefix: Option<&str>, work_group: &str, session_id: &str) -> String {
    let keyed = format!("workgroups/{work_group}/sessions/{session_id}/{SPARK_DRIVER_WORKER_TYPE}/");
    match prefix {
        Some(prefix) => format!("{prefix}/{keyed}"),
        None => keyed,
    }
}

/// A key policy granting CloudWatch Logs the encryption operations for the account's log
/// groups, beside the statement that keeps the key manageable by its account — what lets a
/// group's `kmsKeyId` be associated at all.
fn logs_key_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "Enable IAM User Permissions",
                "Effect": "Allow",
                "Principal": { "AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id()) },
                "Action": "kms:*",
                "Resource": "*",
            },
            {
                "Effect": "Allow",
                "Principal": { "Service": "logs.amazonaws.com" },
                "Action": [
                    "kms:Encrypt*",
                    "kms:Decrypt*",
                    "kms:ReEncrypt*",
                    "kms:GenerateDataKey*",
                    "kms:Describe*",
                ],
                "Resource": "*",
                "Condition": { "ArnLike": { "kms:EncryptionContext:aws:logs:arn": format!(
                    "arn:aws:logs:{REGION}:{}:log-group:*",
                    engine::emulator_account_id()
                ) } },
            },
        ],
    })
    .to_string()
}

/// One row of [`a_started_session_delivers_its_driver_output_to_the_group_it_names`].
struct Row {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The workgroup the session runs in.
    work_group: &'static str,
    /// The engine version that workgroup selected: either Spark line starts a session.
    engine_version: &'static str,
    /// The log group the configuration names.
    log_group: &'static str,
    /// The `LogStreamNamePrefix` the configuration names, if any.
    prefix: Option<&'static str>,
    /// Whether the group is created under a customer managed key.
    customer_key: bool,
    /// Whether `Enabled` is set, which is what asks for delivery at all.
    enabled: bool,
    /// The `LogTypes` the configuration names, if any.
    log_types: Option<fn() -> Value>,
    /// Whether the configuration travels on the START rather than as the workgroup's default.
    on_the_start: bool,
    /// The console streams this row's session must deliver.
    delivered: &'static [&'static str],
}

/// The `LogTypes` of a configuration asking for the driver's standard error alone.
fn stderr_only() -> Value {
    json!({ SPARK_DRIVER_WORKER_TYPE: [DRIVER_STDERR_LOG_TYPE] })
}

/// RULE: a session whose monitoring configuration enables CloudWatch logging for a named group
/// delivers its driver's console output into THAT group, in the streams keyed by the prefix,
/// the workgroup, the session and the console stream, each event a JSON object carrying its
/// line under `log` — and a configuration that enables nothing delivers nothing.
#[tokio::test]
async fn a_started_session_delivers_its_driver_output_to_the_group_it_names() {
    let rows: &[Row] = &[
        Row {
            case: "no prefix: the streams are keyed by the session alone",
            work_group: "drivers-no-prefix",
            engine_version: PYSPARK_ENGINE_VERSION,
            log_group: "/aws/athena/no-prefix",
            prefix: None,
            customer_key: false,
            enabled: true,
            log_types: None,
            on_the_start: true,
            delivered: &[DRIVER_STDOUT_LOG_TYPE, DRIVER_STDERR_LOG_TYPE],
        },
        Row {
            case: "a prefix ending in a hyphen, a group holding a customer managed key",
            work_group: "drivers-prefixed",
            engine_version: APACHE_SPARK_ENGINE_VERSION,
            log_group: "/aws/athena/sessions",
            prefix: Some("drv-"),
            customer_key: true,
            enabled: true,
            log_types: None,
            on_the_start: true,
            delivered: &[DRIVER_STDOUT_LOG_TYPE, DRIVER_STDERR_LOG_TYPE],
        },
        Row {
            case: "a nested prefix, configured as the workgroup's own default",
            work_group: "drivers.by-workgroup",
            engine_version: PYSPARK_ENGINE_VERSION,
            log_group: "/aws/athena/by-workgroup",
            prefix: Some("notebooks/eu"),
            customer_key: false,
            enabled: true,
            log_types: None,
            on_the_start: false,
            delivered: &[DRIVER_STDOUT_LOG_TYPE, DRIVER_STDERR_LOG_TYPE],
        },
        Row {
            case: "only the driver's standard error asked for",
            work_group: "drivers-stderr-only",
            engine_version: APACHE_SPARK_ENGINE_VERSION,
            log_group: "/aws/athena/stderr-only",
            prefix: Some("err-"),
            customer_key: false,
            enabled: true,
            log_types: Some(stderr_only),
            on_the_start: true,
            delivered: &[DRIVER_STDERR_LOG_TYPE],
        },
        Row {
            case: "a configuration that does not enable CloudWatch logging",
            work_group: "drivers-disabled",
            engine_version: PYSPARK_ENGINE_VERSION,
            log_group: "/aws/athena/disabled",
            prefix: Some("off-"),
            customer_key: false,
            enabled: false,
            log_types: None,
            on_the_start: true,
            delivered: &[],
        },
    ];

    let aws = Pairing::new();
    // Every row's session is started FIRST and asserted afterwards: a driver's first output is
    // owed at the instant the session's resources are, so the waits below overlap instead of
    // one row's wait following another's.
    let mut started: Vec<(String, Option<String>)> = Vec::new();
    for row in rows {
        let case = row.case;
        let key = if row.customer_key {
            Some(aws.created_key(case, &logs_key_policy()).await)
        } else {
            None
        };
        aws.given_log_group(case, row.log_group, key.as_deref())
            .await;
        let mut cloud_watch = json!({
            "Enabled": row.enabled,
            "LogGroup": row.log_group,
        });
        if let (Some(configured), Some(prefix)) = (cloud_watch.as_object_mut(), row.prefix) {
            configured.insert("LogStreamNamePrefix".to_string(), json!(prefix));
        }
        if let (Some(configured), Some(log_types)) = (cloud_watch.as_object_mut(), row.log_types) {
            configured.insert("LogTypes".to_string(), log_types());
        }
        let monitoring = json!({ "CloudWatchLoggingConfiguration": cloud_watch });
        let on_the_work_group = (!row.on_the_start).then(|| monitoring.clone());
        aws.given_spark_work_group(case, row.work_group, row.engine_version, on_the_work_group)
            .await;
        let session = aws
            .started_session(
                case,
                row.work_group,
                row.on_the_start.then_some(monitoring),
            )
            .await;
        started.push((session, key));
    }

    for (row, (session, key)) in rows.iter().zip(started.iter()) {
        let case = row.case;
        let prefix = session_prefix(row.prefix, row.work_group, session);
        if row.delivered.is_empty() {
            // Every other row's delivery has already been observed by the time this one is
            // asserted, and all of them were owed at the same instant — so a group that is
            // still empty here is one nothing is ever delivered to. The group is this row's
            // own, so nothing else writes into it either.
            let any = aws.streams(case, row.log_group, "").await;
            assert!(
                any.is_empty(),
                "case {case:?}: a session that asked for no CloudWatch logging delivers nothing, \
                 got the stream(s) {any:?}"
            );
            continue;
        }

        let expected: Vec<String> = row
            .delivered
            .iter()
            .map(|log_type| driver_stream(row.prefix, row.work_group, session, log_type))
            .collect();
        // Every stream the configuration asked for carries output of its own: a stream is
        // opened because there is a line to put in it, so the delivery is waited on by the
        // EVENTS rather than by the streams.
        let events = aws
            .awaited_events_in(case, row.log_group, &prefix, &expected)
            .await;
        let held = aws.streams(case, row.log_group, &prefix).await;
        for stream in &expected {
            assert!(
                held.contains(stream),
                "case {case:?}: expected the stream {stream:?} in {}, got {held:?}",
                row.log_group
            );
        }
        // A stream the configuration did not ask for is not created: `LogTypes` is what is
        // published, so a row asking for one stream leaves the other absent.
        for log_type in [DRIVER_STDOUT_LOG_TYPE, DRIVER_STDERR_LOG_TYPE] {
            if row.delivered.contains(&log_type) {
                continue;
            }
            let absent = driver_stream(row.prefix, row.work_group, session, log_type);
            assert!(
                !held.contains(&absent),
                "case {case:?}: {log_type} was not asked for, so {absent:?} must not be there, \
                 got {held:?}"
            );
        }
        // The streams the group holds under this session's prefix are the session's own and
        // nothing besides, which is how a reader tells one session's driver output from
        // another's.
        for stream in &held {
            assert!(
                expected.contains(stream),
                "case {case:?}: expected only this session's driver streams under {prefix:?}, \
                 got {stream:?}"
            );
            assert!(
                stream.contains(session.as_str()),
                "case {case:?}: every driver stream names its session, got {stream:?}"
            );
        }

        // And every event in them is a JSON object carrying a non-empty line, in a stream the
        // configuration asked for.
        assert!(
            !events.is_empty(),
            "case {case:?}: expected the session's driver output in {}, got no event at all",
            row.log_group
        );
        for (stream, message) in &events {
            carried_line(case, message);
            assert!(
                expected.contains(stream),
                "case {case:?}: an event was delivered to {stream:?}, which was not asked for"
            );
            // The record names the console stream that wrote the line, which is the stream it
            // was delivered to.
            let named = carried_member(case, message, LOG_RECORD_STREAM_MEMBER);
            assert!(
                stream.ends_with(&format!("/{named}")),
                "case {case:?}: an event in {stream:?} names the stream {named:?}"
            );
        }
        // Delivering into a group changes nothing about the group itself: the key it was
        // created with is the key it still reports.
        let reported = aws.group_key(case, row.log_group).await;
        assert_eq!(
            reported.as_deref(),
            key.as_deref(),
            "case {case:?}: the group must still report the key it was created with, got \
             {reported:?}"
        );
    }
}

/// RULE: the group a session delivers to is the one its configuration named when the session
/// was STARTED — a workgroup whose default CloudWatch logging is moved to another group does
/// not move a session already running, and a session started after the move delivers only to
/// the new group.
#[tokio::test]
async fn a_running_session_keeps_the_group_it_was_started_with() {
    let case = "a workgroup whose default log group is moved between two starts";
    const WORK_GROUP: &str = "drivers-rebound";
    const BEFORE: &str = "/aws/athena/before-the-update";
    const AFTER: &str = "/aws/athena/after-the-update";
    const PREFIX: &str = "drv-";

    let aws = Pairing::new();
    aws.given_log_group(case, BEFORE, None).await;
    aws.given_log_group(case, AFTER, None).await;
    let monitoring = |group: &str| {
        json!({
            "CloudWatchLoggingConfiguration": {
                "Enabled": true,
                "LogGroup": group,
                "LogStreamNamePrefix": PREFIX,
            }
        })
    };
    aws.given_spark_work_group(case, WORK_GROUP, PYSPARK_ENGINE_VERSION, Some(monitoring(BEFORE)))
        .await;

    // The session started BEFORE the update, which the update must not move.
    let first = aws.started_session(case, WORK_GROUP, None).await;
    aws.athena(
        case,
        "UpdateWorkGroup",
        json!({
            "WorkGroup": WORK_GROUP,
            "ConfigurationUpdates": { "MonitoringConfiguration": monitoring(AFTER) },
        }),
    )
    .await;
    let reported = aws
        .athena(case, "GetWorkGroup", json!({ "WorkGroup": WORK_GROUP }))
        .await;
    assert_eq!(
        reported["WorkGroup"]["Configuration"]["MonitoringConfiguration"]
            ["CloudWatchLoggingConfiguration"]["LogGroup"]
            .as_str(),
        Some(AFTER),
        "case {case:?}: the update must move the workgroup's own default group, got {reported}"
    );
    // And the session started AFTER it, which delivers to the new group alone.
    let second = aws.started_session(case, WORK_GROUP, None).await;

    for (session, group, other) in [(&first, BEFORE, AFTER), (&second, AFTER, BEFORE)] {
        let prefix = session_prefix(Some(PREFIX), WORK_GROUP, session);
        let expected: Vec<String> = [DRIVER_STDOUT_LOG_TYPE, DRIVER_STDERR_LOG_TYPE]
            .iter()
            .map(|log_type| driver_stream(Some(PREFIX), WORK_GROUP, session, log_type))
            .collect();
        let events = aws.awaited_events_in(case, group, &prefix, &expected).await;
        assert!(
            !events.is_empty(),
            "case {case:?}: expected the driver output of {session} in {group}, got none"
        );
        let held = aws.streams(case, group, &prefix).await;
        for stream in &expected {
            assert!(
                held.contains(stream),
                "case {case:?}: the session {session} delivers to {group}, expected {stream:?}, \
                 got {held:?}"
            );
        }
        let elsewhere = aws.streams(case, other, &prefix).await;
        assert!(
            elsewhere.is_empty(),
            "case {case:?}: the session {session} writes nothing to {other}, got {elsewhere:?}"
        );
    }
}

/// RULE: what a CALCULATION submitted into a session writes on its console streams is the
/// session driver's output too, so each line reaches the driver stream of the console stream it
/// was written on, in the group the session was started with.
#[tokio::test]
async fn a_cells_own_console_output_reaches_the_sessions_driver_streams() {
    const WORK_GROUP: &str = "drivers-cells";
    const GROUP: &str = "/aws/athena/cells";
    const PREFIX: &str = "cell-";

    let aws = Pairing::new();
    aws.given_log_group("setup", GROUP, None).await;
    let monitoring = json!({
        "CloudWatchLoggingConfiguration": {
            "Enabled": true,
            "LogGroup": GROUP,
            "LogStreamNamePrefix": PREFIX,
        }
    });
    aws.given_spark_work_group("setup", WORK_GROUP, PYSPARK_ENGINE_VERSION, Some(monitoring))
        .await;
    let session = aws.started_session("setup", WORK_GROUP, None).await;
    let prefix = session_prefix(Some(PREFIX), WORK_GROUP, &session);
    // The session's own driver streams come up with its resources, which is also when the
    // session can take a calculation.
    aws.awaited_streams("setup", GROUP, &prefix, 2).await;

    // (case, the code block, the state it settles in, the console stream its line must reach,
    //  the line that stream must carry)
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "a cell that printed",
            "print('hello from the cell')",
            CALCULATION_STATE_COMPLETED,
            DRIVER_STDOUT_LOG_TYPE,
            "hello from the cell",
        ),
        (
            "a cell that wrote to its error stream",
            "import sys\nsys.stderr.write('a warning from the cell\\n')",
            CALCULATION_STATE_COMPLETED,
            DRIVER_STDERR_LOG_TYPE,
            "a warning from the cell",
        ),
    ];
    for (case, code, terminal, log_type, line) in rows {
        let id = aws.submitted(case, &session, code).await;
        aws.settled_in(case, &id, terminal).await;
        let delivered = aws.awaited_line(case, GROUP, &prefix, line).await;
        let expected = driver_stream(Some(PREFIX), WORK_GROUP, &session, log_type);
        assert_eq!(
            delivered, expected,
            "case {case:?}: expected the line {line:?} in {expected:?}, got {delivered:?}"
        );
    }

    // A cell that RAISED leaves its own traceback where a client debugging the session reads
    // it: the driver's error stream, as the cell wrote it.
    let case = "a cell that raised";
    let id = aws
        .submitted(case, &session, "raise ValueError('no such column')")
        .await;
    aws.settled_in(case, &id, CALCULATION_STATE_FAILED).await;
    let delivered = aws
        .awaited_line(case, GROUP, &prefix, "ValueError: no such column")
        .await;
    assert_eq!(
        delivered,
        driver_stream(Some(PREFIX), WORK_GROUP, &session, DRIVER_STDERR_LOG_TYPE),
        "case {case:?}: a traceback goes to the driver's error stream, got {delivered:?}"
    );
}

/// One row of [`a_sessions_driver_logs_the_spark_frameworks_own_records`].
struct EngineLoggingRow {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The workgroup this row's session runs in.
    work_group: &'static str,
    /// The group its driver output is delivered to, this row's own.
    log_group: &'static str,
    /// The stream prefix its configuration names, where it names one.
    prefix: Option<&'static str>,
    /// The engine version its workgroup selected.
    engine_version: &'static str,
    /// The Apache Spark release that version names, which a record has to report.
    release: &'static str,
}

/// RULE: the records a session's driver writes as it comes up are the Apache Spark framework's
/// OWN logging — each one a log4j record naming the `org.apache.spark` logger of the component
/// it happened in — delivered to the session's `SPARK_DRIVER` streams, so a client that tails
/// those streams and keys on the engine's loggers reads the session's start-up.
#[tokio::test]
async fn a_sessions_driver_logs_the_spark_frameworks_own_records() {
    // The rows differ along what the rule generalises over: the engine version the workgroup
    // selected (both of Athena's Spark lines, each naming a different release) and whether the
    // configuration names a stream prefix.
    let rows: &[EngineLoggingRow] = &[
        EngineLoggingRow {
            case: "a session on the Apache Spark line, its streams under a prefix",
            work_group: "engine-logging-spark",
            log_group: "/aws/athena/engine-logging-spark",
            prefix: Some("drv-"),
            engine_version: APACHE_SPARK_ENGINE_VERSION,
            release: "3.5",
        },
        EngineLoggingRow {
            case: "a session on the PySpark line, its streams under no prefix",
            work_group: "engine-logging-pyspark",
            log_group: "/aws/athena/engine-logging-pyspark",
            prefix: None,
            engine_version: PYSPARK_ENGINE_VERSION,
            release: "3",
        },
    ];

    let aws = Pairing::new();
    // Every row's session is started FIRST and asserted afterwards, so the waits below overlap
    // instead of one row's wait following another's.
    let mut started = Vec::new();
    for row in rows {
        let case = row.case;
        aws.given_log_group(case, row.log_group, None).await;
        let mut monitoring = json!({
            "CloudWatchLoggingConfiguration": {
                "Enabled": true,
                "LogGroup": row.log_group,
            }
        });
        if let (Some(configured), Some(prefix)) = (
            monitoring["CloudWatchLoggingConfiguration"].as_object_mut(),
            row.prefix,
        ) {
            configured.insert("LogStreamNamePrefix".to_string(), json!(prefix));
        }
        aws.given_spark_work_group(case, row.work_group, row.engine_version, Some(monitoring))
            .await;
        started.push(aws.started_session(case, row.work_group, None).await);
    }

    for (row, session) in rows.iter().zip(started.iter()) {
        let case = row.case;
        let prefix = session_prefix(row.prefix, row.work_group, session);
        let events = aws
            .awaited_records_naming(case, row.log_group, &prefix, SPARK_LOGGER_PACKAGE)
            .await;
        // Every record of the ENGINE's is a log4j record: stamped, levelled, and named with the
        // logger of the Spark component it happened in — and it reaches one of the session's own
        // driver streams.
        let driver_streams: Vec<String> = [DRIVER_STDOUT_LOG_TYPE, DRIVER_STDERR_LOG_TYPE]
            .iter()
            .map(|log_type| driver_stream(row.prefix, row.work_group, session, log_type))
            .collect();
        let mut engine_records = Vec::new();
        for (stream, message) in &events {
            let line = carried_line(case, message);
            if !line.contains(SPARK_LOGGER_PACKAGE) {
                continue;
            }
            assert!(
                driver_streams.contains(stream),
                "case {case:?}: an engine record was delivered to {stream:?}, which is not one \
                 of this session's driver streams {driver_streams:?}"
            );
            let logger = line
                .split_once(&format!(" {SPARK_LOG_LEVEL_INFO} "))
                .and_then(|(_, rest)| rest.split_once(": "))
                .map(|(logger, _)| logger.to_string())
                .unwrap_or_default();
            assert!(
                logger.starts_with(&format!("{SPARK_LOGGER_PACKAGE}.")),
                "case {case:?}: expected a record levelled and named with an \
                 {SPARK_LOGGER_PACKAGE} logger, got {line:?}"
            );
            engine_records.push(line);
        }
        assert!(
            !engine_records.is_empty(),
            "case {case:?}: expected the engine's own records under {prefix:?} of {}, got \
             {events:?}",
            row.log_group
        );
        // And what those records state is this session's own: the release its workgroup
        // selected, and the application the driver was submitted as.
        let whole = engine_records.join("\n");
        for stated in [
            format!("Running Spark version {}", row.release),
            format!("Submitted application: {session}"),
        ] {
            assert!(
                whole.contains(&stated),
                "case {case:?}: expected a record stating {stated:?}, got {whole:?}"
            );
        }
    }
}
