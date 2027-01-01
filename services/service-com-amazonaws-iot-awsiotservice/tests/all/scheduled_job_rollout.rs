// SPDX-License-Identifier: CC0-1.0

//! WHEN a job begins rolling out to its targets, end to end over the wire.
//!
//! The rule under test: `SchedulingConfig$startTime` is "The time a job will begin rollout of
//! the job document to all devices in the target group for a job. The `startTime` can be
//! scheduled up to a year in advance and must be scheduled a minimum of thirty minutes from
//! the current time" (`smithy_query(query="shape",shape="SchedulingConfig")`). So:
//!
//! * a `startTime` outside the window `[now + 30 minutes, now + 1 year]`, computed from the
//!   server's own clock, is refused with the modelled `InvalidRequestException` (HTTP 400)
//!   stating the instant provided and both bounds, and the job id names no job afterwards;
//! * a `startTime` inside that window is ACCEPTED, and the job is `SCHEDULED` — one of the
//!   values `JobStatus` declares (`smithy_query(query="shape",shape="JobStatus")`) — with no
//!   execution on any targeted device, because the rollout is what creates them;
//! * once that instant passes, the rollout is owed whether or not anybody asks: the job moves
//!   to `IN_PROGRESS` and each targeted device holds its `QUEUED` execution.
//!
//! The table spans what the rule generalises over rather than one recorded request: how far
//! ahead the `startTime` is (seconds ahead, well inside the lower bound, just inside it, just
//! past the upper bound, far past it, and in the past), and the two forms a `StringDateTime`
//! is written in (the documented `YYYY-MM-DDTHH:MM` and the RFC 3339 form with a zone).
//!
//! Nothing here waits for an instant to arrive: the parked rollout's own due instant is moved
//! into the past, which is what a caller arriving after the window would find.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::service_state;
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the harness signs for.
const REGION: &str = "us-east-1";

/// The modelled error a refused create carries (`@httpError 400`), as this service names it
/// on the wire.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The `JobStatus` a job whose window has not opened carries, and the one it moves to when it
/// has (`smithy_query(query="shape",shape="JobStatus")`).
const SCHEDULED: &str = "SCHEDULED";
const IN_PROGRESS: &str = "IN_PROGRESS";

/// How far ahead of the request a `startTime` must be, in seconds, and how far ahead it may
/// be — the two bounds the member's own sentences state.
const MIN_LEAD_SECONDS: i64 = 30 * 60;
const MAX_LEAD_SECONDS: i64 = 365 * 24 * 60 * 60;

/// The three fixed halves of the refusal sentence.
const PROVIDED_PREFIX: &str = "1 validation error detected: Provided StartTime ";
const AFTER_SEPARATOR: &str = " UTC must be after ";
const BEFORE_SEPARATOR: &str = " UTC and before ";
const SENTENCE_SUFFIX: &str = " UTC.";

