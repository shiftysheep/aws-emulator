// SPDX-License-Identifier: CC0-1.0

//! What this service PUBLISHES as its records move, asserted over the wire.
//!
//! The RULE under test: **every lifecycle status a FHIR data store enters, and every
//! status a FHIR import or export job enters, is published once onto the account's
//! default EventBridge bus as `source` `aws.healthlake` with a `detail-type` naming the
//! resource and that status, carrying the resource's own identifiers — and, for a job,
//! the location it writes to — in the event's `detail`, so a rule on that bus whose
//! `EventPattern` matches delivers it to that rule's targets.**
//!
//! EventBridge is mounted BESIDE this service on ONE engine, exactly as the assembled
//! router mounts them, so an event published here is matched and logged by that
//! service's OWN `PutEvents` rather than by anything this module asserts about itself.
//! Amazon S3 is mounted too, because a FHIR job reads its input from — and writes its
//! output to — the object store.
//!
//! Nothing below polls a `Describe*` to make a transition happen: the data store's
//! readiness and the jobs' outcomes are observed THROUGH THE BUS, which is the client
//! this rule exists for.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ::serde_json::{json, Value};
use ::service_com_amazonaws_eventbridge_awsevents::state::{
    ComAmazonawsEventbridgeAwseventsState, DeliveredEvent,
};
use ::smithy_server_runtime::MultiServiceRouter;

use super::*;

/// The Region every call below is signed for, and so the Region the published events and
/// the rule that matches them both belong to.
const REGION: &str = "us-east-1";

/// How long a wait for a published event keeps LOOKING before giving up.
///
/// Many times over the spans the clock owes ([`super::super::LIFECYCLE_TRANSITION`],
/// [`super::super::EXPORT_JOB_RUN`], [`super::super::IMPORT_JOB_RUN`]), so a loaded host
/// has room while a fast one never waits for it: what is asserted is that the event
/// arrives at all, never how fast the host runs.
const ARRIVAL_DEADLINE: Duration = Duration::from_secs(60);

/// The bucket every FHIR job below reads from and writes into.
const BUCKET: &str = "healthlake-event-bucket";

/// A `DataAccessRoleArn` satisfying the modelled `IamRoleArn` pattern
/// (`^arn:aws(-[^:]+)?:iam::[0-9]{12}:role/.+$`).
const DATA_ACCESS_ROLE_ARN: &str = "arn:aws:iam::111122223333:role/HealthLakeEvents";

/// A `KmsKeyId` within the modelled `EncryptionKeyID` bounds.
const KMS_KEY_ID: &str = "1234abcd-12ab-34cd-56ef-1234567890ab";

