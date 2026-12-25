// SPDX-License-Identifier: CC0-1.0

//! What a Spark session's DRIVER leaves in the Amazon S3 location its monitoring configuration
//! names, read back the way a client reads it: over the same front door the emulator serves,
//! with Amazon S3 and KMS mounted beside Athena on ONE engine, so what is asserted is what
//! `ListObjectsV2`, `HeadObject` and `GetObject` really answer for the location the session was
//! started with.
//!
//! THE RULE UNDER TEST: a session started in a Spark enabled workgroup is answered CREATING and
//! the clock then advances it to IDLE — "CREATING - The session is being started, including
//! acquiring resources", "IDLE - The session is able to accept a calculation" — and a session
//! whose `MonitoringConfiguration` enables Amazon S3 log delivery for a named `LogLocation`
//! publishes its driver's console output as objects under that location, keyed
//! `<prefix>/workgroups/<workgroup>/sessions/<session id>/SPARK_DRIVER/stdout` and `.../stderr`,
//! each one stored under server-side encryption with the `KmsKey` the configuration names —
//! whichever spelling of that key it used — and under the destination bucket's own default
//! encryption where it names no key. The location is the one the configuration named when the
//! session was STARTED, so a configuration that came from the workgroup's own default publishes
//! to the workgroup's location; a configuration that does not enable S3 delivery, or that names
//! no location, publishes nothing. `GetSession` reports that same configuration back.
//!
//! The rows differ along what the rule generalises over: the prefix the location names (a nested
//! one, one without a trailing slash, the bucket alone), whether a key is named and which
//! spelling names it, whether the configuration came from the start or from the workgroup's own
//! default, the engine line the workgroup selected, and the workgroup the session runs in.
//!
//! Nothing here waits for a fixed span: every wait POLLS for the condition it is waiting on under
//! a deadline far above the span the publishing is due after, so a loaded host cannot turn a slow
//! delivery into a failure.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    APACHE_SPARK_ENGINE_VERSION, DRIVER_STDERR_LOG_TYPE, DRIVER_STDOUT_LOG_TYPE,
    PYSPARK_ENGINE_VERSION, SESSION_STATE_CREATING, SESSION_STATE_IDLE, SPARK_DRIVER_WORKER_TYPE,
    SPARK_LOGGER_PACKAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{athena_request, aws_json_request, ACCOUNT_ACCESS_KEY_ID};

/// The Region every request below is signed for and addressed to, which is the Region the shared
/// harness signs for (`crate::harness::SIGNING_REGION`) and the one the keys are resolved in.
const REGION: &str = "us-east-1";

/// The execution role the Spark workgroups below access user resources through, inside the
/// modelled `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// Where those workgroups write their results, which is the working directory their sessions run
/// under.
const OUTPUT_LOCATION: &str = "s3://athena-spark-results/sessions/";

/// The bucket every row publishes its driver logs into, left exactly as `CreateBucket` made it.
const LOG_BUCKET: &str = "athena-session-driver-logs";

/// The `ServerSideEncryption` value of KMS-managed server-side encryption, which is what a
/// configuration naming a `KmsKey` asks for.
const SSE_KMS_ALGORITHM: &str = "aws:kms";

/// The `ServerSideEncryption` value a general purpose bucket carries until a
/// `PutBucketEncryption` names another, which is what an object published under no key of its own
/// is stored with.
const SSE_S3_ALGORITHM: &str = "AES256";

/// The response header `HeadObject` reports an object's encryption under.
const SSE_HEADER: &str = "x-amz-server-side-encryption";

/// The response header it reports that encryption's KMS key under.
const SSE_KMS_KEY_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// The alias one of the rows names its key by — the second spelling `KmsKey` admits
/// (`smithy_query(query="shape",shape="S3LoggingConfiguration")`: its pattern admits a key ARN,
/// an alias ARN, an `alias/` name and a bare key id).
const KEY_ALIAS: &str = "alias/athena-session-logs-cmk";

/// How long a poll for a published object keeps looking, and how long it waits between looks.
///
/// The deadline is far above the span a session's resources — and so its driver's first output —
/// are due after (`state::SESSION_CREATION`), so the CONDITION is what is waited on rather than a
/// span of the host's own speed.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 1_200;

