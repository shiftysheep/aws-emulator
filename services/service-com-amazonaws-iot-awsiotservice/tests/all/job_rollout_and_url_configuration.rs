// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the CONFIGURATION a job is deployed under —
//! `jobExecutionsRolloutConfig` and `presignedUrlConfig` — over every wire path that states
//! one.
//!
//! The rule under test: a configuration structure a create or an update ACCEPTS is part of
//! the job, so every reader of that job reports it back unchanged, member for member; naming
//! the structure on an update replaces the one the job carries, and omitting it leaves that
//! configuration as it was. The structures are reported for every job — each member of each
//! one is optional, so a job whose creator configured none reports the EMPTY structure
//! rather than no member. The job an OTA update deploys is the same job: the rollout and
//! pre-signed URL configuration the update states reaches it, so `DescribeJob` on
//! `GetOTAUpdate`'s `awsIotJobId` reports what the update configured.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! `PUT /jobs/{jobId}` (`CreateJob`), `PATCH /jobs/{jobId}` (`UpdateJob`), `GET
//! /jobs/{jobId}` (`DescribeJob`), `POST /otaUpdates/{otaUpdateId}` (`CreateOTAUpdate`) and
//! `GET /otaUpdates/{otaUpdateId}` (`GetOTAUpdate`), signed for the `iot` signing name — so
//! what is asserted is what an AWS SDK client reads back.
//!
//! The tables span what the rule generalises over rather than one recorded request: a rate
//! stated as a ceiling alone, as a growing rate alone and as both, each alternative member
//! of the growing rate's `rateIncreaseCriteria`, the published bounds of
//! `maximumPerMinute` (`range min 1`) and of `expiresInSec` ("Valid values are 60 - 3600"),
//! a structure stating no member at all, and a create that states neither structure.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = "000000000000";
/// The region the harness signs for. None of this behaviour is regional.
const REGION: &str = "us-east-1";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name: the
/// scope is how the router picks the claiming service.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what these cases read.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The value at `pointer`, or `Value::Null` where the answer carries none — so an
    /// assertion can tell an absent member from one carrying `{}`.
    fn at(&self, pointer: &str) -> Value {
        self.body.pointer(pointer).cloned().unwrap_or(Value::Null)
    }

    fn text(&self, pointer: &str) -> Option<String> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    async fn create_thing(&self, thing_name: &str) -> Reply {
        self.call("POST", &format!("/things/{thing_name}"), Some(&json!({})))
            .await
    }

    async fn create_job(&self, job_id: &str, request: &Value) -> Reply {
        self.call("PUT", &format!("/jobs/{job_id}"), Some(request))
            .await
    }

    async fn update_job(&self, job_id: &str, request: &Value) -> Reply {
        self.call("PATCH", &format!("/jobs/{job_id}"), Some(request))
            .await
    }

    async fn describe_job(&self, job_id: &str) -> Reply {
        self.call("GET", &format!("/jobs/{job_id}"), None).await
    }

    async fn create_ota_update(&self, ota_update_id: &str, request: &Value) -> Reply {
        self.call(
            "POST",
            &format!("/otaUpdates/{ota_update_id}"),
            Some(request),
        )
        .await
    }

    async fn get_ota_update(&self, ota_update_id: &str) -> Reply {
        self.call("GET", &format!("/otaUpdates/{ota_update_id}"), None)
            .await
    }
}

/// The document every job below deploys: a job is created with one of `document` or
/// `documentSource`, and the configuration under test is independent of which.
const JOB_DOCUMENT: &str = r#"{"operation":"reboot"}"#;

/// The ARN a `targets` entry names a device by.
fn thing_arn(thing_name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/{thing_name}")
}