/// A SigV4 `Authorization` header naming the `iot` signing name and the region.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// Epoch seconds now, as the suite's own reading of the clock.
fn now_epoch_seconds() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_secs(),
    )
    .expect("the epoch seconds fit in i64")
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// The `job` member `DescribeJob` answers with.
    fn job(&self) -> &Value {
        self.body.get("job").unwrap_or(&Value::Null)
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it. The engine
/// handle is kept so a case can move a parked rollout's due instant into the past instead of
/// waiting for it.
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

    /// `CreateThing`: a job targets DEVICES of this account.
    async fn create_thing(&self, case: &str, thing_name: &str) {
        let created = self
            .call("POST", &format!("/things/{thing_name}"), Some(&json!({})))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: registering {thing_name} must succeed, got {created:?}"
        );
    }

    /// `CreateJob`: `PUT /jobs/{jobId}`, over one device, scheduled when `start_time` is
    /// stated.
    async fn create_job(&self, job_id: &str, thing_name: &str, start_time: Option<&str>) -> Reply {
        let mut request = json!({
            "targets": [format!("arn:aws:iot:{REGION}:000000000000:thing/{thing_name}")],
            "document": "{\"operation\":\"reboot\"}",
        });
        if let Some(start_time) = start_time {
            request["schedulingConfig"] = json!({ "startTime": start_time });
        }
        self.call("PUT", &format!("/jobs/{job_id}"), Some(&request))
            .await
    }

    /// `DescribeJob`: `GET /jobs/{jobId}`.
    async fn describe_job(&self, job_id: &str) -> Reply {
        self.call("GET", &format!("/jobs/{job_id}"), None).await
    }

    /// `ListJobExecutionsForJob`: the executions a job has created, if any.
    async fn executions_of_job(&self, job_id: &str) -> Vec<Value> {
        let listed = self
            .call("GET", &format!("/jobs/{job_id}/things"), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "listing the executions of {job_id} must succeed, got {listed:?}"
        );
        listed.body["executionSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Move the due instant of the rollout parked for `job_id` to `start_at`, which is how a
    /// case reaches the state a caller arriving after the window finds.
    fn reschedule(&self, case: &str, job_id: &str, start_at: i64) {
        let state = service_state(&*self.engine).expect("the IoT state store");
        let mut store = state.lock();
        let rollout = store
            .scheduled_job_rollouts
            .get_mut(job_id)
            .unwrap_or_else(|| panic!("case {case:?}: no rollout is parked for {job_id}"));
        rollout.start_at = start_at;
    }

    /// Whether a schedule is still held for `job_id`: the store this plane keeps the schedule
    /// of every job created with one in, for as long as that job exists.
    fn schedule_is_held(&self, job_id: &str) -> bool {
        let state = service_state(&*self.engine).expect("the IoT state store");
        let held = state.lock().scheduled_job_rollouts.contains_key(job_id);
        held
    }
}

/// The instant `secs` as the documented `YYYY-MM-DDTHH:MM` form, which is what a scheduling
/// sentence states and what a request carries.
fn minute_form(secs: i64) -> String {
    let rendered = ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("an instant renders as a date-time");
    rendered
        .get(.."yyyy-MM-ddTHH:mm".len())
        .expect("the rendering carries a civil date and time")
        .to_string()
}

/// The same instant in the RFC 3339 form with a zone, the other spelling a `StringDateTime`
/// may arrive in.
fn zulu_form(secs: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("an instant renders as a date-time")
}

/// The instant a `YYYY-MM-DDTHH:MM` rendering names, in epoch seconds — read with the
/// library rather than with the code under test.
fn instant_of(minute_form: &str) -> i64 {
    ::aws_smithy_types::DateTime::from_str(
        &format!("{minute_form}:00Z"),
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| panic!("{minute_form:?} must be a civil date and time: {error}"))
    .secs()
}

/// How the `startTime` of a case is written on the wire.
#[derive(Debug, Clone, Copy)]
enum Form {
    /// The documented `YYYY-MM-DDTHH:MM`.
    Minute,
    /// RFC 3339 with the `Z` zone.
    Zulu,
}

/// One row: how far ahead of the request the `startTime` is, the form it is written in, and
/// whether the create is accepted.
struct Case {
    label: &'static str,
    job_id: &'static str,
    lead_seconds: i64,
    form: Form,
    accepted: bool,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a start time a few minutes ahead",
            job_id: "job-too-soon",
            lead_seconds: 5 * 60,
            form: Form::Minute,
            accepted: false,
        },
        Case {
            label: "a start time five minutes inside the lower bound",
            job_id: "job-just-too-soon",
            lead_seconds: MIN_LEAD_SECONDS - 5 * 60,
            form: Form::Minute,
            accepted: false,
        },
        Case {
            label: "a start time in the past",
            job_id: "job-in-the-past",
            lead_seconds: -3_600,
            form: Form::Minute,
            accepted: false,
        },
        Case {
            label: "a start time a day past the upper bound",
            job_id: "job-too-far",
            lead_seconds: MAX_LEAD_SECONDS + 24 * 3_600,
            form: Form::Minute,
            accepted: false,
        },
        Case {
            label: "a start time ten years out",
            job_id: "job-far-too-far",
            lead_seconds: 10 * MAX_LEAD_SECONDS,
            form: Form::Zulu,
            accepted: false,
        },
        Case {
            label: "a start time an hour ahead",
            job_id: "job-scheduled-hour",
            lead_seconds: 3_600,
            form: Form::Minute,
            accepted: true,
        },
        Case {
            label: "a start time just inside the lower bound",
            job_id: "job-scheduled-just-inside",
            lead_seconds: MIN_LEAD_SECONDS + 5 * 60,
            form: Form::Minute,
            accepted: true,
        },
        Case {
            label: "a start time just inside the upper bound, with a zone",
            job_id: "job-scheduled-nearly-a-year",
            lead_seconds: MAX_LEAD_SECONDS - 24 * 3_600,
            form: Form::Zulu,
            accepted: true,
        },
    ]
}