/// This service and the two it reaches, mounted on ONE shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            ::service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            ::service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router, engine }
    }

    /// One `X-Amz-Target` RPC call, answering the HTTP status and the parsed body.
    async fn rpc(
        &self,
        signing_name: &str,
        target_prefix: &str,
        json_version: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host, Signature=0000"
        );
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", host)
            .header("authorization", credential)
            .header(
                "content-type",
                format!("application/x-amz-json-{json_version}"),
            )
            .header("x-amz-target", format!("{target_prefix}.{operation}"))
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = if response.body().is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, payload)
    }

    /// One HealthLake call that must succeed, answering its body.
    async fn healthlake(&self, operation: &str, body: &Value) -> Value {
        let (status, payload) = self
            .rpc("healthlake", "HealthLake", "1.0", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "{operation} must answer 200, got {status}: {payload}"
        );
        payload
    }

    /// One EventBridge call that must succeed, answering its body.
    async fn events(&self, operation: &str, body: &Value) -> Value {
        let (status, payload) = self
            .rpc("events", "AWSEvents", "1.1", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "EventBridge {operation} must answer 200, got {status}: {payload}"
        );
        payload
    }

    /// The routing log EventBridge's own `PutEvents` appends to: every event it accepted
    /// and the rules of the bus whose `EventPattern` matched it.
    fn delivered(&self) -> Vec<DeliveredEvent> {
        self.engine
            .state::<ComAmazonawsEventbridgeAwseventsState>()
            .lock()
            .delivered
            .iter()
            .cloned()
            .collect()
    }

    /// Look at the routing log until every `detail-type` in `wanted` has arrived from
    /// this service, answering the whole log; fail once [`ARRIVAL_DEADLINE`] has passed
    /// without them.
    ///
    /// LOOKING again rather than sleeping for a span: the events are published as the
    /// clock makes each transition due, so waiting for one means waiting for the
    /// CONDITION.
    async fn until_published(&self, case: &str, wanted: &[&str]) -> Vec<DeliveredEvent> {
        let deadline = Instant::now() + ARRIVAL_DEADLINE;
        loop {
            let log = self.delivered();
            let arrived: Vec<String> = log
                .iter()
                .filter(|event| event.source.as_deref() == Some(EVENT_SOURCE))
                .filter_map(|event| event.detail_type.clone())
                .collect();
            if wanted
                .iter()
                .all(|detail_type| arrived.iter().any(|seen| seen == detail_type))
            {
                return log;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the detail-types {wanted:?} at the bus within \
                 {ARRIVAL_DEADLINE:?}, got {arrived:?}"
            );
            ::tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Create the bucket the FHIR jobs below read and write, through Amazon S3's own API.
    async fn create_bucket(&self) {
        let created = self.s3().create_bucket().bucket(BUCKET).send().await;
        assert!(
            created.is_ok(),
            "Amazon S3 must create the job bucket, got {created:?}"
        );
    }

    /// Stage one input object for an import, through Amazon S3's own `PutObject`.
    async fn stage(&self, key: &str, body: &str) {
        let put = self
            .s3()
            .put_object()
            .bucket(BUCKET)
            .key(key)
            .body(::aws_sdk_s3::primitives::ByteStream::from(
                body.as_bytes().to_vec(),
            ))
            .send()
            .await;
        assert!(
            put.is_ok(),
            "Amazon S3 must hold the input object {key}, got {put:?}"
        );
    }

    /// An Amazon S3 client over this emulator's own in-process callback — the seam an
    /// import job reads its input through and an export job writes its output through,
    /// so an object this client holds is the object those jobs see.
    fn s3(&self) -> ::aws_sdk_s3::Client {
        let callback =
            ::smithy_server_runtime::EmbeddedEmulator::from_router(self.router.clone());
        let configuration = ::aws_sdk_s3::Config::builder()
            .behavior_version(::aws_sdk_s3::config::BehaviorVersion::latest())
            .region(::aws_sdk_s3::config::Region::new(REGION))
            .endpoint_url(format!("https://s3.{REGION}.amazonaws.com"))
            .force_path_style(true)
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(::aws_sdk_s3::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_s3::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_s3::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::aws_sdk_s3::Client::from_conf(configuration)
    }
}

/// The events of the routing log this service published under `detail_type`.
fn published<'a>(log: &'a [DeliveredEvent], detail_type: &str) -> Vec<&'a DeliveredEvent> {
    log.iter()
        .filter(|event| event.source.as_deref() == Some(EVENT_SOURCE))
        .filter(|event| event.detail_type.as_deref() == Some(detail_type))
        .collect()
}

/// One event's `detail`, parsed.
fn detail_of(case: &str, event: &DeliveredEvent) -> Value {
    let text = event
        .detail
        .as_deref()
        .unwrap_or_else(|| panic!("case {case:?}: an event must carry a detail, got {event:?}"));
    ::serde_json::from_str(text)
        .unwrap_or_else(|_| panic!("case {case:?}: the detail must be JSON, got {text:?}"))
}

