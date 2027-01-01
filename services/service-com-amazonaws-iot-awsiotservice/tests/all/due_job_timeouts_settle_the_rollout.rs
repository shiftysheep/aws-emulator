// SPDX-License-Identifier: CC0-1.0

//! The JOB ROLLOUT a job execution's own passed deadline settles, driven through the
//! COMMAND-execution operations of this control plane.
//!
//! `TIMED_OUT` is one of the three terminal statuses that are a FAILURE of a job
//! execution, and the service's own timer is what reaches it — no device reports it. The
//! job's `jobExecutionsRetryConfig` therefore hands the device a further attempt, and an
//! `abortConfig` criterion the failure satisfies cancels the job together with the
//! executions still queued on other devices, at the instant the deadline passes.
//!
//! The command-execution operations here read, list and delete records of the SAME shared
//! store a device's job executions live in (`service_common::iot_job_executions`), and
//! each of them materialises the `TIMED_OUT` transitions the clock has already made due
//! on the devices it touches — so each of them owes that settlement, exactly as the job
//! readers of this plane and the device-facing plane's own operations do.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over restJson1
//! requests signed for the `iot` signing name — and the job and its executions are
//! created through `CreateThing`/`CreateJob`, so the criteria under test are the ones the
//! modelled request carries. The deadline is then put in the past on the stored record,
//! which is the state a live service reaches by waiting, so nothing here sleeps or
//! asserts on the wall clock. What the settlement left is read from the shared stores
//! rather than through another operation, because every job reader of this plane settles
//! the same thing and would mask it.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use service_common::iot_job_executions::{
    now_epoch_seconds, JobExecutionRecord, JobExecutionStore,
};
use service_common::iot_job_rollout::{
    ABORT_ACTION_CANCEL, FAILURE_TYPE_ALL, FAILURE_TYPE_FAILED, FAILURE_TYPE_TIMED_OUT,
};
use service_common::iot_jobs::{IotJobStore, JOB_STATUS_CANCELED, JOB_STATUS_IN_PROGRESS};
use smithy_server_runtime::MultiServiceRouter;

use crate::describe_endpoint::percent_encode;

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";
/// The region every request here is signed for.
const REGION: &str = "us-east-1";

/// An instant long past, used as the deadline a case's timer has already reached.
const PASSED_DEADLINE: i64 = 1;

/// The job every case rolls out, and the device it targets.
const JOB_ID: &str = "fleet-reboot";
const THING: &str = "laser-1";
/// The second device of the abort cases, whose execution stays queued until an abort
/// takes it away.
const OTHER_THING: &str = "laser-2";

/// The command whose execution the command operations address.
const COMMAND_ID: &str = "reboot-command";
/// The id the seeded command execution is stored under.
const COMMAND_EXECUTION_ID: &str = "command-execution-1";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name
/// and region: the scope is how the router picks the claiming service.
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

