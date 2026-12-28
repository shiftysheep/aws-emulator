// SPDX-License-Identifier: CC0-1.0

//! What a JOB reports about the things it has been rolled out to, over the whole of its
//! rollout.
//!
//! RULE: `Job$jobProcessDetails` carries, per `JobExecutionStatus`, "the number of things"
//! whose execution of the job holds that status AS OF THE READ — `numberOfQueuedThings` is
//! "the number of things that are awaiting execution of the job", `numberOfInProgressThings`
//! "the number of things currently executing the job", `numberOfSucceededThings` "the number
//! of things which successfully completed the job", and so on for every one of the eight
//! statuses the enum declares (`smithy_query(query="shape",
//! shape="JobProcessDetails,JobExecutionStatus")`). So the counters are a tally of the very
//! execution records the per-device readers report, taken when the job is read: a device
//! handed the work again as a further attempt holds a record of its own, counted beside the
//! attempt it retries, and no counter lags behind the records.
//!
//! A target is counted once the job's own FAN-OUT has reached it, which is the sibling suite's
//! rule (`crate::job_rollout_counters_follow_the_fanout`); every case here is about WHICH
//! bucket a reached target lands in, so each settles the fan-out
//! ([`Emulator::settle_rollout`]) rather than waiting for it.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over restJson1
//! `POST /things/{thingName}`, `PUT /jobs/{jobId}`, `PUT /jobs/{jobId}/cancel` and
//! `GET /jobs/{jobId}`, signed for the `iot` signing name — so what is asserted is what a
//! client reads back. Statuses only the device-facing plane reaches are written onto the
//! stored records ([`Emulator::set_execution_status`], [`Emulator::add_attempt`]), the idiom
//! the sibling job suites use, so nothing here waits on the clock.
//!
//! The tables span what the rule generalises over — which status an execution holds, how many
//! devices a job targets, which `targetSelection` it rolls out under, how many attempts one
//! device has made of it, and whether a cancel reached its executions — rather than one
//! recorded request.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use service_common::iot_job_executions::{now_epoch_seconds, JobExecutionStore};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request here is signed for.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// Every counter `JobProcessDetails` declares beside `processingTargets`, each documented as
/// "the number of things" in one `JobExecutionStatus`
/// (`smithy_query(query="shape",shape="JobProcessDetails")`).
pub(crate) const COUNTERS: [&str; 8] = [
    "numberOfCanceledThings",
    "numberOfSucceededThings",
    "numberOfFailedThings",
    "numberOfRejectedThings",
    "numberOfQueuedThings",
    "numberOfInProgressThings",
    "numberOfRemovedThings",
    "numberOfTimedOutThings",
];

/// Every `JobExecutionStatus` the model declares, with the `JobProcessDetails` member that
/// counts the things holding it (`smithy_query(query="shape",
/// shape="JobExecutionStatus,JobProcessDetails")`) — the whole enum, so no status is counted
/// into the wrong member or into none.
pub(crate) const STATUS_COUNTERS: [(&str, &str); 8] = [
    ("QUEUED", "numberOfQueuedThings"),
    ("IN_PROGRESS", "numberOfInProgressThings"),
    ("SUCCEEDED", "numberOfSucceededThings"),
    ("FAILED", "numberOfFailedThings"),
    ("TIMED_OUT", "numberOfTimedOutThings"),
    ("REJECTED", "numberOfRejectedThings"),
    ("REMOVED", "numberOfRemovedThings"),
    ("CANCELED", "numberOfCanceledThings"),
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
pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) body: Value,
}

impl Reply {
    /// The `job` member `DescribeJob` reports.
    pub(crate) fn job(&self) -> &Value {
        &self.body["job"]
    }

    /// One counter of the reported `jobProcessDetails`.
    pub(crate) fn counter(&self, member: &str) -> Option<i64> {
        self.job()["jobProcessDetails"][member].as_i64()
    }
}