/// RULE: a modelled status value becomes the title-cased words an event's `detail-type`
/// spells it with, for EVERY status the two modelled enums declare — so the name an event
/// is published under is derived from the record's own status and never written per
/// operation.
///
/// The rows are the whole of `smithy_query(query="shape", shape="DatastoreStatus")` and
/// `smithy_query(query="shape", shape="JobStatus")`, so they include the statuses the
/// recorded behaviour did not cite (`CREATE_FAILED`, `COMPLETED_WITH_ERRORS`, the
/// `CANCEL_*` family) as well as the ones it did.
#[test]
fn a_detail_type_is_the_resource_noun_and_the_modelled_status_in_title_case() {
    let datastore_rows = [
        (DatastoreStatus::Creating, "Data Store Creating"),
        (DatastoreStatus::Active, "Data Store Active"),
        (DatastoreStatus::Updating, "Data Store Updating"),
        (DatastoreStatus::Deleting, "Data Store Deleting"),
        (DatastoreStatus::Deleted, "Data Store Deleted"),
    ];
    for (status, expected) in datastore_rows {
        let actual = datastore_detail_type(status);
        assert_eq!(
            actual, expected,
            "case {:?}: expected the detail-type {expected:?}, got {actual:?}",
            status
        );
    }

    let job_rows = [
        (JobStatus::Submitted, "Submitted"),
        (JobStatus::Queued, "Queued"),
        (JobStatus::InProgress, "In Progress"),
        (JobStatus::Completed, "Completed"),
        (JobStatus::CompletedWithErrors, "Completed With Errors"),
        (JobStatus::Failed, "Failed"),
        (JobStatus::CancelSubmitted, "Cancel Submitted"),
        (JobStatus::CancelInProgress, "Cancel In Progress"),
        (JobStatus::CancelCompleted, "Cancel Completed"),
        (JobStatus::CancelFailed, "Cancel Failed"),
    ];
    for (status, tail) in job_rows {
        for (kind, noun) in [(JobKind::Export, "Export Job"), (JobKind::Import, "Import Job")] {
            let expected = format!("{noun} {tail}");
            let actual = kind.detail_type(status);
            assert_eq!(
                actual, expected,
                "case {kind:?}/{status:?}: expected the detail-type {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE: every lifecycle status a data store enters is published onto the account's
/// default bus under `aws.healthlake`, carrying the data store's identifiers, and a rule
/// filtered on the data store's NAME matches each of them — with no further HealthLake
/// call after the one that started the transition.
///
/// The rows are the four statuses one data store's whole life passes through, reached by
/// the two calls that start them.
#[tokio::test]
async fn every_datastore_lifecycle_status_reaches_a_rule_filtered_on_its_name() {
    let emulator = Emulator::new();
    let name = "event-watched-store";
    emulator
        .events(
            "PutRule",
            &json!({
                "Name": "healthlake-datastore-by-name",
                "State": "ENABLED",
                "EventPattern": json!({
                    "source": [EVENT_SOURCE],
                    "detail": { "datastoreName": [name] },
                })
                .to_string(),
            }),
        )
        .await;

    let created = emulator
        .healthlake(
            "CreateFHIRDatastore",
            &json!({ "DatastoreTypeVersion": "R4", "DatastoreName": name }),
        )
        .await;
    let datastore_id = created["DatastoreId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must answer a DatastoreId, got {created}"))
        .to_string();
    let datastore_arn = created["DatastoreArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must answer a DatastoreArn, got {created}"))
        .to_string();
    let datastore_endpoint = created["DatastoreEndpoint"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must answer a DatastoreEndpoint, got {created}"))
        .to_string();

    // The data store becomes usable WITHOUT anybody describing it: the clock owes the
    // transition, and the event for it arrives on the bus.
    emulator
        .until_published("create", &["Data Store Creating", "Data Store Active"])
        .await;

    let deleted = emulator
        .healthlake("DeleteFHIRDatastore", &json!({ "DatastoreId": datastore_id }))
        .await;
    assert_eq!(
        deleted["DatastoreStatus"],
        json!("DELETING"),
        "the delete must answer the transient status, got {deleted}"
    );
    let log = emulator
        .until_published("delete", &["Data Store Deleting", "Data Store Deleted"])
        .await;

    for (case, status) in [
        ("Data Store Creating", "CREATING"),
        ("Data Store Active", "ACTIVE"),
        ("Data Store Deleting", "DELETING"),
        ("Data Store Deleted", "DELETED"),
    ] {
        let events = published(&log, case);
        assert_eq!(
            events.len(),
            1,
            "case {case:?}: exactly one event is owed per status entered, got {} \
             ({events:?})",
            events.len()
        );
        let event = events[0];
        assert_eq!(
            event.bus, DEFAULT_EVENT_BUS,
            "case {case:?}: an event a service generates goes to the account's default bus, \
             got {:?}",
            event.bus
        );
        assert!(
            event.resources.iter().any(|arn| arn == &datastore_arn),
            "case {case:?}: the event must name the data store's ARN in resources, got {:?}",
            event.resources
        );
        assert!(
            event
                .matched_rules
                .iter()
                .any(|rule| rule == "healthlake-datastore-by-name"),
            "case {case:?}: a rule filtered on the data store's name must match, got {:?}",
            event.matched_rules
        );
        let detail = detail_of(case, event);
        assert_eq!(
            detail["datastoreId"],
            json!(datastore_id),
            "case {case:?}: the detail must name the data store, got {detail}"
        );
        assert_eq!(
            detail["datastoreArn"],
            json!(datastore_arn),
            "case {case:?}: the detail must carry the data store's ARN, got {detail}"
        );
        assert_eq!(
            detail["datastoreName"],
            json!(name),
            "case {case:?}: the detail must carry the data store's name, got {detail}"
        );
        assert_eq!(
            detail["datastoreStatus"],
            json!(status),
            "case {case:?}: the detail must report the status the event is about, got {detail}"
        );
        assert_eq!(
            detail["datastoreTypeVersion"],
            json!("R4"),
            "case {case:?}: the detail must carry the FHIR release version, got {detail}"
        );
        assert_eq!(
            detail["datastoreEndpoint"],
            json!(datastore_endpoint),
            "case {case:?}: the detail must carry the data store's endpoint, got {detail}"
        );
    }

    // The differential: a data store that REACHED `ACTIVE` failed at nothing, so no
    // failure event is owed for it.
    for absent in ["Data Store Create Failed", "Data Store Update Failed"] {
        assert!(
            published(&log, absent).is_empty(),
            "case {absent:?}: a data store that reached ACTIVE publishes no failure event, \
             got {:?}",
            published(&log, absent)
        );
    }
}

/// RULE: every status a FHIR import or export job enters is published onto the default
/// bus under `aws.healthlake`, naming the job and the location it writes to, with no
/// further HealthLake call after the start.
///
/// The rows are the two job resources this service owns: they differ in the operation
/// that starts them, what the run reads and writes, and the member the output location
/// is reported under.
#[tokio::test]
async fn every_fhir_job_status_is_published_naming_the_job_and_its_output_location() {
    let emulator = Emulator::new();
    emulator.create_bucket().await;
    emulator
        .stage(
            "input/patients.ndjson",
            &json!({ "resourceType": "Patient", "id": "pat-events" }).to_string(),
        )
        .await;
    emulator
        .events(
            "PutRule",
            &json!({
                "Name": "healthlake-job-events",
                "State": "ENABLED",
                "EventPattern": json!({ "source": [EVENT_SOURCE] }).to_string(),
            }),
        )
        .await;

    let created = emulator
        .healthlake(
            "CreateFHIRDatastore",
            &json!({ "DatastoreTypeVersion": "R4", "DatastoreName": "job-events-store" }),
        )
        .await;
    let datastore_id = created["DatastoreId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must answer a DatastoreId, got {created}"))
        .to_string();
    emulator
        .until_published("the store becomes usable", &["Data Store Active"])
        .await;

    let export_output = json!({
        "S3Configuration": {
            "S3Uri": format!("s3://{BUCKET}/export"),
            "KmsKeyId": KMS_KEY_ID,
        }
    });
    let import_output = json!({
        "S3Configuration": {
            "S3Uri": format!("s3://{BUCKET}/import"),
            "KmsKeyId": KMS_KEY_ID,
        }
    });
    let rows: [(&str, &str, &str, &str, Value); 2] = [
        (
            "export",
            "Export Job",
            "outputDataConfig",
            "export",
            json!({
                "DatastoreId": datastore_id,
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "JobName": "nightly-export",
                "OutputDataConfig": export_output,
            }),
        ),
        (
            "import",
            "Import Job",
            "inputDataConfig",
            "input/",
            json!({
                "DatastoreId": datastore_id,
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "JobName": "nightly-import",
                "InputDataConfig": { "S3Uri": format!("s3://{BUCKET}/input/") },
                "JobOutputDataConfig": import_output,
            }),
        ),
    ];

    for (case, noun, location_member, location_suffix, request) in rows {
        let operation = if case == "export" {
            "StartFHIRExportJob"
        } else {
            "StartFHIRImportJob"
        };
        let started = emulator.healthlake(operation, &request).await;
        let job_id = started["JobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the start must answer a JobId, got {started}"))
            .to_string();
        assert_eq!(
            started["JobStatus"],
            json!("SUBMITTED"),
            "case {case:?}: a started job is answered SUBMITTED, got {started}"
        );

        let submitted = format!("{noun} Submitted");
        let completed = format!("{noun} Completed");
        let log = emulator
            .until_published(case, &[&submitted, &completed])
            .await;

        for (detail_type, status) in [(&submitted, "SUBMITTED"), (&completed, "COMPLETED")] {
            let events: Vec<&DeliveredEvent> = published(&log, detail_type)
                .into_iter()
                .filter(|event| {
                    detail_of(case, event)["jobId"].as_str() == Some(job_id.as_str())
                })
                .collect();
            assert_eq!(
                events.len(),
                1,
                "case {case:?}/{detail_type:?}: exactly one event is owed per status entered, \
                 got {} ({events:?})",
                events.len()
            );
            let event = events[0];
            assert_eq!(
                event.bus, DEFAULT_EVENT_BUS,
                "case {case:?}/{detail_type:?}: the event goes to the default bus, got {:?}",
                event.bus
            );
            assert!(
                event
                    .matched_rules
                    .iter()
                    .any(|rule| rule == "healthlake-job-events"),
                "case {case:?}/{detail_type:?}: a rule on the source must match, got {:?}",
                event.matched_rules
            );
            let detail = detail_of(case, event);
            assert_eq!(
                detail["jobStatus"],
                json!(status),
                "case {case:?}/{detail_type:?}: the detail reports the status, got {detail}"
            );
            assert_eq!(
                detail["datastoreId"],
                json!(datastore_id),
                "case {case:?}/{detail_type:?}: the detail names the data store, got {detail}"
            );
            assert_eq!(
                detail["jobName"],
                json!(format!("nightly-{case}")),
                "case {case:?}/{detail_type:?}: the detail names the job, got {detail}"
            );
            assert_eq!(
                detail[location_member],
                json!({ "s3Uri": format!("s3://{BUCKET}/{location_suffix}") }),
                "case {case:?}/{detail_type:?}: the detail must name the location this job \
                 kind is defined by, got {detail}"
            );
        }
    }
}
