// SPDX-License-Identifier: CC0-1.0

//! `RefreshSchemas`, `DescribeSchemas` and `DescribeRefreshSchemasStatus` — the schema
//! introspection slice of this service.
//!
//! The rules under test:
//!
//! 1. The schema introspection of an endpoint is resolved against the endpoint store, and an
//!    endpoint that cannot be introspected is answered with the modelled refusal that names
//!    WHAT is missing: an ARN of this service naming no endpoint the account holds — one that
//!    never existed, and one it has deleted — is the absent resource (HTTP 400
//!    `ResourceNotFoundFault`, "No endpoint found for endpointArn"), while an endpoint the
//!    account does hold and nobody has refreshed yet is the resource state that prevents the
//!    read (HTTP 400 `InvalidResourceStateFault`, "Schemas were never refreshed for
//!    endpointArn"). Each read words both faults with ITS OWN separator between that literal
//!    member name and the ARN the request carried — " : " for `DescribeRefreshSchemasStatus`,
//!    " = " for `DescribeSchemas` — and the refusals change nothing: the endpoint still reads
//!    `active` and the account still holds no connection.
//! 2. A refresh POPULATES the schemas from the endpoint's own data plane and nothing else:
//!    an Amazon S3 endpoint holds a table's full-load objects at
//!    `<BucketFolder>/<schema>/<table>/LOAD…`, so its schemas are the schema segments of the
//!    keys Amazon S3 answers with, each reported once, and an endpoint whose data plane this
//!    emulator does not hold holds no schema rather than names nothing read. The refresh is
//!    held under the endpoint it is about: it is answered `refreshing`, reaches `successful`
//!    on the clock alone, is reported by `DescribeRefreshSchemasStatus` with the replication
//!    instance that performed it, is read by `DescribeSchemas` paged by `MaxRecords` and
//!    `Marker`, and leaves the account when its endpoint does.
//! 3. A refresh is performed BY a replication instance of the account, so one naming no
//!    instance is refused as the absent resource and nothing is persisted.
//!
//! The rows span what the rules generalise over: which operation reads the introspection,
//! which engine and endpoint type the endpoint carries, whether its data plane is one this
//! emulator holds, whether the objects sit under a bucket folder, how many schemas the
//! endpoint holds (none, a handful, more than one page) and which `MaxRecords` a read asks
//! for — each published bound, and one past each.
//!
//! Amazon S3 is mounted beside this service on ONE engine and every object a row reads is
//! written through Amazon S3's own `PutObject`, so a schema exists only because the object
//! store answered for the key that names it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    ENDPOINT_ACTIVE, INSTANCE_AVAILABLE, MAX_RECORDS_MAX, MAX_RECORDS_MIN,
    REFRESH_SCHEMAS_REFRESHING, REFRESH_SCHEMAS_SUCCESSFUL,
    REPLICATION_INSTANCE_NOT_FOUND_MESSAGE,
};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::EmulatedService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::migration_task_slice::{error_code, text, ACCOUNT, REGION};

/// The error code DMS answers a resource the account does not hold with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// The error code DMS answers a resource that is in a state the call cannot be served in
/// with.
const INVALID_RESOURCE_STATE: &str = "InvalidResourceStateFault";

/// The error code DMS answers a parameter whose value it does not accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// What DMS answers a `MaxRecords` outside the range these reports publish ("Constraints:
/// Minimum 20, maximum 100"): fixed text naming the bounds and nothing the request sent,
/// written out here rather than built from the source's own helper.
const MAX_RECORDS_OUT_OF_RANGE: &str = "Invalid value for max records. Must be between 20 and 100";

/// How long a case waits for a clock-owed transition before giving up. Generous: what is
/// waited for is the CONDITION, so a loaded host takes as long as it needs.
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// How long a case sleeps between two readings while polling.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The file name a table's full-load object carries under `<schema>/<table>/`.
const FULL_LOAD_KEY: &str = "LOAD00000001.csv";