/// The emulator under test: this service on an engine the case keeps, so a status only the
/// device-facing plane reaches can be written onto the records the handlers wrote.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    pub(crate) fn new() -> Self {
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
    pub(crate) async fn create_job(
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
    pub(crate) async fn cancel_job(&self, job_id: &str, force: bool) -> Reply {
        self.call(
            "PUT",
            &format!("/jobs/{job_id}/cancel?force={force}"),
            Some(&json!({ "reasonCode": "OPERATOR_REQUEST" })),
        )
        .await
    }

    /// `DescribeJob`: `GET /jobs/{jobId}`.
    pub(crate) async fn describe_job(&self, job_id: &str) -> Reply {
        self.call("GET", &format!("/jobs/{job_id}"), None).await
    }

    /// `ListJobExecutionsForJob`: `GET /jobs/{jobId}/things`, narrowed to one
    /// `JobExecutionStatus` when the caller names one — the per-execution view of the very
    /// records a job's counters are a tally of.
    pub(crate) async fn list_job_executions_for_job(
        &self,
        job_id: &str,
        status: Option<&str>,
    ) -> Reply {
        let path = match status {
            Some(status) => format!("/jobs/{job_id}/things?status={status}"),
            None => format!("/jobs/{job_id}/things"),
        };
        self.call("GET", &path, None).await
    }

    /// Create `count` devices named for `prefix`, and answer their names.
    pub(crate) async fn devices(&self, case: &str, prefix: &str, count: usize) -> Vec<String> {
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

    /// Account the current status of every execution of `job_id` for at this instant — the
    /// state a caller that waited the job's fan-out out would find, without the test
    /// sleeping for it ([`JobExecutionRecord::count_progress_at`]).
    pub(crate) fn settle_rollout(&self, job_id: &str) {
        let store = self.engine.state::<JobExecutionStore>();
        let mut store = store.lock();
        let now = now_epoch_seconds();
        for record in store.things.values_mut().flatten() {
            if record.job_id == job_id {
                record.count_progress_at(now);
            }
        }
    }

    /// Put the device's latest execution of `job_id` in `status`, as the device-facing plane
    /// reporting on it would: a case reaches a status this service's own calls never write
    /// without driving a second service.
    pub(crate) fn set_execution_status(&self, thing_name: &str, job_id: &str, status: &str) {
        let store = self.engine.state::<JobExecutionStore>();
        let mut store = store.lock();
        let now = now_epoch_seconds();
        let index = store
            .execution_index(thing_name, job_id, None)
            .unwrap_or_else(|| panic!("{thing_name} must hold an execution of {job_id}"));
        let record = store
            .record_mut(thing_name, index)
            .expect("the index came from this store");
        record.status = status.to_string();
        record.last_updated_at = now;
        // A device's own report is accounted for when it arrives, which is what the
        // device-facing plane records for one.
        record.count_progress_at(now);
    }

    /// Hand the device the work of `job_id` AGAIN, as a further attempt holding `status`: a
    /// record of its own beside the attempt it retries, which is what a job's
    /// `jobExecutionsRetryConfig` makes due when an attempt fails.
    pub(crate) fn add_attempt(&self, thing_name: &str, job_id: &str, status: &str) {
        let store = self.engine.state::<JobExecutionStore>();
        let mut store = store.lock();
        let index = store
            .execution_index(thing_name, job_id, None)
            .unwrap_or_else(|| panic!("{thing_name} must hold an execution of {job_id}"));
        let previous = store
            .record(thing_name, index)
            .expect("the index came from this store")
            .clone();
        let execution_number = store.next_execution_number(thing_name, job_id);
        let mut attempt = previous.next_attempt(execution_number, now_epoch_seconds());
        attempt.status = status.to_string();
        // The row's status is what the device reported for the attempt it was handed, and a
        // device's own report is accounted for when it arrives.
        attempt.count_progress_at(now_epoch_seconds());
        store
            .try_insert_execution(attempt)
            .unwrap_or_else(|refusal| panic!("queueing a further attempt: {refusal}"));
    }
}

/// Assert every counter of the reported `jobProcessDetails` is present and reports the count
/// `counted` names for its status, and zero for every other.
pub(crate) fn assert_counters(case: &str, reply: &Reply, counted: &[(&str, i64)]) {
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
        reply.job()["jobProcessDetails"]
            .get("processingTargets")
            .is_none(),
        "case {case:?}: expected no processingTargets, got {:?}",
        reply.job()["jobProcessDetails"]
    );
}

/// RULE: every `JobExecutionStatus` is counted into the `JobProcessDetails` member documented
/// as the number of things holding it, and into no other.
///
/// The rows are the whole enum, including the statuses a completed rollout leaves behind and
/// the ones only a device's report or the service's own timer reaches.
#[tokio::test]
async fn every_status_is_counted_into_the_member_declared_for_it() {
    let emulator = Emulator::new();

    for (status, member) in STATUS_COUNTERS {
        let case = format!("a single thing whose execution is {status}");
        let job_id = format!("status-{}", status.to_ascii_lowercase());
        let devices = emulator.devices(&case, &job_id, 1).await;
        let created = emulator.create_job(&job_id, &devices, Some("SNAPSHOT")).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob answered {} {:?}",
            created.status, created.body
        );

        emulator.set_execution_status(&devices[0], &job_id, status);

        let described = emulator.describe_job(&job_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            described.status, described.body
        );
        assert_counters(&case, &described, &[(member, 1)]);
    }
}