/// Athena, Amazon S3 and KMS mounted on ONE shared engine: a session's driver output is published
/// through the object store's own write path, so what a client reads back is what that store
/// holds.
struct Pairing {
    router: MultiServiceRouter,
}

/// What one Amazon S3 request answered: the status, the bound headers and the body as text.
struct S3Answer {
    status: u16,
    headers: smithy_server_runtime::http::HeaderMap,
    body: String,
}

impl S3Answer {
    /// The value of the response header `name`, or `None` for one the answer does not carry at
    /// all — which is the difference between an object stored under an encryption and one stored
    /// under none.
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

impl Pairing {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        crate::results_bucket::hold_results_bucket(&engine, OUTPUT_LOCATION);
        crate::results_bucket::hold_bucket(&engine, LOG_BUCKET);
        router.register_service(
            service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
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

    /// One Athena call that must answer 200. Athena speaks `restJson1`, so its request is built by
    /// the shared harness, which holds this service's route table (`crate::harness`).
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

    /// A customer managed KMS key, made with KMS's own `CreateKey`, as `(key id, key ARN)`.
    async fn created_key(&self, case: &str, description: &str) -> (String, String) {
        let (status, payload) = self
            .answer(aws_json_request(
                "kms",
                "TrentService",
                "CreateKey",
                &json!({ "Description": description }),
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateKey must answer 200, got {status} with {payload}"
        );
        let member = |name: &str| {
            payload["KeyMetadata"][name]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: CreateKey must answer {name}, got {payload}")
                })
                .to_string()
        };
        (member("KeyId"), member("Arn"))
    }

    /// An alias of `key_id`, made with KMS's own `CreateAlias`.
    async fn created_alias(&self, case: &str, alias: &str, key_id: &str) {
        let (status, payload) = self
            .answer(aws_json_request(
                "kms",
                "TrentService",
                "CreateAlias",
                &json!({ "AliasName": alias, "TargetKeyId": key_id }),
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateAlias must answer 200, got {status} with {payload}"
        );
    }

    /// One path-style request to the emulator's Amazon S3 front door.
    async fn s3(&self, method: &str, path: &str) -> S3Answer {
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("content-type", "application/xml")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=not-verified"
                ),
            )
            .body(bytes::Bytes::new())
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        S3Answer {
            status: response.status().as_u16(),
            headers: response.headers().clone(),
            body: String::from_utf8_lossy(response.body()).to_string(),
        }
    }

    /// The keys `ListObjectsV2` reports under `prefix` of [`LOG_BUCKET`].
    async fn listed_keys(&self, case: &str, prefix: &str) -> Vec<String> {
        let answer = self
            .s3("GET", &format!("/{LOG_BUCKET}?list-type=2&prefix={prefix}"))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: ListObjectsV2(s3://{LOG_BUCKET}/{prefix}) must answer 200, got {} \
             with {}",
            answer.status, answer.body
        );
        answer
            .body
            .split("<Key>")
            .skip(1)
            .filter_map(|tail| tail.split_once("</Key>"))
            .map(|(key, _)| key.to_string())
            .collect()
    }