/// One stored attempt of the job on a device, as these cases assert on it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Attempt {
    execution_number: i64,
    status: String,
    retry_attempt: i64,
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it. The
/// engine handle is kept so a case can arm a deadline on a stored execution and read
/// back what the settlement wrote, without going through an operation that settles.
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

    /// `CreateThing`, so the devices a job targets are ones this account's registry holds.
    async fn create_thing(&self, thing_name: &str) {
        let reply = self
            .call("POST", &format!("/things/{thing_name}"), Some(&json!({})))
            .await;
        assert_eq!(
            reply.status, 200,
            "the device {thing_name} must be creatable, got {reply:?}"
        );
    }

    /// `CreateCommand`, so the seeded command execution names a command that exists. A
    /// command of the `AWS-IoT` namespace carries the bytes its devices run, so the create
    /// carries a payload.
    async fn create_command(&self) {
        let reply = self
            .call(
                "PUT",
                &format!("/commands/{COMMAND_ID}"),
                // A blob is base64 on the wire: this is `{"cmd":"reboot"}`.
                Some(&json!({
                    "payload": {
                        "content": "eyJjbWQiOiJyZWJvb3QifQ==",
                        "contentType": "application/json",
                    },
                })),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "the command must be creatable, got {reply:?}"
        );
    }

    /// `CreateJob` for the devices in `things`, carrying the criteria the case
    /// configures — the write that both stores the criteria and queues one execution of
    /// the job per targeted device.
    async fn create_job(&self, things: &[&str], retry: &[Value], abort: &[Value]) {
        let mut request = json!({
            "targets": things
                .iter()
                .map(|thing| thing_arn(thing))
                .collect::<Vec<String>>(),
            "document": r#"{"operation":"reboot"}"#,
        });
        if !retry.is_empty() {
            request["jobExecutionsRetryConfig"] = json!({"criteriaList": retry});
        }
        if !abort.is_empty() {
            request["abortConfig"] = json!({"criteriaList": abort});
        }
        let reply = self
            .call("PUT", &format!("/jobs/{JOB_ID}"), Some(&request))
            .await;
        assert_eq!(
            reply.status, 200,
            "the job must be creatable, got {reply:?}"
        );
    }

    /// Enqueue one COMMAND execution on `THING` the way `iot-jobs-data`'s
    /// `StartCommandExecution` does — a record of the shared store keyed by the minted
    /// `executionId` and carrying the command's ARN — left in `status`, so the command
    /// operations under test have a record of their own to answer about.
    fn seed_command_execution(&self, status: &str) {
        let now = now_epoch_seconds();
        let mut record = JobExecutionRecord::queued(
            COMMAND_EXECUTION_ID.to_string(),
            THING.to_string(),
            Some(json!({"commandArn": command_arn(), "parameters": {}}).to_string()),
            now,
        );
        record.command_arn = Some(command_arn());
        record.status = status.to_string();
        let store = self.engine.state::<JobExecutionStore>();
        let mut store = store.lock();
        store
            .try_insert_execution(record)
            .expect("the command execution is admitted");
    }

    /// Put the step deadline of the device's execution of the job in the past: the state
    /// a live service reaches once the timer the device armed expires.
    fn let_the_job_deadline_pass(&self, thing_name: &str) {
        let store = self.engine.state::<JobExecutionStore>();
        let mut store = store.lock();
        let index = store
            .execution_index(thing_name, JOB_ID, None)
            .unwrap_or_else(|| panic!("the job execution of {thing_name} was just created"));
        let record = store
            .record_mut(thing_name, index)
            .unwrap_or_else(|| panic!("the index of {thing_name} came from this store"));
        record.step_timeout_expires_at = Some(PASSED_DEADLINE);
    }

    /// Every attempt the device holds of the job, oldest first.
    fn attempts(&self, thing_name: &str) -> Vec<Attempt> {
        let store = self.engine.state::<JobExecutionStore>();
        let store = store.lock();
        store
            .executions_for(thing_name)
            .iter()
            .filter(|record| record.job_id == JOB_ID)
            .map(|record| Attempt {
                execution_number: record.execution_number,
                status: record.status.clone(),
                retry_attempt: record.retry_attempt,
            })
            .collect()
    }

    /// The status the shared jobs store holds for the job.
    fn job_status(&self) -> String {
        let jobs = self.engine.state::<IotJobStore>();
        let jobs = jobs.lock();
        jobs.job(JOB_ID)
            .unwrap_or_else(|| panic!("the job {JOB_ID} is stored"))
            .status
            .clone()
    }
}

/// The ARN a target entry and a `targetArn` name a device by.
fn thing_arn(thing_name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/{thing_name}")
}

/// The ARN of the command the seeded execution belongs to.
fn command_arn() -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:command/{COMMAND_ID}")
}

/// A `RetryCriteria` entry as the modelled request carries it.
fn retry(failure_type: &str, number_of_retries: i64) -> Value {
    json!({"failureType": failure_type, "numberOfRetries": number_of_retries})
}

/// An `AbortCriteria` entry as the modelled request carries it.
fn abort(failure_type: &str, threshold: f64, minimum: i64) -> Value {
    json!({
        "failureType": failure_type,
        "action": ABORT_ACTION_CANCEL,
        "thresholdPercentage": threshold,
        "minNumberOfExecutedThings": minimum,
    })
}

/// Which operation of this plane the case calls once the deadline has passed. Each of
/// them materialises the `TIMED_OUT` transitions the clock made due on the device it
/// touches, so each of them settles what those transitions owe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Called {
    /// `GetCommandExecution`: one command execution of the device is read.
    GetCommandExecution,
    /// `ListCommandExecutions`: the account's command executions are listed.
    ListCommandExecutions,
    /// `DeleteCommandExecution`: a finished command execution of the device is removed.
    DeleteCommandExecution,
    /// `DescribeJobExecution`: the job reader of this plane, which already settles —
    /// the row that shows the two kinds of reader obey ONE rule.
    DescribeJobExecution,
}

impl Called {
    /// The status a device-reported outcome left the seeded command execution in. A
    /// delete reaches only a command execution that has become terminal, so that case
    /// seeds one a device finished; every other case seeds one still in flight.
    fn seeded_command_status(self) -> &'static str {
        match self {
            Self::DeleteCommandExecution => "SUCCEEDED",
            _ => "QUEUED",
        }
    }

    async fn call(self, emulator: &Emulator) -> Reply {
        let target = percent_encode(&thing_arn(THING));
        match self {
            Self::GetCommandExecution => {
                emulator
                    .call(
                        "GET",
                        &format!("/command-executions/{COMMAND_EXECUTION_ID}?targetArn={target}"),
                        None,
                    )
                    .await
            }
            Self::ListCommandExecutions => {
                emulator
                    .call(
                        "POST",
                        "/command-executions",
                        Some(&json!({"startedTimeFilter": {}})),
                    )
                    .await
            }
            Self::DeleteCommandExecution => {
                emulator
                    .call(
                        "DELETE",
                        &format!("/command-executions/{COMMAND_EXECUTION_ID}?targetArn={target}"),
                        None,
                    )
                    .await
            }
            Self::DescribeJobExecution => {
                emulator
                    .call("GET", &format!("/things/{THING}/jobs/{JOB_ID}"), None)
                    .await
            }
        }
    }
}