/// This service mounted beside the owner of the data plane its Amazon S3 endpoints read —
/// Amazon S3 — on ONE shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router }
    }

    /// One DMS call, signed for [`REGION`].
    async fn dms(&self, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonDMSv20160101.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/dms/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// One DMS call that must answer 200.
    async fn dms_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self.dms(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {response}"
        );
        response
    }

    /// An Amazon S3 client over this router's own in-process callback — the SAME seam DMS
    /// reaches the object store through.
    fn s3(&self) -> ::aws_sdk_s3::Client {
        ::service_common::s3_client::s3_client(
            &EmbeddedEmulator::from_router(self.router.clone()),
            REGION,
        )
    }

    /// A bucket holding one full-load object per `(schema, table)` pair, created and written
    /// through Amazon S3's own operations.
    async fn bucket_holding(&self, case: &str, name: &str, tables: &[(String, String)]) {
        let s3 = self.s3();
        s3.create_bucket()
            .bucket(name)
            .send()
            .await
            .unwrap_or_else(|error| panic!("setup {case:?}: S3 must create {name}: {error:?}"));
        for (schema, table) in tables {
            let key = format!("{schema}/{table}/{FULL_LOAD_KEY}");
            s3.put_object()
                .bucket(name)
                .key(&key)
                .body(::aws_sdk_s3::primitives::ByteStream::from_static(
                    b"1,alice\n",
                ))
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("setup {case:?}: S3 must hold {key} in {name}: {error:?}")
                });
        }
    }

    /// Write one object that is NOT a table's full load, so a row proves the reading selects
    /// keys by their SHAPE rather than reporting every segment the bucket holds.
    async fn put_raw(&self, case: &str, bucket: &str, key: &str) {
        self.s3()
            .put_object()
            .bucket(bucket)
            .key(key)
            .body(::aws_sdk_s3::primitives::ByteStream::from_static(b"note"))
            .send()
            .await
            .unwrap_or_else(|error| panic!("setup {case:?}: S3 must hold {key}: {error:?}"));
    }

    /// A replication instance that has finished provisioning, and its ARN. The provisioned
    /// status is POLLED for, so a loaded host waits as long as it needs rather than reading
    /// whichever side of the clock-owed span it lands on.
    async fn available_instance(&self, case: &str, identifier: &str) -> String {
        let created = self
            .dms_ok(
                case,
                "CreateReplicationInstance",
                &json!({
                    "ReplicationInstanceIdentifier": identifier,
                    "ReplicationInstanceClass": "dms.t3.medium",
                }),
            )
            .await;
        let arn = text(&created, "/ReplicationInstance/ReplicationInstanceArn");
        let deadline = Instant::now() + POLL_BUDGET;
        loop {
            let described = self
                .dms_ok(
                    case,
                    "DescribeReplicationInstances",
                    &json!({
                        "Filters": [{
                            "Name": "replication-instance-arn",
                            "Values": [arn],
                        }],
                    }),
                )
                .await;
            let status = text(
                &described,
                "/ReplicationInstances/0/ReplicationInstanceStatus",
            );
            if status == INSTANCE_AVAILABLE {
                return arn;
            }
            assert!(
                Instant::now() < deadline,
                "setup {case:?}: expected {identifier} to reach {INSTANCE_AVAILABLE:?}, got \
                 {status:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// An endpoint of `engine_name`, carrying `settings`, and its ARN.
    async fn endpoint(
        &self,
        case: &str,
        identifier: &str,
        endpoint_type: &str,
        engine_name: &str,
        settings: Value,
    ) -> String {
        let mut body = json!({
            "EndpointIdentifier": identifier,
            "EndpointType": endpoint_type,
            "EngineName": engine_name,
        });
        if let (Some(body), Some(settings)) = (body.as_object_mut(), settings.as_object()) {
            for (member, value) in settings {
                body.insert(member.clone(), value.clone());
            }
        }
        let created = self.dms_ok(case, "CreateEndpoint", &body).await;
        text(&created, "/Endpoint/EndpointArn")
    }

    /// Look again at the endpoint's refresh until it carries `status`, answering with the
    /// reported record — the status a running refresh settles on is owed by the clock, so a
    /// case waits for the CONDITION rather than for a span of time.
    async fn poll_until_refresh_is(&self, case: &str, endpoint_arn: &str, status: &str) -> Value {
        let deadline = Instant::now() + POLL_BUDGET;
        loop {
            let reported = self
                .dms_ok(
                    case,
                    "DescribeRefreshSchemasStatus",
                    &json!({ "EndpointArn": endpoint_arn }),
                )
                .await;
            let reached = text(&reported, "/RefreshSchemasStatus/Status");
            if reached == status {
                return reported;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the refresh to reach {status:?}, got {reached:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Every schema `DescribeSchemas` reports for `endpoint_arn` on one page, and the marker
    /// that resumes after it.
    async fn schemas(
        &self,
        case: &str,
        endpoint_arn: &str,
        page: &Value,
    ) -> (Vec<String>, Option<String>) {
        let mut body = json!({ "EndpointArn": endpoint_arn });
        if let (Some(body), Some(page)) = (body.as_object_mut(), page.as_object()) {
            for (member, value) in page {
                body.insert(member.clone(), value.clone());
            }
        }
        let reported = self.dms_ok(case, "DescribeSchemas", &body).await;
        let schemas = reported
            .pointer("/Schemas")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|schema| schema.as_str().unwrap_or_default().to_string())
            .collect();
        let marker = reported
            .pointer("/Marker")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        (schemas, marker)
    }

    /// Whether the account holds any connection at all, which a refused read must not create.
    async fn connection_count(&self, case: &str) -> usize {
        let reported = self.dms_ok(case, "DescribeConnections", &json!({})).await;
        reported
            .pointer("/Connections")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default()
    }

    /// The status the endpoint `arn` names reads as now, or `None` when the account holds no
    /// endpoint under it.
    async fn endpoint_status(&self, case: &str, arn: &str) -> Option<String> {
        let reported = self
            .dms_ok(
                case,
                "DescribeEndpoints",
                &json!({ "Filters": [{ "Name": "endpoint-arn", "Values": [arn] }] }),
            )
            .await;
        reported
            .pointer("/Endpoints")
            .and_then(Value::as_array)
            .and_then(|endpoints| endpoints.first().cloned())
            .map(|endpoint| text(&endpoint, "/Status"))
    }
}

/// The separator `DescribeRefreshSchemasStatus` puts between the literal member name and the
/// ARN in every fault it answers an endpoint it cannot report on: a space, a colon and a
/// space.
const STATUS_SEPARATOR: &str = " : ";

/// The separator `DescribeSchemas` puts there instead: a space, an equals sign and a space.
const SCHEMAS_SEPARATOR: &str = " = ";

/// The phrase a never-refreshed fault opens with, up to and including the literal member
/// name the separator follows.
const NEVER_REFRESHED_PHRASE: &str = "Schemas were never refreshed for endpointArn";

/// The phrase an absent-endpoint fault opens with, up to and including that same literal
/// member name.
const ENDPOINT_NOT_FOUND_PHRASE: &str = "No endpoint found for endpointArn";

/// The separator the read `operation` words its endpoint faults with, written out here
/// rather than taken from the source's own helpers.
fn arn_separator(operation: &str) -> &'static str {
    match operation {
        "DescribeRefreshSchemasStatus" => STATUS_SEPARATOR,
        "DescribeSchemas" => SCHEMAS_SEPARATOR,
        other => panic!("no endpoint-fault wording is recorded for {other:?}"),
    }
}

/// The whole never-refreshed fault message `operation` answers for `endpoint_arn`: the fixed
/// phrase, that operation's own separator, then the ARN the request carried, verbatim.
fn never_refreshed_message(operation: &str, endpoint_arn: &str) -> String {
    format!(
        "{NEVER_REFRESHED_PHRASE}{}{endpoint_arn}",
        arn_separator(operation)
    )
}

/// The whole absent-endpoint fault message `operation` answers for `endpoint_arn`, worded
/// with that same per-operation separator.
fn endpoint_not_found_message(operation: &str, endpoint_arn: &str) -> String {
    format!(
        "{ENDPOINT_NOT_FOUND_PHRASE}{}{endpoint_arn}",
        arn_separator(operation)
    )
}

/// An ARN of this service that names no resource of the account, built the way this emulator
/// builds one so a value is refused for what it names rather than for its form.
fn absent_arn(resource_id: &str) -> String {
    format!("arn:aws:dms:{REGION}:{ACCOUNT}:endpoint:{resource_id}")
}

/// Which read of an endpoint's schema introspection a row drives.
#[derive(Clone, Copy)]
struct Read {
    /// The operation name on the wire.
    operation: &'static str,
    /// The members the call carries beside `EndpointArn`, as a row asks for them.
    extra: fn() -> Value,
}

/// No member beyond `EndpointArn`.
fn no_extra() -> Value {
    json!({})
}

/// The smallest `MaxRecords` the member doc publishes ("Minimum 20").
fn smallest_page() -> Value {
    json!({ "MaxRecords": MAX_RECORDS_MIN })
}

/// The largest `MaxRecords` the member doc publishes ("maximum 100").
fn largest_page() -> Value {
    json!({ "MaxRecords": MAX_RECORDS_MAX })
}

/// Every reading of an endpoint's schema introspection, with the request variants each one
/// takes: both operations answer the same two refusals, and the paginated one answers them
/// whatever page the caller asked for.
const READS: &[Read] = &[
    Read {
        operation: "DescribeSchemas",
        extra: no_extra,
    },
    Read {
        operation: "DescribeSchemas",
        extra: smallest_page,
    },
    Read {
        operation: "DescribeSchemas",
        extra: largest_page,
    },
    Read {
        operation: "DescribeRefreshSchemasStatus",
        extra: no_extra,
    },
];

/// One endpoint a read is driven against, spanning the engines and types an endpoint carries.
struct Subject {
    case: &'static str,
    identifier: &'static str,
    endpoint_type: &'static str,
    engine_name: &'static str,
}

/// The endpoints rule 1's never-refreshed half is asserted over: a relational source — the
/// endpoint a client introspects before migrating from it — a relational target, and an
/// object-store source, whose data plane this emulator does hold.
const SUBJECTS: &[Subject] = &[
    Subject {
        case: "a relational source endpoint",
        identifier: "schema-read-postgres-source",
        endpoint_type: "source",
        engine_name: "postgres",
    },
    Subject {
        case: "a relational target endpoint",
        identifier: "schema-read-mysql-target",
        endpoint_type: "target",
        engine_name: "mysql",
    },
    Subject {
        case: "an object store source endpoint",
        identifier: "schema-read-s3-source",
        endpoint_type: "source",
        engine_name: "s3",
    },
];

/// Drive `read` against `endpoint_arn` and assert it is refused with `code` and `message`.
async fn assert_refused(
    harness: &Harness,
    case: &str,
    read: &Read,
    endpoint_arn: &str,
    code: &str,
    message: &str,
) {
    let mut body = json!({ "EndpointArn": endpoint_arn });
    if let (Some(body), Some(extra)) = (body.as_object_mut(), (read.extra)().as_object()) {
        for (member, value) in extra {
            body.insert(member.clone(), value.clone());
        }
    }
    let case = format!("{case} read by {} with {}", read.operation, (read.extra)());
    let (status, response) = harness.dms(read.operation, &body).await;
    let answered = (status, error_code(&response), text(&response, "/message"));
    let wanted = (400, code.to_string(), message.to_string());
    assert_eq!(
        answered, wanted,
        "case {case:?}: expected {wanted:?}, got {answered:?}"
    );
}

/// RULE 1: an endpoint whose schemas cannot be read is answered with the modelled refusal
/// that names what is missing — the absent endpoint, or the refresh that never ran — and the
/// refusal changes nothing about the account.
#[tokio::test]
async fn a_schema_read_refuses_what_is_missing_rather_than_answering_not_implemented() {
    let harness = Harness::new();

    // An ARN of the right form naming no endpoint at all: the absent resource.
    let absent = absent_arn("NOSUCHENDPOINT0000000000AB");
    for read in READS {
        assert_refused(
            &harness,
            "an ARN naming no endpoint",
            read,
            &absent,
            RESOURCE_NOT_FOUND,
            &endpoint_not_found_message(read.operation, &absent),
        )
        .await;
    }

    for subject in SUBJECTS {
        let settings = if subject.engine_name == "s3" {
            json!({ "S3Settings": { "BucketName": "schema-read-bucket" } })
        } else {
            json!({ "ServerName": "source-db.example.invalid", "Port": 5432 })
        };
        let endpoint_arn = harness
            .endpoint(
                subject.case,
                subject.identifier,
                subject.endpoint_type,
                subject.engine_name,
                settings,
            )
            .await;

        // The endpoint the account DOES hold, which nobody has refreshed: the resource state
        // that prevents the read, which the caller fixes by asking for a refresh.
        for read in READS {
            assert_refused(
                &harness,
                subject.case,
                read,
                &endpoint_arn,
                INVALID_RESOURCE_STATE,
                &never_refreshed_message(read.operation, &endpoint_arn),
            )
            .await;
        }

        // Nothing moved: the endpoint is still the active endpoint it was, and no connection
        // was recorded for having introspected it.
        let status = harness.endpoint_status(subject.case, &endpoint_arn).await;
        assert_eq!(
            status.as_deref(),
            Some(ENDPOINT_ACTIVE),
            "case {:?}: expected the refused reads to leave the endpoint {ENDPOINT_ACTIVE:?}",
            subject.case
        );
        let connections = harness.connection_count(subject.case).await;
        assert_eq!(
            connections, 0,
            "case {:?}: expected the refused reads to record no connection, got {connections}",
            subject.case
        );

        // An endpoint the account has DELETED is the absent resource again, under the same
        // wording as one that never existed.
        harness
            .dms_ok(
                subject.case,
                "DeleteEndpoint",
                &json!({ "EndpointArn": endpoint_arn }),
            )
            .await;
        for read in READS {
            assert_refused(
                &harness,
                "a deleted endpoint",
                read,
                &endpoint_arn,
                RESOURCE_NOT_FOUND,
                &endpoint_not_found_message(read.operation, &endpoint_arn),
            )
            .await;
        }
    }
}

/// RULE 1, the page a read asks for: `MaxRecords` is held to the range the member doc
/// publishes before the endpoint is resolved, on each published bound and one past each.
#[tokio::test]
async fn a_max_records_outside_the_published_range_is_refused() {
    let harness = Harness::new();
    let endpoint_arn = harness
        .endpoint(
            "a page bound",
            "schema-page-bounds",
            "source",
            "postgres",
            json!({ "ServerName": "source-db.example.invalid" }),
        )
        .await;

    // (what the row is, the MaxRecords it asks for, the error code expected)
    let rows: &[(&str, i32, &str)] = &[
        ("one below the smallest page", MAX_RECORDS_MIN - 1, INVALID_PARAMETER_VALUE),
        ("the smallest page", MAX_RECORDS_MIN, INVALID_RESOURCE_STATE),
        ("the largest page", MAX_RECORDS_MAX, INVALID_RESOURCE_STATE),
        ("one above the largest page", MAX_RECORDS_MAX + 1, INVALID_PARAMETER_VALUE),
    ];
    for (case, max_records, code) in rows {
        let (status, response) = harness
            .dms(
                "DescribeSchemas",
                &json!({ "EndpointArn": endpoint_arn, "MaxRecords": max_records }),
            )
            .await;
        let answered = (status, error_code(&response));
        assert_eq!(
            answered,
            (400, (*code).to_string()),
            "case {case:?}: expected {code} for MaxRecords {max_records}, got {answered:?} \
             {response}"
        );
        if *code == INVALID_PARAMETER_VALUE {
            let refusal = text(&response, "/message");
            assert_eq!(
                refusal, MAX_RECORDS_OUT_OF_RANGE,
                "case {case:?}: expected the published bounds, got {refusal:?}"
            );
        }
    }
}

/// RULE 1, the WORDING of the faults a schema read answers: each read reports the fault as
/// the fixed phrase, then THAT operation's own separator between the literal member name and
/// the ARN, then the `EndpointArn` the request carried verbatim — so a client that splits the
/// message on its operation's separator recovers the ARN, and the two reads do not word the
/// same fact alike.
///
/// The rows span both faults a read answers (an endpoint the account does not hold, and one it
/// holds that nobody has refreshed), the endpoints they are answered for (a relational source,
/// a relational target and an object store source, so the variable part differs per row) and,
/// for the paginated read, the pages a caller may ask for.
#[tokio::test]
async fn each_schema_read_words_its_endpoint_faults_with_its_own_separator() {
    let harness = Harness::new();

    for (at, subject) in SUBJECTS.iter().enumerate() {
        let settings = if subject.engine_name == "s3" {
            json!({ "S3Settings": { "BucketName": "schema-separator-bucket" } })
        } else {
            json!({ "ServerName": "source-db.example.invalid", "Port": 5432 })
        };
        let endpoint_arn = harness
            .endpoint(
                subject.case,
                subject.identifier,
                subject.endpoint_type,
                subject.engine_name,
                settings,
            )
            .await;
        // A second ARN of the same form naming no endpoint at all, so the absent-endpoint rows
        // carry a variable part of their own.
        let absent_arn = absent_arn(&format!("NOSEPARATORENDPOINT00000{at:02}"));

        // `(what the row is, the ARN it reads, the phrase the fault opens with, its code)`.
        let faults: &[(&str, &str, &str, &str)] = &[
            (
                "an ARN naming no endpoint",
                absent_arn.as_str(),
                ENDPOINT_NOT_FOUND_PHRASE,
                RESOURCE_NOT_FOUND,
            ),
            (
                "an endpoint nobody has refreshed",
                endpoint_arn.as_str(),
                NEVER_REFRESHED_PHRASE,
                INVALID_RESOURCE_STATE,
            ),
        ];

        for (fault, arn, phrase, code) in faults {
            // What each read actually answered, so the two wordings are compared as the
            // emulator produced them rather than as this file builds them.
            let mut answered_messages: Vec<(&str, String)> = Vec::new();
            for read in READS {
                let case = format!(
                    "{}, {fault}, read by {} with {}",
                    subject.case,
                    read.operation,
                    (read.extra)()
                );
                let mut body = json!({ "EndpointArn": arn });
                if let (Some(body), Some(extra)) =
                    (body.as_object_mut(), (read.extra)().as_object())
                {
                    for (member, value) in extra {
                        body.insert(member.clone(), value.clone());
                    }
                }
                let (status, response) = harness.dms(read.operation, &body).await;
                let message = text(&response, "/message");
                let answered = (status, error_code(&response));
                assert_eq!(
                    answered,
                    (400, (*code).to_string()),
                    "case {case:?}: expected {code}, got {answered:?} {response}"
                );

                // The fixed phrase, the operation's own separator, the ARN: splitting the
                // message on that separator is what hands a client back the ARN it asked about.
                let separator = arn_separator(read.operation);
                let wanted = format!("{phrase}{separator}{arn}");
                assert_eq!(
                    message, wanted,
                    "case {case:?}: expected {wanted:?}, got {message:?}"
                );
                let tail = message.split_once(separator).map(|(_, tail)| tail);
                assert_eq!(
                    tail,
                    Some(*arn),
                    "case {case:?}: expected the text after {separator:?} to be the ARN the \
                     request carried, got {tail:?}"
                );
                let head = message.split_once(separator).map(|(head, _)| head);
                assert_eq!(
                    head,
                    Some(*phrase),
                    "case {case:?}: expected the text before {separator:?} to be the fixed \
                     phrase, got {head:?}"
                );
                answered_messages.push((read.operation, message));
            }

            // The two reads answer the SAME fact with DIFFERENT wording, so neither message the
            // emulator produced can be taken for the other's.
            let answered_for = |operation: &str| {
                answered_messages
                    .iter()
                    .find(|(answered, _)| *answered == operation)
                    .map(|(_, message)| message.clone())
                    .unwrap_or_else(|| panic!("the rows drive {operation}"))
            };
            let answered_status = answered_for("DescribeRefreshSchemasStatus");
            let answered_schemas = answered_for("DescribeSchemas");
            assert_ne!(
                answered_status, answered_schemas,
                "case {:?}, {fault}: expected the two reads to word the fault differently, got \
                 {answered_status:?} from both",
                subject.case
            );
        }
    }
}

/// One endpoint a refresh is performed on, and the schemas it must find.
struct Refreshed {
    case: &'static str,
    identifier: &'static str,
    engine_name: &'static str,
    /// The settings the endpoint is created with, which is where an Amazon S3 endpoint's
    /// bucket and folder are named.
    settings: fn() -> Value,
    /// The schema names `DescribeSchemas` must report, in order.
    expected: fn() -> Vec<String>,
}

/// The bucket the object-store rows read, whose keys are the only thing that says which
/// schemas those endpoints hold.
const SOURCE_BUCKET: &str = "dms-schema-source";

/// A second bucket, read under a folder, so a row covers `S3Settings$BucketFolder`.
const FOLDER_BUCKET: &str = "dms-schema-folder";

/// The folder the second bucket's objects sit under.
const SOURCE_FOLDER: &str = "warehouse";

/// How many schemas the first bucket holds: one more than the smallest page a read may ask
/// for, so one `MaxRecords` of that size pages the report rather than answering it whole.
const BUCKET_SCHEMAS: usize = MAX_RECORDS_MIN as usize + 1;

/// The `(schema, table)` pairs the first bucket holds a full load of.
fn source_tables() -> Vec<(String, String)> {
    (0..BUCKET_SCHEMAS)
        .map(|at| (format!("schema-{at:02}"), "orders".to_string()))
        .collect()
}

/// The schemas the first bucket's keys name, in the order a report lists them.
fn source_schemas() -> Vec<String> {
    let mut schemas: Vec<String> = source_tables().into_iter().map(|(schema, _)| schema).collect();
    schemas.sort();
    schemas
}

/// The `(schema, table)` pairs the folder bucket holds, under [`SOURCE_FOLDER`].
fn folder_tables() -> Vec<(String, String)> {
    vec![
        (format!("{SOURCE_FOLDER}/finance"), "ledger".to_string()),
        (format!("{SOURCE_FOLDER}/hr"), "people".to_string()),
    ]
}

/// The endpoints rule 2 is asserted over: an object store whose keys sit at the root of the
/// bucket, one whose keys sit under a bucket folder, and a relational endpoint whose data
/// plane this emulator does not hold.
fn refreshed_endpoints() -> Vec<Refreshed> {
    vec![
        Refreshed {
            case: "an object store source at the root of its bucket",
            identifier: "schema-refresh-s3-root",
            engine_name: "s3",
            settings: || json!({ "S3Settings": { "BucketName": SOURCE_BUCKET } }),
            expected: source_schemas,
        },
        Refreshed {
            case: "an object store source under a bucket folder",
            identifier: "schema-refresh-s3-folder",
            engine_name: "s3",
            settings: || {
                json!({
                    "S3Settings": {
                        "BucketName": FOLDER_BUCKET,
                        "BucketFolder": SOURCE_FOLDER,
                    }
                })
            },
            expected: || vec!["finance".to_string(), "hr".to_string()],
        },
        Refreshed {
            case: "an endpoint whose data plane this emulator does not hold",
            identifier: "schema-refresh-postgres",
            engine_name: "postgres",
            settings: || json!({ "ServerName": "source-db.example.invalid", "Port": 5432 }),
            expected: Vec::new,
        },
    ]
}

/// RULE 2: a refresh reads the endpoint's own data plane, is reported under the endpoint it
/// is about, settles on the clock alone, and is paged by the report that reads it.
#[tokio::test]
async fn a_refresh_populates_the_schemas_the_endpoint_itself_holds() {
    let harness = Harness::new();
    harness
        .bucket_holding("the source bucket", SOURCE_BUCKET, &source_tables())
        .await;
    // A key that is not a table's full load names no schema: the reading selects keys by
    // their shape, it does not report every segment the bucket holds.
    harness
        .put_raw("the source bucket", SOURCE_BUCKET, "schema-00/orders/notes.txt")
        .await;
    harness
        .put_raw("the source bucket", SOURCE_BUCKET, "loose-object.csv")
        .await;
    harness
        .bucket_holding("the folder bucket", FOLDER_BUCKET, &folder_tables())
        .await;
    // An object OUTSIDE the endpoint's folder belongs to no schema of that endpoint.
    harness
        .put_raw(
            "the folder bucket",
            FOLDER_BUCKET,
            &format!("elsewhere/payroll/{FULL_LOAD_KEY}"),
        )
        .await;

    let instance_arn = harness
        .available_instance("the refreshing instance", "schema-refresh-instance")
        .await;

    for subject in refreshed_endpoints() {
        let endpoint_arn = harness
            .endpoint(
                subject.case,
                subject.identifier,
                "source",
                subject.engine_name,
                (subject.settings)(),
            )
            .await;

        let refreshed = harness
            .dms_ok(
                subject.case,
                "RefreshSchemas",
                &json!({
                    "EndpointArn": endpoint_arn,
                    "ReplicationInstanceArn": instance_arn,
                }),
            )
            .await;

        // The call STARTS the refresh: it answers with the endpoint and the instance it is
        // between, in the status a running refresh carries.
        let answered = (
            text(&refreshed, "/RefreshSchemasStatus/EndpointArn"),
            text(&refreshed, "/RefreshSchemasStatus/ReplicationInstanceArn"),
            text(&refreshed, "/RefreshSchemasStatus/Status"),
        );
        let wanted = (
            endpoint_arn.clone(),
            instance_arn.clone(),
            REFRESH_SCHEMAS_REFRESHING.to_string(),
        );
        assert_eq!(
            answered, wanted,
            "case {:?}: expected the refresh to answer {wanted:?}, got {answered:?}",
            subject.case
        );

        // The schemas it read are reported from the call on, whatever status the refresh
        // itself carries: they are what the endpoint's data plane holds.
        let expected = (subject.expected)();
        let (reported, _) = harness
            .schemas(subject.case, &endpoint_arn, &json!({}))
            .await;
        assert_eq!(
            reported, expected,
            "case {:?}: expected the schemas {expected:?}, got {reported:?}",
            subject.case
        );

        // The status the refresh settles on is owed by the clock, and every later reading
        // reports it.
        let settled = harness
            .poll_until_refresh_is(subject.case, &endpoint_arn, REFRESH_SCHEMAS_SUCCESSFUL)
            .await;
        assert_eq!(
            text(&settled, "/RefreshSchemasStatus/EndpointArn"),
            endpoint_arn,
            "case {:?}: expected the settled refresh to be about the endpoint, got {settled}",
            subject.case
        );
        assert!(
            settled
                .pointer("/RefreshSchemasStatus/LastRefreshDate")
                .and_then(Value::as_f64)
                .is_some_and(|at| at > 0.0),
            "case {:?}: expected the refresh to report when it read the endpoint, got {settled}",
            subject.case
        );
        assert!(
            settled
                .pointer("/RefreshSchemasStatus/LastFailureMessage")
                .is_none(),
            "case {:?}: expected a refresh that read the endpoint to report no failure, got \
             {settled}",
            subject.case
        );
    }
}

/// RULE 2, the page: a report of more schemas than one page holds carries a marker, and the
/// marker resumes it after the schemas already reported.
#[tokio::test]
async fn the_schema_report_is_paged_by_max_records_and_marker() {
    let case = "a bucket holding more schemas than one page";
    let harness = Harness::new();
    harness
        .bucket_holding(case, SOURCE_BUCKET, &source_tables())
        .await;
    let instance_arn = harness.available_instance(case, "schema-page-instance").await;
    let endpoint_arn = harness
        .endpoint(
            case,
            "schema-page-endpoint",
            "source",
            "s3",
            json!({ "S3Settings": { "BucketName": SOURCE_BUCKET } }),
        )
        .await;
    harness
        .dms_ok(
            case,
            "RefreshSchemas",
            &json!({
                "EndpointArn": endpoint_arn,
                "ReplicationInstanceArn": instance_arn,
            }),
        )
        .await;

    let all = source_schemas();
    let page_size = MAX_RECORDS_MIN as usize;
    let (first, marker) = harness
        .schemas(case, &endpoint_arn, &json!({ "MaxRecords": MAX_RECORDS_MIN }))
        .await;
    assert_eq!(
        first,
        all[..page_size].to_vec(),
        "case {case:?}: expected the first page to carry the first {page_size} schemas, got \
         {first:?}"
    );
    let marker = marker.unwrap_or_else(|| {
        panic!("case {case:?}: expected a marker after a page that does not end the report")
    });

    let (second, next) = harness
        .schemas(
            case,
            &endpoint_arn,
            &json!({ "MaxRecords": MAX_RECORDS_MIN, "Marker": marker }),
        )
        .await;
    assert_eq!(
        (second.clone(), next.clone()),
        (all[page_size..].to_vec(), None),
        "case {case:?}: expected the last page to carry the rest and no marker, got \
         {second:?} {next:?}"
    );
}

/// RULE 3: a refresh is performed BY a replication instance of the account, and one naming
/// none is refused as the absent resource — and so is a refresh of an endpoint the account
/// does not hold, which is also what remains of a refreshed endpoint once it is deleted.
#[tokio::test]
async fn a_refresh_resolves_both_resources_it_is_between() {
    let case = "a refresh of resources the account does not hold";
    let harness = Harness::new();
    harness
        .bucket_holding(case, SOURCE_BUCKET, &source_tables())
        .await;
    let instance_arn = harness
        .available_instance(case, "schema-resolve-instance")
        .await;
    let endpoint_arn = harness
        .endpoint(
            case,
            "schema-resolve-endpoint",
            "source",
            "s3",
            json!({ "S3Settings": { "BucketName": SOURCE_BUCKET } }),
        )
        .await;

    // An endpoint the account does not hold, from the operation that would refresh it.
    let absent_endpoint = absent_arn("NOSUCHENDPOINT0000000000CD");
    let (status, response) = harness
        .dms(
            "RefreshSchemas",
            &json!({
                "EndpointArn": absent_endpoint,
                "ReplicationInstanceArn": instance_arn,
            }),
        )
        .await;
    let answered = (status, error_code(&response), text(&response, "/message"));
    let wanted = (
        400,
        RESOURCE_NOT_FOUND.to_string(),
        format!("No endpoint found for endpointArn {absent_endpoint}"),
    );
    assert_eq!(
        answered, wanted,
        "case {case:?}: expected {wanted:?}, got {answered:?}"
    );

    // A replication instance the account does not hold, which is the other resource the
    // refresh is between.
    let absent_instance = format!("arn:aws:dms:{REGION}:{ACCOUNT}:rep:NOSUCHINSTANCE000000000000");
    let (status, response) = harness
        .dms(
            "RefreshSchemas",
            &json!({
                "EndpointArn": endpoint_arn,
                "ReplicationInstanceArn": absent_instance,
            }),
        )
        .await;
    let answered = (status, error_code(&response), text(&response, "/message"));
    let wanted = (
        400,
        RESOURCE_NOT_FOUND.to_string(),
        REPLICATION_INSTANCE_NOT_FOUND_MESSAGE.to_string(),
    );
    assert_eq!(
        answered, wanted,
        "case {case:?}: expected {wanted:?}, got {answered:?}"
    );

    // Neither refusal persisted anything, so the endpoint still has no refresh at all.
    let (status, response) = harness
        .dms(
            "DescribeRefreshSchemasStatus",
            &json!({ "EndpointArn": endpoint_arn }),
        )
        .await;
    let answered = (status, error_code(&response), text(&response, "/message"));
    let wanted = (
        400,
        INVALID_RESOURCE_STATE.to_string(),
        never_refreshed_message("DescribeRefreshSchemasStatus", &endpoint_arn),
    );
    assert_eq!(
        answered, wanted,
        "case {case:?}: expected the refused refreshes to persist nothing, got {answered:?}"
    );

    // A refresh that IS served is held under its endpoint — and leaves the account with it.
    harness
        .dms_ok(
            case,
            "RefreshSchemas",
            &json!({
                "EndpointArn": endpoint_arn,
                "ReplicationInstanceArn": instance_arn,
            }),
        )
        .await;
    harness
        .dms_ok(
            case,
            "DeleteEndpoint",
            &json!({ "EndpointArn": endpoint_arn }),
        )
        .await;
    let (status, response) = harness
        .dms(
            "DescribeRefreshSchemasStatus",
            &json!({ "EndpointArn": endpoint_arn }),
        )
        .await;
    let answered = (status, error_code(&response), text(&response, "/message"));
    let wanted = (
        400,
        RESOURCE_NOT_FOUND.to_string(),
        endpoint_not_found_message("DescribeRefreshSchemasStatus", &endpoint_arn),
    );
    assert_eq!(
        answered, wanted,
        "case {case:?}: expected a deleted endpoint's refresh to go with it, got {answered:?}"
    );
}