    /// Poll until every key of `wanted` is listed under `prefix`, answering every key the bucket
    /// then holds there.
    ///
    /// The CONDITION the publishing is waited on: the objects are owed at the instant the
    /// session's resources are, so a look taken before that instant reads nothing.
    async fn awaited_keys(&self, case: &str, prefix: &str, wanted: &[String]) -> Vec<String> {
        let mut last = Vec::new();
        for _ in 0..POLL_LOOKS {
            last = self.listed_keys(case, prefix).await;
            if wanted.iter().all(|key| last.contains(key)) {
                return last;
            }
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
        panic!(
            "case {case:?}: expected each of {wanted:?} under {prefix:?} of s3://{LOG_BUCKET}, \
             last read {last:?}"
        )
    }

    /// Start one session in `work_group`, carrying `monitoring` where the row names one on the
    /// start itself, and answer its `SessionId` and the state the start reported.
    async fn started_session(
        &self,
        case: &str,
        work_group: &str,
        monitoring: Option<Value>,
    ) -> (String, String) {
        let mut body = json!({
            "WorkGroup": work_group,
            "EngineConfiguration": { "CoordinatorDpuSize": 1, "MaxConcurrentDpus": 4 },
        });
        if let (Some(body), Some(monitoring)) = (body.as_object_mut(), monitoring) {
            body.insert("MonitoringConfiguration".to_string(), monitoring);
        }
        let started = self.athena(case, "StartSession", body).await;
        let id = started["SessionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a start answers a SessionId, got {started}"))
            .to_string();
        let state = started["State"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a start answers a State, got {started}"))
            .to_string();
        (id, state)
    }

    /// Create a Spark enabled workgroup on `engine_version`, with `monitoring` as its own default
    /// monitoring configuration where the row gives one.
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
            // A workgroup that ENFORCES its configuration owns its sessions' log destination and
            // refuses a start that states one of its own, so the rows that state the
            // configuration on the START create the workgroup the documented way: not enforcing.
            "EnforceWorkGroupConfiguration": false,
        });
        if let (Some(configuration), Some(monitoring)) = (configuration.as_object_mut(), monitoring)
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

    /// The `Status.State` `GetSessionStatus` reports for `session_id`.
    async fn session_state(&self, case: &str, session_id: &str) -> String {
        let read = self
            .athena(
                case,
                "GetSessionStatus",
                json!({ "SessionId": session_id }),
            )
            .await;
        read["Status"]["State"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a status read reports a State, got {read}"))
            .to_string()
    }

    /// Poll `GetSessionStatus` until the session reports `wanted`, the way a client waits for the
    /// documented precondition of submitting a calculation.
    async fn awaited_session_state(&self, case: &str, session_id: &str, wanted: &str) {
        let mut last = String::new();
        for _ in 0..POLL_LOOKS {
            last = self.session_state(case, session_id).await;
            if last == wanted {
                return;
            }
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
        panic!("case {case:?}: the session {session_id} still reports {last:?}, not {wanted:?}");
    }
}

/// An `S3LoggingConfiguration` enabling delivery to `log_location`, under `kms_key` where the row
/// names one.
fn s3_logging(enabled: bool, log_location: Option<&str>, kms_key: Option<&str>) -> Value {
    let mut configuration = json!({ "Enabled": enabled });
    if let Some(log_location) = log_location {
        configuration["LogLocation"] = json!(log_location);
    }
    if let Some(kms_key) = kms_key {
        configuration["KmsKey"] = json!(kms_key);
    }
    json!({ "S3LoggingConfiguration": configuration })
}

/// What the published objects of one row must report: the algorithm, and the KMS key where that
/// algorithm has one — each `None` for a header the answer must not carry at all.
#[derive(Debug, Clone)]
struct Reported {
    algorithm: Option<String>,
    key: Option<String>,
}

/// One row of the publishing table: what it is, the workgroup it runs in, the monitoring
/// configuration its START carries (`None` for a row whose workgroup configures it), the key
/// prefix its objects must land under, and what a read of each must report.
struct Row {
    case: &'static str,
    work_group: &'static str,
    monitoring: Option<Value>,
    prefix: &'static str,
    expected: Reported,
}

/// A started session settles at IDLE and its driver's console output is published under the
/// Amazon S3 location its monitoring configuration named, encrypted as that configuration asked.
#[tokio::test]
async fn a_sessions_driver_log_objects_land_under_the_location_its_configuration_named() {
    let pairing = Pairing::new();
    let (key_id, key_arn) = pairing.created_key("setup", "the key the rows name").await;
    pairing.created_alias("setup", KEY_ALIAS, &key_id).await;
    // A SECOND key, so nothing below is keyed to one value: the workgroup-configured row names it.
    let (_, other_key_arn) = pairing.created_key("setup", "a second key").await;

    pairing
        .given_spark_work_group("setup", "spark-start", APACHE_SPARK_ENGINE_VERSION, None)
        .await;
    pairing
        .given_spark_work_group("setup", "spark-second", PYSPARK_ENGINE_VERSION, None)
        .await;
    // The workgroup that configures the delivery itself, which is what a session started with no
    // monitoring configuration of its own runs under.
    pairing
        .given_spark_work_group(
            "setup",
            "spark-configured",
            APACHE_SPARK_ENGINE_VERSION,
            Some(s3_logging(
                true,
                Some(&format!("s3://{LOG_BUCKET}/by-work-group/")),
                Some(&other_key_arn),
            )),
        )
        .await;

    let under_the_key = Reported {
        algorithm: Some(SSE_KMS_ALGORITHM.to_string()),
        key: Some(key_arn.clone()),
    };

    // The rows differ along the prefix the location names, which spelling names the key, where the
    // configuration came from, the engine line and the workgroup.
    let rows: Vec<Row> = vec![
        Row {
            case: "a nested prefix, the key named by its ARN",
            work_group: "spark-start",
            monitoring: Some(s3_logging(
                true,
                Some(&format!("s3://{LOG_BUCKET}/spark/logs/")),
                Some(&key_arn),
            )),
            prefix: "spark/logs",
            expected: under_the_key.clone(),
        },
        Row {
            case: "a location without a trailing slash, the same key named by its id",
            work_group: "spark-start",
            monitoring: Some(s3_logging(
                true,
                Some(&format!("s3://{LOG_BUCKET}/no-trailing-slash")),
                Some(&key_id),
            )),
            prefix: "no-trailing-slash",
            expected: under_the_key.clone(),
        },
        Row {
            case: "another workgroup and engine line, the same key named by an alias",
            work_group: "spark-second",
            monitoring: Some(s3_logging(
                true,
                Some(&format!("s3://{LOG_BUCKET}/by-alias/")),
                Some(KEY_ALIAS),
            )),
            prefix: "by-alias",
            expected: under_the_key.clone(),
        },
        Row {
            case: "a configuration naming no key at all",
            work_group: "spark-start",
            monitoring: Some(s3_logging(
                true,
                Some(&format!("s3://{LOG_BUCKET}/no-key/")),
                None,
            )),
            prefix: "no-key",
            expected: Reported {
                // Published under the destination bucket's own default encryption, as a write
                // that asks for none is.
                algorithm: Some(SSE_S3_ALGORITHM.to_string()),
                key: None,
            },
        },
        Row {
            case: "the workgroup's own default configuration, for a start naming none",
            work_group: "spark-configured",
            monitoring: None,
            prefix: "by-work-group",
            expected: Reported {
                algorithm: Some(SSE_KMS_ALGORITHM.to_string()),
                key: Some(other_key_arn.clone()),
            },
        },
    ];

    // Every row's session is started before any of them is read back, so the span the publishing
    // is due after elapses once for the whole table rather than once per row.
    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let (session_id, state) = pairing
            .started_session(row.case, row.work_group, row.monitoring.clone())
            .await;
        assert_eq!(
            state, SESSION_STATE_CREATING,
            "case {:?}: a start is answered with the state the session is being started in, got \
             {state:?}",
            row.case
        );
        started.push((row, session_id));
    }

    for (row, session_id) in &started {
        let case = row.case;
        // The documented precondition a client waits for before it submits a calculation: "IDLE -
        // The session is able to accept a calculation".
        pairing
            .awaited_session_state(case, session_id, SESSION_STATE_IDLE)
            .await;

        let keyed = format!(
            "{}/workgroups/{}/sessions/{session_id}/{SPARK_DRIVER_WORKER_TYPE}",
            row.prefix, row.work_group
        );
        let wanted: Vec<String> = [DRIVER_STDOUT_LOG_TYPE, DRIVER_STDERR_LOG_TYPE]
            .iter()
            .map(|log_type| format!("{keyed}/{log_type}"))
            .collect();
        let listed = pairing.awaited_keys(case, row.prefix, &wanted).await;
        assert!(
            listed.iter().all(|key| key.starts_with(row.prefix)),
            "case {case:?}: every object must land under {:?}, got {listed:?}",
            row.prefix
        );

        for key in &wanted {
            let head = pairing.s3("HEAD", &format!("/{LOG_BUCKET}/{key}")).await;
            assert_eq!(
                head.status, 200,
                "case {case:?}: HeadObject(s3://{LOG_BUCKET}/{key}) must answer 200, got {}",
                head.status
            );
            let algorithm = head.header(SSE_HEADER).map(str::to_string);
            assert_eq!(
                algorithm, row.expected.algorithm,
                "case {case:?}: expected {SSE_HEADER} {:?} on s3://{LOG_BUCKET}/{key}, got \
                 {algorithm:?}",
                row.expected.algorithm
            );
            let reported_key = head.header(SSE_KMS_KEY_HEADER).map(str::to_string);
            assert_eq!(
                reported_key, row.expected.key,
                "case {case:?}: expected {SSE_KMS_KEY_HEADER} {:?} on s3://{LOG_BUCKET}/{key}, \
                 got {reported_key:?}",
                row.expected.key
            );
        }

        // WHAT the objects hold: the driver's own output for this session, which the standard
        // output stream reports the session ready in and the standard error carries the Spark
        // framework's own records on.
        let read = pairing
            .s3("GET", &format!("/{LOG_BUCKET}/{keyed}/{DRIVER_STDOUT_LOG_TYPE}"))
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetObject of the stdout object must answer 200, got {}",
            read.status
        );
        assert!(
            read.body.contains(session_id.as_str()),
            "case {case:?}: the published stdout object names its session, got {:?}",
            read.body
        );
        let errors = pairing
            .s3("GET", &format!("/{LOG_BUCKET}/{keyed}/{DRIVER_STDERR_LOG_TYPE}"))
            .await;
        assert!(
            errors.body.contains(SPARK_LOGGER_PACKAGE),
            "case {case:?}: the published stderr object carries the engine's own records, got \
             {:?}",
            errors.body
        );
    }
}