/// Every operation of this plane that materialises a device's due `TIMED_OUT`
/// transitions, so every one of them is a case of the rule.
const CALLED: [Called; 4] = [
    Called::GetCommandExecution,
    Called::ListCommandExecutions,
    Called::DeleteCommandExecution,
    Called::DescribeJobExecution,
];

/// RULE: an execution the service's own timer carries to `TIMED_OUT` settles the job's
/// rollout the instant the deadline passes — the retry criteria that cover that failure
/// hand the device a further attempt, and ones that do not leave the rollout alone —
/// whichever operation of this plane materialised the deadline.
#[tokio::test]
async fn a_passed_deadline_settles_the_jobs_retry_criteria_through_every_operation() {
    struct Row {
        case: &'static str,
        /// The `jobExecutionsRetryConfig` criteria the job is created with.
        retry: Vec<Value>,
        /// The attempts the device must hold afterwards.
        expect_attempts: Vec<(i64, &'static str, i64)>,
    }
    // The rows span which failure type the retry criteria name — the failure itself,
    // every failure type (`ALL`), another failure type, and no criteria at all — and the
    // retry counts run from one left to none left. Each row is driven through EVERY
    // operation that materialises the transition.
    let rows = vec![
        Row {
            case: "retried on the failure type the timer reached",
            retry: vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
            expect_attempts: vec![(1, "TIMED_OUT", 0), (2, "QUEUED", 1)],
        },
        Row {
            case: "retried on every failure type",
            retry: vec![retry(FAILURE_TYPE_ALL, 2)],
            expect_attempts: vec![(1, "TIMED_OUT", 0), (2, "QUEUED", 1)],
        },
        Row {
            case: "retries naming another failure type",
            retry: vec![retry(FAILURE_TYPE_FAILED, 10)],
            expect_attempts: vec![(1, "TIMED_OUT", 0)],
        },
        Row {
            case: "retries already spent",
            retry: vec![retry(FAILURE_TYPE_TIMED_OUT, 0)],
            expect_attempts: vec![(1, "TIMED_OUT", 0)],
        },
        Row {
            case: "no retry criteria at all",
            retry: Vec::new(),
            expect_attempts: vec![(1, "TIMED_OUT", 0)],
        },
    ];

    for row in &rows {
        for called in CALLED {
            let case = format!("{} through {called:?}", row.case);
            let emulator = Emulator::new();
            emulator.create_thing(THING).await;
            emulator.create_command().await;
            emulator.seed_command_execution(called.seeded_command_status());
            emulator.create_job(&[THING], &row.retry, &[]).await;
            emulator.let_the_job_deadline_pass(THING);

            let reply = called.call(&emulator).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the call to be answered, got {reply:?}"
            );

            let held = emulator.attempts(THING);
            let expected: Vec<Attempt> = row
                .expect_attempts
                .iter()
                .map(|(execution_number, status, retry_attempt)| Attempt {
                    execution_number: *execution_number,
                    status: (*status).to_string(),
                    retry_attempt: *retry_attempt,
                })
                .collect();
            assert_eq!(
                held, expected,
                "case {case:?}: expected the device to hold {expected:?}, got {held:?}"
            );

            // The job itself is still rolling out: it configured no abort criteria.
            let job = emulator.job_status();
            assert_eq!(
                job, JOB_STATUS_IN_PROGRESS,
                "case {case:?}: expected the job still rolling out, got {job:?}"
            );
        }
    }
}