/// RULE: a `startTime` outside the documented window is refused, in the sentence that states
/// the instant provided and both bounds, and records no job; one inside it leaves a job that
/// is `SCHEDULED` with no execution anywhere.
#[tokio::test]
async fn a_start_time_is_held_to_the_window_the_member_documents() {
    for case in cases() {
        let emulator = Emulator::new();
        let label = case.label;
        emulator.create_thing(label, "laser").await;

        let asked_at = now_epoch_seconds();
        let start_at = asked_at.saturating_add(case.lead_seconds);
        let start_time = match case.form {
            Form::Minute => minute_form(start_at),
            Form::Zulu => zulu_form(start_at),
        };
        let created = emulator
            .create_job(case.job_id, "laser", Some(&start_time))
            .await;

        if case.accepted {
            assert_eq!(
                created.status, 200,
                "case {label:?}: this start time must be accepted, got {created:?}"
            );
            let read = emulator.describe_job(case.job_id).await;
            assert_eq!(
                (read.status, read.job()["status"].as_str()),
                (200, Some(SCHEDULED)),
                "case {label:?}: the job must read back SCHEDULED, got {read:?}"
            );
            assert_eq!(
                read.job()["schedulingConfig"]["startTime"].as_str(),
                Some(start_time.as_str()),
                "case {label:?}: the job must report the schedule it was created with, got \
                 {read:?}"
            );
            assert_eq!(
                emulator.executions_of_job(case.job_id).await,
                Vec::<Value>::new(),
                "case {label:?}: a job whose window has not opened must have no execution"
            );
            continue;
        }

        assert_eq!(
            created.status, 400,
            "case {label:?}: this start time must be refused 400, got {created:?}"
        );
        assert_eq!(
            created.text("__type").as_deref(),
            Some(INVALID_REQUEST),
            "case {label:?}: expected {INVALID_REQUEST}, got {created:?}"
        );
        let message = created
            .text("message")
            .unwrap_or_else(|| panic!("case {label:?}: the refusal must carry a message"));
        let (provided, bounds) = message
            .strip_prefix(PROVIDED_PREFIX)
            .and_then(|rest| rest.split_once(AFTER_SEPARATOR))
            .unwrap_or_else(|| {
                panic!("case {label:?}: expected the validation sentence, got {message:?}")
            });
        let (after, before) = bounds
            .strip_suffix(SENTENCE_SUFFIX)
            .and_then(|rest| rest.split_once(BEFORE_SEPARATOR))
            .unwrap_or_else(|| {
                panic!("case {label:?}: expected both window bounds, got {message:?}")
            });
        // The instant PROVIDED is the one the request asked for, to the minute the member's
        // own format carries.
        assert_eq!(
            instant_of(provided),
            instant_of(&minute_form(start_at)),
            "case {label:?}: expected the requested start time in {message:?}"
        );
        // The BOUNDS come from the server's own clock: the lower one a published half hour
        // ahead of the call and the upper one a published year, each stated to the minute.
        // The comparison is generous about how long the call took — what it pins is which
        // instants the sentence names, not how fast the host runs.
        let lower = instant_of(after);
        let upper = instant_of(before);
        let slack = 5 * 60;
        assert!(
            (asked_at + MIN_LEAD_SECONDS - slack..=asked_at + MIN_LEAD_SECONDS + slack)
                .contains(&lower),
            "case {label:?}: expected the lower bound a half hour after the call, got \
             {after:?} in {message:?}"
        );
        assert!(
            (asked_at + MAX_LEAD_SECONDS - slack..=asked_at + MAX_LEAD_SECONDS + slack)
                .contains(&upper),
            "case {label:?}: expected the upper bound a year after the call, got {before:?} \
             in {message:?}"
        );

        // The refused create recorded nothing: the id names no job, and the device holds no
        // execution.
        let read = emulator.describe_job(case.job_id).await;
        assert_eq!(
            (read.status, read.text("message")),
            (404, Some(format!("Job {} cannot be found.", case.job_id))),
            "case {label:?}: a refused create must record no job, got {read:?}"
        );
    }
}