/// `GetSession` reports the monitoring configuration the session was started under, the S3 log
/// destination and its key included — the echo a client reads the delivery's settings back from.
#[tokio::test]
async fn get_session_reports_the_s3_log_destination_the_start_configured() {
    let pairing = Pairing::new();
    let (_, key_arn) = pairing.created_key("setup", "the echoed key").await;
    pairing
        .given_spark_work_group("setup", "spark-echo", APACHE_SPARK_ENGINE_VERSION, None)
        .await;

    let location = format!("s3://{LOG_BUCKET}/echoed/");
    let (session_id, _) = pairing
        .started_session(
            "the echo",
            "spark-echo",
            Some(s3_logging(true, Some(&location), Some(&key_arn))),
        )
        .await;
    let read = pairing
        .athena("the echo", "GetSession", json!({ "SessionId": session_id }))
        .await;
    let configured = &read["MonitoringConfiguration"]["S3LoggingConfiguration"];
    assert_eq!(
        (
            configured["Enabled"].as_bool(),
            configured["LogLocation"].as_str(),
            configured["KmsKey"].as_str(),
        ),
        (Some(true), Some(location.as_str()), Some(key_arn.as_str())),
        "the configuration the start carried is reported back, got {read}"
    );
}

/// A configuration that does not ask for Amazon S3 delivery publishes nothing, whatever the
/// session's driver wrote.
#[tokio::test]
async fn a_session_nothing_asked_s3_delivery_of_publishes_no_object() {
    let pairing = Pairing::new();
    pairing
        .given_spark_work_group("setup", "spark-silent", APACHE_SPARK_ENGINE_VERSION, None)
        .await;

    // The rows differ along WHY nothing is published: delivery turned off, a configuration naming
    // no destination, and no S3 configuration at all.
    let rows: Vec<(&str, &str, Option<Value>)> = vec![
        (
            "delivery turned off",
            "disabled",
            Some(s3_logging(
                false,
                Some(&format!("s3://{LOG_BUCKET}/disabled/")),
                None,
            )),
        ),
        (
            "a configuration naming no location",
            "no-location",
            Some(s3_logging(true, None, None)),
        ),
        ("no S3 configuration at all", "none", None),
    ];

    let mut started: Vec<(&str, &str, String)> = Vec::new();
    for (case, prefix, monitoring) in &rows {
        let (session_id, _) = pairing
            .started_session(case, "spark-silent", monitoring.clone())
            .await;
        started.push((case, prefix, session_id));
    }

    for (case, prefix, session_id) in &started {
        // The session itself still settles: what is turned off is the publishing, not the
        // lifecycle.
        pairing
            .awaited_session_state(case, session_id, SESSION_STATE_IDLE)
            .await;
        let listed = pairing.listed_keys(case, prefix).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: nothing asked for a delivery, so nothing is published, found \
             {listed:?}"
        );
        let every = pairing.listed_keys(case, "").await;
        assert!(
            every.iter().all(|key| !key.contains(session_id.as_str())),
            "case {case:?}: no object names the session {session_id}, found {every:?}"
        );
    }
}
