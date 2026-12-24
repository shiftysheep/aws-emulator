// SPDX-License-Identifier: CC0-1.0

//! What a JOB reports about the things it has been rolled out to, over the whole of its
//! rollout.
//!
//! RULE: `Job$jobProcessDetails` carries, per `JobExecutionStatus`, "the number of things"
//! the job's ROLLOUT has handed it to — and a rollout is a process with a duration, not
//! something the create finishes: `JobProcessDetails$processingTargets` is "the target
//! devices to which the job execution is being rolled out. This value will be null after the
//! job execution has finished rolling out to all the target devices"
//! (`smithy_query(query="shape",shape="JobProcessDetails")`). So a job read before its
//! rollout is accounted for reports ZERO in every counter, however many devices it targets
//! and whatever those devices' executions already hold, and once the accounting the clock
//! owes is due the counters report the executions as they stand. A job that something takes
//! out of the rollout before the accounting is due — a cancel — has no thing counted in any
//! status either.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over restJson1
//! `POST /things/{thingName}`, `PUT /jobs/{jobId}`, `PUT /jobs/{jobId}/cancel` and
//! `GET /jobs/{jobId}`, signed for the `iot` signing name — so what is asserted is what a
//! client reads back.
//!
//! Nothing here waits on the clock: the accounting span is brought forward on the stored
//! records ([`account_the_job_rollout`], the state a live service reaches once the span
//! passes), which is the idiom the sibling timeout suites use, so no case sleeps and no
//! assertion depends on how fast the host runs.
//!
//! The tables span what the rule generalises over — how many devices a job targets, which
//! `targetSelection` it rolls out under, and whether the cancel reaches its executions —
//! rather than one recorded request.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::ROLLOUT_ACCOUNTING_SPAN_SECONDS;
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use service_common::iot_job_executions::JobExecutionStore;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request here is signed for.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// Every counter `JobProcessDetails` declares beside `processingTargets`, each documented as
/// "the number of things" in one `JobExecutionStatus`
/// (`smithy_query(query="shape",shape="JobProcessDetails")`).
const COUNTERS: [&str; 8] = [
    "numberOfCanceledThings",
    "numberOfSucceededThings",
    "numberOfFailedThings",
    "numberOfRejectedThings",
    "numberOfQueuedThings",
    "numberOfInProgressThings",
    "numberOfRemovedThings",
    "numberOfTimedOutThings",
];

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name and
/// region: the scope is how the router picks the claiming service.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The `job` member `DescribeJob` reports.
    fn job(&self) -> &Value {
        &self.body["job"]
    }

    /// One counter of the reported `jobProcessDetails`.
    fn counter(&self, member: &str) -> Option<i64> {
        self.job()["jobProcessDetails"][member].as_i64()
    }
}

/// The emulator under test: this service on an engine the case keeps, so the accounting span
/// can be brought forward on the records the handlers wrote.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// One IoT control-plane call (restJson1 over the `iot` signing name).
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
            .expect("the request builds");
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

    /// `CreateThing`: the device a job may target.
    async fn create_thing(&self, thing_name: &str) -> Reply {
        self.call("POST", &format!("/things/{thing_name}"), Some(&json!({})))
            .await
    }

    /// `CreateJob` over `things`, under `target_selection` when the row names one.
    async fn create_job(
        &self,
        job_id: &str,
        things: &[String],
        target_selection: Option<&str>,
    ) -> Reply {
        let mut request = json!({
            "targets": things
                .iter()
                .map(|name| format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/{name}"))
                .collect::<Vec<String>>(),
            "document": r#"{"operation":"reboot"}"#,
        });
        if let Some(selection) = target_selection {
            request["targetSelection"] = json!(selection);
        }
        self.call("PUT", &format!("/jobs/{job_id}"), Some(&request))
            .await
    }

    /// `CancelJob`, optionally forcing the executions a device has already started.
    async fn cancel_job(&self, job_id: &str, force: bool) -> Reply {
        self.call(
            "PUT",
            &format!("/jobs/{job_id}/cancel?force={force}"),
            Some(&json!({ "reasonCode": "OPERATOR_REQUEST" })),
        )
        .await
    }

    /// `DescribeJob`: `GET /jobs/{jobId}`.
    async fn describe_job(&self, job_id: &str) -> Reply {
        self.call("GET", &format!("/jobs/{job_id}"), None).await
    }

    /// Create `count` devices named for `prefix`, and answer their names.
    async fn devices(&self, case: &str, prefix: &str, count: usize) -> Vec<String> {
        let mut names = Vec::new();
        for index in 0..count {
            let thing_name = format!("{prefix}-{index}");
            let created = self.create_thing(&thing_name).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the target device must be registrable, got {} {:?}",
                created.status, created.body
            );
            names.push(thing_name);
        }
        names
    }
}

/// Bring the ACCOUNTING of `job_id`'s rollout forward on the stored executions: every one of
/// them was queued a whole accounting span ago, which is the state a live service reaches
/// once that span passes.
///
/// It is how a case reaches the far side of the span without waiting on the clock — the idiom
/// the sibling timeout suites use for a deadline — and it writes only the instant the rollout
/// is accounted from, so what the counters then report is what the records hold.
pub(crate) fn account_the_job_rollout(engine: &Arc<engine::InMemoryEngine>, job_id: &str) {
    let store = engine.state::<JobExecutionStore>();
    let mut store = store.lock();
    let executions: Vec<(String, i64)> = store
        .executions_of_job(job_id)
        .map(|record| (record.thing_name.clone(), record.execution_number))
        .collect();
    for (thing_name, execution_number) in executions {
        let Some(index) = store.execution_index(&thing_name, job_id, Some(execution_number)) else {
            continue;
        };
        if let Some(record) = store.record_mut(&thing_name, index) {
            record.queued_at -= ROLLOUT_ACCOUNTING_SPAN_SECONDS;
        }
    }
}