/// RULE: a rollout is owed only while the job it belongs to still has one to make, so the
/// calls that end a job's rollout — the delete that removes it and the cancel that stops it —
/// release the rollout parked for it, and a job whose rollout has been released rolls out
/// nothing when its instant passes.
#[tokio::test]
async fn a_parked_rollout_is_released_with_the_job_it_belongs_to() {
    // The rows differ in WHICH call ends the job's rollout, and in what the device holds
    // afterwards: a deleted job is gone, a cancelled one is terminal.
    let rows: [(&str, &str, &str, &str); 2] = [
        (
            "the job is deleted",
            "job-released-by-delete",
            "DELETE",
            "?force=true",
        ),
        (
            "the job is cancelled",
            "job-released-by-cancel",
            "PUT",
            "/cancel",
        ),
    ];

    for (case, job_id, method, suffix) in rows {
        let emulator = Emulator::new();
        emulator.create_thing(case, "laser").await;
        let created = emulator
            .create_job(job_id, "laser", Some(&minute_form(now_epoch_seconds() + 3_600)))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the scheduled create must be accepted, got {created:?}"
        );
        assert!(
            emulator.schedule_is_held(job_id),
            "case {case:?}: the create must record the schedule it owes a rollout for"
        );

        let path = format!("/jobs/{job_id}{suffix}");
        let ended = emulator
            .call(method, &path, (method != "DELETE").then_some(&json!({})))
            .await;
        assert_eq!(
            ended.status, 200,
            "case {case:?}: ending the job must succeed, got {ended:?}"
        );
        assert!(
            !emulator.schedule_is_held(job_id),
            "case {case:?}: the schedule must be released with the job"
        );

        // Nothing is owed any more: a reader past the window finds no execution on the
        // device the job targeted. A deleted job answers the jobs plane's own miss for
        // every reader of it, which is the stronger statement of the same fact.
        let read = emulator.describe_job(job_id).await;
        if read.status == 404 {
            continue;
        }
        assert_eq!(
            read.job()["status"].as_str(),
            Some("CANCELED"),
            "case {case:?}: the job must be gone or cancelled, got {read:?}"
        );
        assert_eq!(
            emulator.executions_of_job(job_id).await,
            Vec::<Value>::new(),
            "case {case:?}: a released rollout must queue nothing"
        );
    }
}

/// RULE: the rollout a scheduled job owes falls due at its `startTime` whether or not anybody
/// asks — the job moves to `IN_PROGRESS` and every targeted device holds its `QUEUED`
/// execution — and the transition is made ONCE.
#[tokio::test]
async fn a_scheduled_rollout_is_carried_out_once_its_instant_has_passed() {
    let emulator = Emulator::new();
    let case = "a job scheduled over two devices";
    emulator.create_thing(case, "laser-one").await;
    emulator.create_thing(case, "laser-two").await;

    let start_at = now_epoch_seconds() + 3_600;
    let created = emulator
        .call(
            "PUT",
            "/jobs/job-due",
            Some(&json!({
                "targets": [
                    format!("arn:aws:iot:{REGION}:000000000000:thing/laser-one"),
                    format!("arn:aws:iot:{REGION}:000000000000:thing/laser-two"),
                ],
                "document": "{\"operation\":\"reboot\"}",
                "schedulingConfig": { "startTime": minute_form(start_at) },
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the scheduled create must be accepted, got {created:?}"
    );
    assert_eq!(
        emulator.executions_of_job("job-due").await.len(),
        0,
        "case {case:?}: no device may hold an execution before the window opens"
    );

    // The window has opened: the rollout was owed at that instant, so the first reader finds
    // it carried out.
    emulator.reschedule(case, "job-due", now_epoch_seconds() - 60);
    let read = emulator.describe_job("job-due").await;
    assert_eq!(
        (read.status, read.job()["status"].as_str()),
        (200, Some(IN_PROGRESS)),
        "case {case:?}: the job must have begun its rollout, got {read:?}"
    );
    let mut devices: Vec<String> = emulator
        .executions_of_job("job-due")
        .await
        .iter()
        .map(|summary| {
            format!(
                "{}:{}",
                summary["thingArn"].as_str().unwrap_or_default(),
                summary["jobExecutionSummary"]["status"]
                    .as_str()
                    .unwrap_or_default()
            )
        })
        .collect();
    devices.sort();
    assert_eq!(
        devices,
        vec![
            format!("arn:aws:iot:{REGION}:000000000000:thing/laser-one:QUEUED"),
            format!("arn:aws:iot:{REGION}:000000000000:thing/laser-two:QUEUED"),
        ],
        "case {case:?}: every targeted device must hold its queued execution"
    );

    // ONCE: a second read carries the rollout out no further.
    let again = emulator.describe_job("job-due").await;
    assert_eq!(
        (again.status, again.job()["status"].as_str()),
        (200, Some(IN_PROGRESS)),
        "case {case:?}: a second read must report the same job, got {again:?}"
    );
    assert_eq!(
        emulator.executions_of_job("job-due").await.len(),
        2,
        "case {case:?}: the rollout must create each device's execution exactly once"
    );
    // The schedule a job was created with is a member every reader of that job reports, for
    // the life of the job: a caller reading the started job still sees the `startTime` it was
    // created with.
    assert_eq!(
        again.job()["schedulingConfig"]["startTime"].as_str(),
        Some(minute_form(start_at).as_str()),
        "case {case:?}: a started job must still report the schedule it was created with, \
         got {again:?}"
    );
}