/// Every form `jobExecutionsRolloutConfig` takes on the wire, as the tables below state it.
///
/// The members come from the model
/// (`smithy_query(query="shape",shape="JobExecutionsRolloutConfig,ExponentialRolloutRate,
/// RateIncreaseCriteria")`): `maximumPerMinute` (`MaxJobExecutionsPerMin`, `range min 1`)
/// and `exponentialRate`, whose own `baseRatePerMinute`, `incrementFactor` and
/// `rateIncreaseCriteria` are `@required` and whose criteria state
/// `numberOfNotifiedThings` or `numberOfSucceededThings`.
fn rollout_cases() -> Vec<(&'static str, Value)> {
    vec![
        ("a ceiling alone", json!({ "maximumPerMinute": 7 })),
        (
            "the smallest ceiling the range admits",
            json!({ "maximumPerMinute": 1 }),
        ),
        (
            "a growing rate alone, raised on notified things",
            json!({
                "exponentialRate": {
                    "baseRatePerMinute": 20,
                    "incrementFactor": 2.5,
                    "rateIncreaseCriteria": { "numberOfNotifiedThings": 5 },
                },
            }),
        ),
        (
            "both, the growing rate raised on succeeded things",
            json!({
                "maximumPerMinute": 250,
                "exponentialRate": {
                    "baseRatePerMinute": 1,
                    "incrementFactor": 1.5,
                    "rateIncreaseCriteria": { "numberOfSucceededThings": 3 },
                },
            }),
        ),
        ("a structure stating no member", json!({})),
    ]
}

/// Every form `presignedUrlConfig` takes: its `roleArn` and its `expiresInSec`, whose
/// documentation publishes the span "Valid values are 60 - 3600, the default value is 1800
/// seconds" (`smithy_query(query="shape",shape="PresignedUrlConfig")`).
fn presigned_url_cases() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a role and the shortest published span",
            json!({
                "roleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/IoTJobPresigner"),
                "expiresInSec": 60,
            }),
        ),
        (
            "a span alone, the longest published one",
            json!({ "expiresInSec": 3600 }),
        ),
        (
            "a role alone",
            json!({ "roleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/OtherPresigner") }),
        ),
        ("a structure stating no member", json!({})),
    ]
}