/// RULE: once the retries no longer cover it, a timed-out execution counts towards the
/// job's abort criteria, and a criterion whose threshold and minimum it satisfies cancels
/// the job together with every execution still waiting in another device's queue —
/// whichever operation of this plane materialised the deadline.
#[tokio::test]
async fn a_passed_deadline_fires_the_jobs_abort_criterion_and_stops_the_rollout() {
    struct Row {
        case: &'static str,
        abort: Vec<Value>,
        retry: Vec<Value>,
        expect_aborted: bool,
    }
    // The rows span the failure type a criterion names (the failure itself, every
    // failure type, another one), both of its bounds met and not met, and a criterion
    // whose failure the retries still cover — which has not failed for the rollout yet.
    let rows = vec![
        Row {
            case: "a criterion naming the failure type at half the fleet",
            abort: vec![abort(FAILURE_TYPE_TIMED_OUT, 50.0, 1)],
            retry: Vec::new(),
            expect_aborted: true,
        },
        Row {
            case: "a criterion naming every failure type at the maximum threshold",
            abort: vec![abort(FAILURE_TYPE_ALL, 100.0, 1)],
            retry: Vec::new(),
            expect_aborted: true,
        },
        Row {
            case: "a criterion naming another failure type",
            abort: vec![abort(FAILURE_TYPE_FAILED, 1.0, 1)],
            retry: Vec::new(),
            expect_aborted: false,
        },
        Row {
            case: "a criterion short of its minimum number of executed things",
            abort: vec![abort(FAILURE_TYPE_TIMED_OUT, 1.0, 2)],
            retry: Vec::new(),
            expect_aborted: false,
        },
        Row {
            case: "a criterion whose failure the retries still cover",
            abort: vec![abort(FAILURE_TYPE_TIMED_OUT, 1.0, 1)],
            retry: vec![retry(FAILURE_TYPE_TIMED_OUT, 1)],
            expect_aborted: false,
        },
    ];

    for row in &rows {
        for called in CALLED {
            let case = format!("{} through {called:?}", row.case);
            let emulator = Emulator::new();
            emulator.create_thing(THING).await;
            emulator.create_thing(OTHER_THING).await;
            emulator.create_command().await;
            emulator.seed_command_execution(called.seeded_command_status());
            emulator
                .create_job(&[THING, OTHER_THING], &row.retry, &row.abort)
                .await;
            // Only the first device's timer has expired; the second device's execution is
            // still waiting in its queue, which is what an abort takes away.
            emulator.let_the_job_deadline_pass(THING);

            let reply = called.call(&emulator).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the call to be answered, got {reply:?}"
            );

            let job = emulator.job_status();
            let expected_job = if row.expect_aborted {
                JOB_STATUS_CANCELED
            } else {
                JOB_STATUS_IN_PROGRESS
            };
            assert_eq!(
                job, expected_job,
                "case {case:?}: expected the job in {expected_job}, got {job:?}"
            );

            let sibling = emulator.attempts(OTHER_THING);
            let expected_sibling = if row.expect_aborted {
                "CANCELED"
            } else {
                "QUEUED"
            };
            assert_eq!(
                sibling,
                vec![Attempt {
                    execution_number: 1,
                    status: expected_sibling.to_string(),
                    retry_attempt: 0,
                }],
                "case {case:?}: expected the other device's execution in {expected_sibling}, got \
                 {sibling:?}"
            );
        }
    }
}

/// RULE: the settlement a passed deadline owes is made exactly ONCE — a second call that
/// materialises nothing new hands the device no further attempt and weighs no criterion
/// again — and the command execution the call was about is reported as it stands.
#[tokio::test]
async fn the_settlement_a_passed_deadline_owes_is_made_once() {
    let emulator = Emulator::new();
    emulator.create_thing(THING).await;
    emulator.create_command().await;
    emulator.seed_command_execution("QUEUED");
    emulator
        .create_job(
            &[THING],
            &[retry(FAILURE_TYPE_TIMED_OUT, 1)],
            &[abort(FAILURE_TYPE_TIMED_OUT, 1.0, 1)],
        )
        .await;
    emulator.let_the_job_deadline_pass(THING);

    for round in 0..3 {
        let reply = Called::GetCommandExecution.call(&emulator).await;
        assert_eq!(
            reply.status, 200,
            "round {round}: the command execution must be readable, got {reply:?}"
        );
        // The read answers about the COMMAND execution, which the job's rollout leaves
        // alone: a command execution belongs to no job.
        assert_eq!(
            reply.body.get("executionId").and_then(Value::as_str),
            Some(COMMAND_EXECUTION_ID),
            "round {round}: expected the command execution reported, got {reply:?}"
        );
        assert_eq!(
            reply.body.get("status").and_then(Value::as_str),
            Some("CREATED"),
            "round {round}: expected the command execution's own status, got {reply:?}"
        );

        let held = emulator.attempts(THING);
        assert_eq!(
            held,
            vec![
                Attempt {
                    execution_number: 1,
                    status: "TIMED_OUT".to_string(),
                    retry_attempt: 0,
                },
                Attempt {
                    execution_number: 2,
                    status: "QUEUED".to_string(),
                    retry_attempt: 1,
                },
            ],
            "round {round}: expected exactly one further attempt however many calls were made, \
             got {held:?}"
        );
        let job = emulator.job_status();
        assert_eq!(
            job, JOB_STATUS_IN_PROGRESS,
            "round {round}: the retried failure counts towards no abort yet, got {job:?}"
        );
    }
}