/// Assert every counter of the reported `jobProcessDetails` is present and reports
/// `expected` for the statuses named in `counted`, and zero for every other.
fn assert_counters(case: &str, reply: &Reply, counted: &[(&str, i64)]) {
    for member in COUNTERS {
        let expected = counted
            .iter()
            .find(|(name, _)| *name == member)
            .map_or(0, |(_, count)| *count);
        let actual = reply.counter(member);
        assert_eq!(
            actual,
            Some(expected),
            "case {case:?}: expected jobProcessDetails.{member} == {expected}, got {actual:?} \
             in {:?}",
            reply.job()["jobProcessDetails"]
        );
    }
    assert!(
        reply.job()["jobProcessDetails"].get("processingTargets").is_none(),
        "case {case:?}: expected no processingTargets, got {:?}",
        reply.job()["jobProcessDetails"]
    );
}

/// RULE: a job read before the accounting of its rollout is due reports ZERO in every
/// counter, and once that accounting is due it reports the executions its targets hold.
///
/// The rows span the fan-out (one, two and three devices) and the `targetSelection` the job
/// rolls out under, neither of which changes when the rollout is accounted for.
#[tokio::test]
async fn a_jobs_counters_report_the_rollout_its_accounting_has_reached() {
    // (case, jobId, how many devices the job targets, the targetSelection it names)
    let rows: [(&str, &str, usize, Option<&str>); 4] = [
        ("one device, no selection named", "accounting-one", 1, None),
        (
            "two devices, rolling out as a snapshot",
            "accounting-two",
            2,
            Some("SNAPSHOT"),
        ),
        (
            "three devices, rolling out continuously",
            "accounting-three",
            3,
            Some("CONTINUOUS"),
        ),
        (
            "one device, rolling out continuously",
            "accounting-one-continuous",
            1,
            Some("CONTINUOUS"),
        ),
    ];
    let emulator = Emulator::new();

    for (case, job_id, device_count, target_selection) in rows {
        let devices = emulator.devices(case, job_id, device_count).await;
        let created = emulator
            .create_job(job_id, &devices, target_selection)
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob answered {} {:?}",
            created.status, created.body
        );

        // Before the accounting is due: the job exists, its targets are reported, and no
        // thing is counted in any status.
        let before = emulator.describe_job(job_id).await;
        assert_eq!(
            before.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            before.status, before.body
        );
        assert_eq!(
            before.job()["targets"].as_array().map(Vec::len),
            Some(device_count),
            "case {case:?}: expected the job to report its {device_count} target(s), got {:?}",
            before.job()["targets"]
        );
        assert_counters(case, &before, &[]);

        // Once it is due: every targeted device is counted, in the status its execution
        // holds, which for a device that has not taken the work up is QUEUED.
        account_the_job_rollout(&emulator.engine, job_id);
        let after = emulator.describe_job(job_id).await;
        assert_counters(
            case,
            &after,
            &[("numberOfQueuedThings", device_count as i64)],
        );
    }
}

/// RULE: a cancel of the JOB before the accounting of its rollout is due leaves no thing
/// counted as having cancelled the job — `numberOfCanceledThings` is "the number of things
/// that cancelled the job", and a rollout nothing was accounted for handed the job to none —
/// while a cancel after the accounting is due counts the executions it reached.
///
/// The rows span the fan-out and the `force` flag the cancel carries, which decides which
/// executions it reaches and not whether they are counted.
#[tokio::test]
async fn a_cancel_counts_only_the_things_the_accounted_rollout_reached() {
    // (case, jobId, how many devices the job targets, the cancel's force flag)
    let rows: [(&str, &str, usize, bool); 4] = [
        ("one device, cancelled", "cancel-one", 1, false),
        ("two devices, cancelled", "cancel-two", 2, false),
        ("three devices, cancelled", "cancel-three", 3, false),
        ("one device, force-cancelled", "cancel-forced", 1, true),
    ];
    let emulator = Emulator::new();

    for (case, job_id, device_count, force) in rows {
        let devices = emulator.devices(case, job_id, device_count).await;
        let created = emulator.create_job(job_id, &devices, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob answered {} {:?}",
            created.status, created.body
        );

        let cancelled = emulator.cancel_job(job_id, force).await;
        assert_eq!(
            cancelled.status, 200,
            "case {case:?}: CancelJob answered {} {:?}",
            cancelled.status, cancelled.body
        );

        // The job is cancelled, and nothing was accounted as rolled out to: no counter
        // moved, the cancelled bucket least of all.
        let before = emulator.describe_job(job_id).await;
        assert_eq!(
            before.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            before.status, before.body
        );
        assert_counters(case, &before, &[]);

        // Once the accounting is due, the executions the cancel reached are counted in the
        // status it left them in.
        account_the_job_rollout(&emulator.engine, job_id);
        let after = emulator.describe_job(job_id).await;
        assert_counters(
            case,
            &after,
            &[("numberOfCanceledThings", device_count as i64)],
        );
    }
}