/// RULE: the configuration a create states is the configuration every reader of the job
/// reports, member for member — and a job whose create stated none reports the empty
/// structure, since every member of each structure is optional.
#[tokio::test]
async fn the_configuration_a_create_states_reads_back_through_describe_job() {
    let emulator = Emulator::new();
    let thing_name = "rollout-sensor";
    assert_eq!(
        emulator.create_thing(thing_name).await.status,
        200,
        "the device every job below targets must be registered"
    );

    for (index, ((rollout_case, rollout), (url_case, presigned_url))) in rollout_cases()
        .into_iter()
        .zip(presigned_url_cases().into_iter().cycle())
        .enumerate()
    {
        let case = format!("{rollout_case} / {url_case}");
        let job_id = format!("configured-job-{index}");
        let created = emulator
            .create_job(
                &job_id,
                &json!({
                    "targets": [thing_arn(thing_name)],
                    "targetSelection": "SNAPSHOT",
                    "document": JOB_DOCUMENT,
                    "jobExecutionsRolloutConfig": rollout.clone(),
                    "presignedUrlConfig": presigned_url.clone(),
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateJob to answer 200, got {created:?}"
        );

        let read = emulator.describe_job(&job_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected DescribeJob to answer 200, got {read:?}"
        );
        assert_eq!(
            read.at("/job/jobExecutionsRolloutConfig"),
            rollout,
            "case {case:?}: expected the rollout configuration as created, got {:?}",
            read.at("/job/jobExecutionsRolloutConfig")
        );
        assert_eq!(
            read.at("/job/presignedUrlConfig"),
            presigned_url,
            "case {case:?}: expected the pre-signed URL configuration as created, got {:?}",
            read.at("/job/presignedUrlConfig")
        );
    }

    // A create that states neither structure: each is still reported, empty, because every
    // member of each one is optional — a reader never has to tell an absent structure from
    // one nothing configured.
    let job_id = "unconfigured-job";
    assert_eq!(
        emulator
            .create_job(
                job_id,
                &json!({
                    "targets": [thing_arn(thing_name)],
                    "targetSelection": "SNAPSHOT",
                    "document": JOB_DOCUMENT,
                }),
            )
            .await
            .status,
        200,
        "case \"neither structure\": expected CreateJob to answer 200"
    );
    let read = emulator.describe_job(job_id).await;
    assert_eq!(
        (
            read.at("/job/jobExecutionsRolloutConfig"),
            read.at("/job/presignedUrlConfig")
        ),
        (json!({}), json!({})),
        "case \"neither structure\": expected both structures reported empty, got {read:?}"
    );
}

/// RULE: naming a configuration structure on an update REPLACES the one the job carries,
/// and omitting it leaves that configuration as it was.
#[tokio::test]
async fn an_update_replaces_the_configuration_it_states_and_leaves_the_rest() {
    let emulator = Emulator::new();
    let thing_name = "update-sensor";
    assert_eq!(
        emulator.create_thing(thing_name).await.status,
        200,
        "the device the job targets must be registered"
    );

    let job_id = "reconfigured-job";
    let created_rollout = json!({ "maximumPerMinute": 7 });
    let created_url = json!({ "expiresInSec": 900 });
    assert_eq!(
        emulator
            .create_job(
                job_id,
                &json!({
                    "targets": [thing_arn(thing_name)],
                    "targetSelection": "SNAPSHOT",
                    "document": JOB_DOCUMENT,
                    "jobExecutionsRolloutConfig": created_rollout.clone(),
                    "presignedUrlConfig": created_url.clone(),
                }),
            )
            .await
            .status,
        200,
        "the job every row updates must be creatable"
    );

    // (case, the update's body, the rollout config then reported, the URL config then
    // reported) — the rows span an update that names one structure, the other, both, and
    // neither.
    let rows: Vec<(&str, Value, Value, Value)> = vec![
        (
            "the rollout rate alone",
            json!({ "jobExecutionsRolloutConfig": { "maximumPerMinute": 42 } }),
            json!({ "maximumPerMinute": 42 }),
            created_url.clone(),
        ),
        (
            "the URL configuration alone",
            json!({ "presignedUrlConfig": { "expiresInSec": 3600 } }),
            json!({ "maximumPerMinute": 42 }),
            json!({ "expiresInSec": 3600 }),
        ),
        (
            "neither structure",
            json!({ "description": "left as configured" }),
            json!({ "maximumPerMinute": 42 }),
            json!({ "expiresInSec": 3600 }),
        ),
        (
            "both, the rate restated as a growing one",
            json!({
                "jobExecutionsRolloutConfig": {
                    "exponentialRate": {
                        "baseRatePerMinute": 2,
                        "incrementFactor": 3.5,
                        "rateIncreaseCriteria": { "numberOfSucceededThings": 9 },
                    },
                },
                "presignedUrlConfig": { "expiresInSec": 60 },
            }),
            json!({
                "exponentialRate": {
                    "baseRatePerMinute": 2,
                    "incrementFactor": 3.5,
                    "rateIncreaseCriteria": { "numberOfSucceededThings": 9 },
                },
            }),
            json!({ "expiresInSec": 60 }),
        ),
        (
            "a rollout structure stating no member replaces the rate with none",
            json!({ "jobExecutionsRolloutConfig": {} }),
            json!({}),
            json!({ "expiresInSec": 60 }),
        ),
    ];

    for (case, update, rollout, presigned_url) in rows {
        let updated = emulator.update_job(job_id, &update).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected UpdateJob to answer 200, got {updated:?}"
        );
        let read = emulator.describe_job(job_id).await;
        assert_eq!(
            (
                read.at("/job/jobExecutionsRolloutConfig"),
                read.at("/job/presignedUrlConfig")
            ),
            (rollout.clone(), presigned_url.clone()),
            "case {case:?}: expected {rollout} and {presigned_url}, got {read:?}"
        );
    }
}

/// RULE: the job an OTA update deploys is the same job, so the rollout and pre-signed URL
/// configuration the update states reaches it — `DescribeJob` on `GetOTAUpdate`'s
/// `awsIotJobId` reports what the update configured, and `GetOTAUpdate` reports the same
/// values on the update itself.
#[tokio::test]
async fn an_ota_updates_configuration_reaches_the_job_it_deploys() {
    let emulator = Emulator::new();
    let thing_name = "ota-sensor";
    assert_eq!(
        emulator.create_thing(thing_name).await.status,
        200,
        "the device every update below targets must be registered"
    );

    // (case, awsJobExecutionsRolloutConfig, awsJobPresignedUrlConfig) — the rows span the
    // forms that plane's own structures take (`AwsJobExecutionsRolloutConfig` mirrors the
    // job's, and `AwsJobPresignedUrlConfig` states the span alone).
    let rows: Vec<(&str, &str, Value, Value)> = vec![
        (
            "a ceiling and a URL span",
            "ota-ceiling",
            json!({ "maximumPerMinute": 7 }),
            json!({ "expiresInSec": 900 }),
        ),
        (
            "a growing rate and the shortest published span",
            "ota-growing",
            json!({
                "exponentialRate": {
                    "baseRatePerMinute": 5,
                    "incrementFactor": 2.5,
                    "rateIncreaseCriteria": { "numberOfNotifiedThings": 4 },
                },
            }),
            json!({ "expiresInSec": 60 }),
        ),
    ];

    for (case, ota_update_id, rollout, presigned_url) in rows {
        let created = emulator
            .create_ota_update(
                ota_update_id,
                &json!({
                    "targets": [thing_arn(thing_name)],
                    "targetSelection": "SNAPSHOT",
                    "roleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/IoTOtaUpdateRole"),
                    "awsJobExecutionsRolloutConfig": rollout.clone(),
                    "awsJobPresignedUrlConfig": presigned_url.clone(),
                    "files": [{
                        "fileName": "firmware.bin",
                        "fileType": 0,
                        "fileVersion": "1.0.0",
                        "fileLocation": {
                            "s3Location": { "bucket": "ota-images", "key": "firmware.bin" },
                        },
                    }],
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateOTAUpdate to answer 200, got {created:?}"
        );

        let update = emulator.get_ota_update(ota_update_id).await;
        assert_eq!(
            update.status, 200,
            "case {case:?}: expected GetOTAUpdate to answer 200, got {update:?}"
        );
        assert_eq!(
            (
                update.at("/otaUpdateInfo/awsJobExecutionsRolloutConfig"),
                update.at("/otaUpdateInfo/awsJobPresignedUrlConfig")
            ),
            (rollout.clone(), presigned_url.clone()),
            "case {case:?}: expected the update to report what it was created with, got \
             {update:?}"
        );

        let job_id = update
            .text("/otaUpdateInfo/awsIotJobId")
            .unwrap_or_else(|| panic!("case {case:?}: the update must report its job's id"));
        let read = emulator.describe_job(&job_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected DescribeJob on {job_id} to answer 200, got {read:?}"
        );
        // The same configuration, in the shapes the JOB reports it with.
        assert_eq!(
            read.at("/job/jobExecutionsRolloutConfig"),
            rollout,
            "case {case:?}: expected the backing job to carry the update's rollout \
             configuration, got {:?}",
            read.at("/job/jobExecutionsRolloutConfig")
        );
        assert_eq!(
            read.at("/job/presignedUrlConfig"),
            presigned_url,
            "case {case:?}: expected the backing job to carry the update's pre-signed URL \
             span, got {:?}",
            read.at("/job/presignedUrlConfig")
        );
    }
}