/// RULE: a job counts every target whose execution the rollout holds, as of the read — so the
/// targets a create queued are counted as awaiting the job straight away, with no lag between
/// the records a device's own reader reports and the job's aggregate of them.
///
/// The rows span the fan-out (one, two and three devices) and the `targetSelection` the job
/// rolls out under, neither of which changes what is counted.
#[tokio::test]
async fn a_jobs_counters_report_the_executions_its_targets_hold() {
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

        // Every targeted device is counted once the job's fan-out has reached it, in the
        // status its execution holds, which for a device that has not taken the work up is
        // QUEUED.
        emulator.settle_rollout(job_id);
        let queued = emulator.describe_job(job_id).await;
        assert_eq!(
            queued.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            queued.status, queued.body
        );
        assert_eq!(
            queued.job()["targets"].as_array().map(Vec::len),
            Some(device_count),
            "case {case:?}: expected the job to report its {device_count} target(s), got {:?}",
            queued.job()["targets"]
        );
        assert_counters(
            case,
            &queued,
            &[("numberOfQueuedThings", device_count as i64)],
        );

        // One device takes the work up: the counters follow the records it holds, the
        // thing moving out of the queued bucket as it enters the in-progress one.
        emulator.set_execution_status(&devices[0], job_id, "IN_PROGRESS");
        let started = emulator.describe_job(job_id).await;
        assert_counters(
            case,
            &started,
            &[
                ("numberOfQueuedThings", device_count as i64 - 1),
                ("numberOfInProgressThings", 1),
            ],
        );

        // And once it reports the work done, in the succeeded one.
        emulator.set_execution_status(&devices[0], job_id, "SUCCEEDED");
        let succeeded = emulator.describe_job(job_id).await;
        assert_counters(
            case,
            &succeeded,
            &[
                ("numberOfQueuedThings", device_count as i64 - 1),
                ("numberOfSucceededThings", 1),
            ],
        );
    }
}

/// One row of the ATTEMPTS table: a job, the status each of its devices' first attempt holds,
/// the further attempts the first device made of it, and what the job must then count.
struct AttemptCase {
    case: &'static str,
    job_id: &'static str,
    /// One status per targeted device, for that device's first attempt.
    first_attempts: &'static [&'static str],
    /// The further attempts device 0 was handed, in the order they were queued.
    further_attempts: &'static [&'static str],
    /// The counters that must be non-zero, each with its count; every other must be 0.
    expected: &'static [(&'static str, i64)],
}

/// RULE: each ATTEMPT a device has made of the job is counted in the status that attempt
/// holds, so an attempt that failed stays counted beside the retry that replaced it.
///
/// The rows span how the attempts of one job are spread over its devices and over the
/// statuses they ended in: one device retried once, one device retried twice, and a job whose
/// devices ended in three different statuses at once.
#[tokio::test]
async fn every_attempt_of_a_device_is_counted_in_the_status_it_holds() {
    let rows: [AttemptCase; 4] = [
        AttemptCase {
            case: "one device, a failed attempt retried into a success",
            job_id: "attempt-retry",
            first_attempts: &["FAILED"],
            further_attempts: &["SUCCEEDED"],
            expected: &[("numberOfFailedThings", 1), ("numberOfSucceededThings", 1)],
        },
        AttemptCase {
            case: "one device, two failed attempts and a success",
            job_id: "attempt-retry-twice",
            first_attempts: &["FAILED"],
            further_attempts: &["FAILED", "SUCCEEDED"],
            expected: &[("numberOfFailedThings", 2), ("numberOfSucceededThings", 1)],
        },
        AttemptCase {
            case: "two devices, one rejecting and one retried into a success",
            job_id: "attempt-rejected-beside-retry",
            first_attempts: &["FAILED", "REJECTED"],
            further_attempts: &["SUCCEEDED"],
            expected: &[
                ("numberOfFailedThings", 1),
                ("numberOfSucceededThings", 1),
                ("numberOfRejectedThings", 1),
            ],
        },
        AttemptCase {
            case: "three devices, one timed out, one cancelled and one still queued",
            job_id: "attempt-mixed",
            first_attempts: &["TIMED_OUT", "CANCELED", "QUEUED"],
            further_attempts: &[],
            expected: &[
                ("numberOfTimedOutThings", 1),
                ("numberOfCanceledThings", 1),
                ("numberOfQueuedThings", 1),
            ],
        },
    ];
    let emulator = Emulator::new();

    for row in rows {
        let AttemptCase {
            case,
            job_id,
            first_attempts,
            further_attempts,
            expected,
        } = row;
        let devices = emulator.devices(case, job_id, first_attempts.len()).await;
        let created = emulator
            .create_job(job_id, &devices, Some("SNAPSHOT"))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob answered {} {:?}",
            created.status, created.body
        );

        for (device, status) in devices.iter().zip(first_attempts) {
            emulator.set_execution_status(device, job_id, status);
        }
        for status in further_attempts {
            emulator.add_attempt(&devices[0], job_id, status);
        }

        let described = emulator.describe_job(job_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            described.status, described.body
        );
        assert_counters(case, &described, expected);
    }
}

/// RULE: a cancel of the JOB is counted like any other status its executions reach —
/// `numberOfCanceledThings` is "the number of things that cancelled the job", which is the
/// things whose execution the cancel left `CANCELED`.
///
/// The rows span the fan-out and the `force` flag the cancel carries, which decides which
/// executions it reaches and not whether they are counted.
#[tokio::test]
async fn a_cancel_counts_the_things_whose_executions_it_reached() {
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

        // The cancel reaches each target by the same fan-out the create did, so its
        // accounting is settled before the counters are read.
        emulator.settle_rollout(job_id);
        let described = emulator.describe_job(job_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            described.status, described.body
        );
        assert_counters(
            case,
            &described,
            &[("numberOfCanceledThings", device_count as i64)],
        );
    }
}
