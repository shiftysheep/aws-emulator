// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListModelMonitorExecutions`: the executions a model monitor
//! configuration's own schedule makes due, as the listing reports them.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, so what these tests
//! exercise is what a real SDK client gets.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: that a
//! configuration runs at the instants its own `ScheduleConfig` names — for a rate in either
//! unit, for the hourly and the daily `cron(…)` expressions SageMaker's monitoring schedules
//! document, and for a value that is not a schedule at all; that a run reports the statuses and
//! the instants the clock owes it; that the listing orders newest first, selects on the status
//! and on each bound of the scheduled instant, and pages; and that an identifier this account
//! holds no configuration for reports no run, while an unusable token and a `MaxResults`
//! outside its modelled bounds are each refused.
//!
//! Every wait below looks again for the CONDITION under a deadline far longer than the spans
//! this state gives a run, so the suite does not depend on how fast the host runs. Where a test
//! needs a configuration that has been running for hours, the instants are written straight
//! into the ONE shared store the handlers reach through `state::service_state`, so no test
//! waits on a clock.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    self, MAX_PAGE_SIZE, MODEL_MONITOR_CONFIG_ACTIVE_AFTER, MODEL_MONITOR_EXECUTION_ENDS_AFTER,
    MODEL_MONITOR_EXECUTION_REASON_NO_TRAFFIC, MODEL_MONITOR_EXECUTION_STARTS_AFTER,
    MODEL_MONITOR_EXECUTION_STATUS_COMPLETED, STALE_PAGE_TOKEN,
};
use smithy_server_runtime::MultiServiceRouter;

/// The canonical account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every call below signs for.
const REGION: &str = "us-east-1";

/// How long a poll keeps looking before it gives up. Far longer than the spans this state
/// gives a run, so it bounds a broken emulator rather than the condition the test waits for.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits before looking again.
const POLL: Duration = Duration::from_millis(50);

/// The service's own server-side page ceiling, read from the service rather than restated.
const PAGE_CEILING: usize = MAX_PAGE_SIZE as usize;

/// One emulator: the shared engine plus the SageMaker service mounted on the router.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not SigV4; the request below carries a
        // credential scope only so the ARN region is the one the caller signed for.
        router.set_request_authentication(false);
        router.register_service(service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    async fn call(&self, target: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("SageMaker.{target}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sagemaker/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call `target`, which must answer 200.
    async fn ok(&self, target: &str, body: &Value) -> Value {
        let (status, parsed) = self.call(target, body).await;
        assert_eq!(
            status, 200,
            "expected {target} to answer 200, got {status} {parsed}"
        );
        parsed
    }

    /// `ListModelMonitorExecutions` for `request`, which must answer 200.
    async fn executions(&self, request: &Value) -> Value {
        self.ok("ListModelMonitorExecutions", request).await
    }
}

/// The `__type` an error body carries, with any `namespace#` prefix stripped.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `Message` an error body carries, whichever casing the protocol rendered it in.
fn message_field(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a message member in {body}"))
        .to_string()
}

fn str_field(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {member} in {body}"))
        .to_string()
}

fn f64_field(body: &Value, member: &str) -> f64 {
    body.get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("expected a numeric member {member} in {body}"))
}

/// Whether two wire instants name the same instant: the JSON number a response carries and a
/// sum computed here are both `f64` readings of one instant, so they may differ in the last
/// bit. The tolerance is far inside the millisecond this service reports a timestamp at.
fn same_instant(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-6
}

/// An IAM role ARN satisfying `RoleArn`'s modelled pattern.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/SageMakerMonitor")
}

/// Create a configuration named `name` that runs on `expression`.
///
/// Every row monitors a Bedrock model, so the configuration needs no endpoint of this account
/// standing behind it, and carries the one evaluation configuration a create is admitted with.
async fn create_config(emulator: &Emulator, name: &str, expression: &str) {
    emulator
        .ok(
            "CreateModelMonitorConfig",
            &json!({
                "ModelMonitorConfigName": name,
                "MonitoringSource": { "BedrockModel": { "ModelId": "amazon.titan-text-v1" } },
                "EvaluationConfig": {
                    "EvalCriteria": {
                        "EvalCriteriaArn": format!(
                            "arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/SageMakerPublicHub\
                             /EvalCriteria/toxicity"
                        ),
                        "Sampling": { "SamplingPercentage": 12.5 },
                    },
                },
                "ScheduleConfig": { "ScheduleExpression": expression },
                "RoleArn": role_arn(),
            }),
        )
        .await;
}

/// The summaries a listing reports, in response order.
fn summaries(body: &Value) -> Vec<Value> {
    body.get("ModelMonitorExecutionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a ModelMonitorExecutionSummaries array in {body}"))
        .clone()
}

/// The `ScheduledAt` of each summary a listing reports, in response order.
fn scheduled_instants(body: &Value) -> Vec<f64> {
    summaries(body)
        .iter()
        .map(|summary| f64_field(summary, "ScheduledAt"))
        .collect()
}

/// Now, floored to a whole second, so every instant these tests compare against — stored,
/// listed and sent as a filter bound — is exactly representable both as the modelled
/// `Timestamp` and as the JSON number the wire carries.
fn whole_second_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the host clock is at or after the epoch")
        .as_secs()
}

/// Backdate `name` so that it started running at `active_at` (epoch seconds): the instants the
/// create stamped are moved back, and the first instant its schedule makes due is the one it
/// started running at — exactly what `CreateModelMonitorConfig` writes, one span earlier.
///
/// Written straight into the ONE shared store the handlers reach, so a test about a
/// configuration that has been running for hours never waits on a clock.
fn backdate(emulator: &Emulator, name: &str, active_at: u64) {
    let active_at = SystemTime::UNIX_EPOCH + Duration::from_secs(active_at);
    let store = state::service_state(&*emulator.engine)
        .expect("the service is mounted on the shared in-memory engine");
    let mut guard = store.lock();
    let config = guard
        .model_monitor_configs
        .get_mut(&(REGION.to_string(), name.to_string()))
        .unwrap_or_else(|| panic!("the create stored a configuration named {name}"));
    config.created_at = active_at - MODEL_MONITOR_CONFIG_ACTIVE_AFTER;
    config.updated_at = config.created_at;
    config.active_due_at = active_at;
    config.next_run_due_at = Some(active_at);
}

/// RULE: a configuration runs at the instants its own schedule names, from the instant it
/// starts running, and each run moves from `Pending` through `InProgress` to `Completed` as the
/// clock falls due — reporting, once it has ended, that it scored nothing because the target
/// produced no traffic.
#[tokio::test]
async fn a_run_appears_when_the_schedule_makes_it_due_and_runs_to_completion() {
    let emulator = Emulator::new();
    create_config(&emulator, "firstRun", "rate(1 hour)").await;

    // The configuration starts running once it is standing, so its first run falls due one
    // stand-up span after the create — an instant read from the API itself rather than from the
    // host clock.
    let created_at = f64_field(
        &emulator
            .ok(
                "GetModelMonitorConfig",
                &json!({ "ModelMonitorConfigNameOrArn": "firstRun" }),
            )
            .await,
        "CreatedAt",
    );
    let expected_scheduled = created_at + MODEL_MONITOR_CONFIG_ACTIVE_AFTER.as_secs_f64();

    let request = json!({ "ModelMonitorConfigNameOrArn": "firstRun" });
    let deadline = Instant::now() + DEADLINE;
    let completed = loop {
        let listed = emulator.executions(&request).await;
        let runs = summaries(&listed);
        if let Some(run) = runs.first() {
            assert_eq!(
                runs.len(),
                1,
                "expected exactly the one run the schedule has made due, got {listed}"
            );
            assert!(
                same_instant(f64_field(run, "ScheduledAt"), expected_scheduled),
                "expected the run to be scheduled at the instant the configuration started \
                 running ({expected_scheduled}), got {run}"
            );
            if str_field(run, "Status") == MODEL_MONITOR_EXECUTION_STATUS_COMPLETED {
                break run.clone();
            }
        }
        assert!(
            Instant::now() < deadline,
            "expected the run to be reported and to complete within {DEADLINE:?}, last saw \
             {listed}"
        );
        tokio::time::sleep(POLL).await;
    };

    let started_at = expected_scheduled + MODEL_MONITOR_EXECUTION_STARTS_AFTER.as_secs_f64();
    let ended_at = started_at + MODEL_MONITOR_EXECUTION_ENDS_AFTER.as_secs_f64();
    assert!(
        same_instant(f64_field(&completed, "StartedAt"), started_at)
            && same_instant(f64_field(&completed, "EndedAt"), ended_at),
        "expected the run to report the instants the clock owed it ({started_at}, {ended_at}), \
         got {completed}"
    );
    assert_eq!(
        completed.get("TracesSampled").and_then(Value::as_i64),
        Some(0),
        "expected a run of a target this emulator holds no trace of to report no sampled \
         trace, got {completed}"
    );
    assert_eq!(
        str_field(&completed, "ReasonCode"),
        MODEL_MONITOR_EXECUTION_REASON_NO_TRAFFIC,
        "expected a run that scored nothing to report why, got {completed}"
    );
}

/// One row of the schedule table: the expression a configuration runs on, how far back it
/// started running, and the instants its runs then fall at.
struct Row {
    case: &'static str,
    name: &'static str,
    expression: &'static str,
    /// The instant the configuration started running, from the row's own reading of the clock.
    active_at: fn(u64) -> u64,
    /// The instants its runs fall at, oldest first, from that same instant.
    runs: fn(u64) -> Vec<u64>,
}

/// The most recent whole hour at or before `now` — the grid the documented hourly `cron(…)`
/// expression names.
fn hour_floor(now: u64) -> u64 {
    now - now % 3_600
}

/// The most recent 12:00 UTC at or before `now` — the instant the documented daily `cron(…)`
/// expression names.
fn latest_noon(now: u64) -> u64 {
    let midnight = now - now % 86_400;
    if now >= midnight + 43_200 {
        midnight + 43_200
    } else {
        midnight - 86_400 + 43_200
    }
}

/// RULE: the runs a configuration has are the instants its own `ScheduleConfig` has already
/// made due, counted from the instant it started running, and they are reported newest first.
#[tokio::test]
async fn runs_fall_on_the_instants_the_configuration_s_schedule_names() {
    // Rows differ along the FORM of the expression and the cadence it names: a rate in each of
    // the two units this family's schedules are written in, the hourly and the daily cron
    // expressions SageMaker's monitoring schedules document
    // (`smithy_query(query="doc",shape="ScheduleConfig",member="ScheduleExpression")`), and a
    // value that is not a schedule at all.
    let rows = [
        Row {
            case: "a rate in hours, running for five hours",
            name: "rateHours",
            expression: "rate(1 hour)",
            active_at: |now| now - 5 * 3_600,
            runs: |now| (0..=5).map(|k| now - 5 * 3_600 + k * 3_600).collect(),
        },
        Row {
            case: "a rate in minutes, running for two hours",
            name: "rateMinutes",
            expression: "rate(30 minutes)",
            active_at: |now| now - 2 * 3_600,
            runs: |now| (0..=4).map(|k| now - 2 * 3_600 + k * 1_800).collect(),
        },
        Row {
            case: "the documented hourly cron, running for five hours",
            name: "cronHourly",
            expression: "cron(0 * ? * * *)",
            active_at: |now| hour_floor(now) - 5 * 3_600,
            runs: |now| {
                (0..=5)
                    .map(|k| hour_floor(now) - 5 * 3_600 + k * 3_600)
                    .collect()
            },
        },
        Row {
            case: "the documented daily cron at noon, running for three days",
            name: "cronDaily",
            expression: "cron(0 12 ? * * *)",
            active_at: |now| latest_noon(now) - 3 * 86_400,
            runs: |now| {
                (0..=3)
                    .map(|k| latest_noon(now) - 3 * 86_400 + k * 86_400)
                    .collect()
            },
        },
        Row {
            case: "a value that is not a schedule, running for five hours",
            name: "unreadableSchedule",
            expression: "every now and then",
            active_at: |now| now - 5 * 3_600,
            runs: |_| Vec::new(),
        },
    ];

    let emulator = Emulator::new();
    let now = whole_second_now();
    for row in &rows {
        let case = row.case;
        create_config(&emulator, row.name, row.expression).await;
        backdate(&emulator, row.name, (row.active_at)(now));

        let listed = emulator
            .executions(&json!({ "ModelMonitorConfigNameOrArn": row.name }))
            .await;
        // "Newest first", so the expected instants are read back to front.
        let expected: Vec<f64> = (row.runs)(now)
            .into_iter()
            .rev()
            .map(|at| at as f64)
            .collect();
        assert_eq!(
            scheduled_instants(&listed),
            expected,
            "case {case:?}: expected runs scheduled at {expected:?}, got {listed}"
        );
    }
}

/// RULE: the listing reports one page at a time, newest first, cut by `MaxResults` under the
/// service's own ceiling, and a `NextToken` resumes exactly after the run the page stopped at,
/// so walking from the first page reports every run exactly once.
#[tokio::test]
async fn a_token_walks_every_run_of_a_configuration_exactly_once() {
    let emulator = Emulator::new();
    create_config(&emulator, "pagedRuns", "rate(1 hour)").await;
    let now = whole_second_now();
    let active_at = now - 60 * 3_600;
    backdate(&emulator, "pagedRuns", active_at);
    // One run at the instant the configuration started running, and one for each hour since.
    let expected: Vec<f64> = (0..=60)
        .rev()
        .map(|k: u64| (active_at + k * 3_600) as f64)
        .collect();

    // Rows differ along the page size asked for: none (the service's ceiling applies), one
    // under it, and one past the modelled maximum of 100, which the ceiling still caps.
    for (case, max_results, expected_first_page) in [
        ("no MaxResults", None, PAGE_CEILING),
        ("MaxResults of five", Some(5), 5),
        ("MaxResults at the modelled maximum", Some(100), PAGE_CEILING),
    ] {
        let mut seen: Vec<f64> = Vec::new();
        let mut token: Option<String> = None;
        let mut first_page = None;
        loop {
            let mut request = json!({ "ModelMonitorConfigNameOrArn": "pagedRuns" });
            if let Some(max) = max_results {
                request["MaxResults"] = json!(max);
            }
            if let Some(resume) = &token {
                request["NextToken"] = json!(resume);
            }
            let listed = emulator.executions(&request).await;
            let page = scheduled_instants(&listed);
            first_page.get_or_insert(page.len());
            seen.extend(page);
            match listed.get("NextToken").and_then(Value::as_str) {
                None => break,
                Some(next) => token = Some(next.to_string()),
            }
        }
        assert_eq!(
            first_page,
            Some(expected_first_page),
            "case {case:?}: expected {expected_first_page} runs on the first page, got \
             {first_page:?}"
        );
        assert_eq!(
            seen, expected,
            "case {case:?}: expected the whole history newest first, got {seen:?}"
        );
    }
}

/// RULE: the listing selects on the status a run carries and on each bound of the instant it
/// was scheduled at, both bounds inclusive.
#[tokio::test]
async fn a_listing_selects_on_the_status_and_on_each_scheduled_bound() {
    let emulator = Emulator::new();
    create_config(&emulator, "filteredRuns", "rate(1 hour)").await;
    let now = whole_second_now();
    let active_at = now - 60 * 3_600;
    backdate(&emulator, "filteredRuns", active_at);

    // The instant the run `hours` after the configuration started running was scheduled at.
    let bound = |hours: u64| (active_at + hours * 3_600) as f64;
    // Rows differ along which filter is applied and what it then selects: the status every run
    // scheduled hours ago carries, a status no run of this emulator reaches, a status those
    // runs have long left behind, and each bound of the scheduled instant on its own, together,
    // and inverted. Every window below holds fewer runs than one page.
    let cases: Vec<(&str, Value, Vec<f64>)> = vec![
        (
            "the status every run that ended hours ago carries",
            json!({
                "StatusEquals": MODEL_MONITOR_EXECUTION_STATUS_COMPLETED,
                "ScheduledAfter": bound(55),
                "ScheduledBefore": bound(57),
            }),
            (55..=57).rev().map(bound).collect(),
        ),
        (
            "a status those same runs have long left behind",
            json!({ "StatusEquals": "Pending", "ScheduledBefore": bound(57) }),
            Vec::new(),
        ),
        (
            "a status no run of this emulator reaches",
            json!({ "StatusEquals": "Stopped" }),
            Vec::new(),
        ),
        (
            "both bounds, each inclusive",
            json!({ "ScheduledAfter": bound(10), "ScheduledBefore": bound(20) }),
            (10..=20).rev().map(bound).collect(),
        ),
        (
            "a lower bound alone",
            json!({ "ScheduledAfter": bound(58) }),
            (58..=60).rev().map(bound).collect(),
        ),
        (
            "an upper bound alone",
            json!({ "ScheduledBefore": bound(2) }),
            (0..=2).rev().map(bound).collect(),
        ),
        (
            "a window no run falls in",
            json!({ "ScheduledAfter": bound(10), "ScheduledBefore": bound(10) - 1.0 }),
            Vec::new(),
        ),
    ];

    for (case, filter, expected) in &cases {
        let mut request = json!({ "ModelMonitorConfigNameOrArn": "filteredRuns" });
        for (member, value) in filter.as_object().expect("each row's filter is an object") {
            request[member.as_str()] = value.clone();
        }
        let listed = emulator.executions(&request).await;
        assert_eq!(
            &scheduled_instants(&listed),
            expected,
            "case {case:?}: expected the runs at {expected:?}, got {listed}"
        );
        assert!(
            listed.get("NextToken").is_none(),
            "case {case:?}: expected the selected runs to fit one page, got {listed}"
        );
    }
}

/// RULE: an identifier this account holds no configuration for has run nothing, so the listing
/// reports the empty list — this operation declares no error of its own, unlike every reader of
/// the configuration itself.
#[tokio::test]
async fn an_identifier_no_configuration_answers_to_reports_no_run() {
    let emulator = Emulator::new();
    create_config(&emulator, "heldRuns", "rate(1 hour)").await;
    backdate(&emulator, "heldRuns", whole_second_now() - 3 * 3_600);

    // Rows: an identifier nothing was created under, in each form
    // `ModelMonitorConfigNameOrArn` takes, and an ARN naming another Region — which addresses
    // no configuration here, because the Region is part of a configuration's identity.
    let absent_arn = format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-monitor-config/nobody");
    let other_region =
        format!("arn:aws:sagemaker:eu-west-3:{ACCOUNT}:model-monitor-config/heldRuns");
    for (case, identifier) in [
        ("a name nothing was created under", "nobody"),
        ("an ARN nothing was created under", absent_arn.as_str()),
        ("an ARN naming another Region", other_region.as_str()),
    ] {
        let listed = emulator
            .executions(&json!({ "ModelMonitorConfigNameOrArn": identifier }))
            .await;
        assert_eq!(
            (summaries(&listed).len(), listed.get("NextToken")),
            (0, None),
            "case {case:?}: expected no run and no token, got {listed}"
        );
    }

    // The configuration this account DOES hold still reports its runs, so the empty answers
    // above are about the identifier and not about the listing.
    let listed = emulator
        .executions(&json!({ "ModelMonitorConfigNameOrArn": "heldRuns" }))
        .await;
    assert_eq!(
        summaries(&listed).len(),
        4,
        "expected the four runs the schedule has made due, got {listed}"
    );
}

/// RULE: a request the listing cannot serve is refused with HTTP 400 — a pagination token that
/// names no run of the result set, and a `MaxResults` outside the bounds the model publishes
/// for it.
#[tokio::test]
async fn the_listing_refuses_what_it_cannot_serve() {
    let emulator = Emulator::new();
    create_config(&emulator, "refusalRuns", "rate(1 hour)").await;
    backdate(&emulator, "refusalRuns", whole_second_now() - 3 * 3_600);

    // Rows: a token that is not one this service minted, and one naming a run the result set
    // does not hold.
    let cases: Vec<(&str, Value, String)> = vec![
        (
            "a token this service never minted",
            json!({ "ModelMonitorConfigNameOrArn": "refusalRuns", "NextToken": "not-a-token" }),
            STALE_PAGE_TOKEN.to_string(),
        ),
        (
            "a token naming a run the result set does not hold",
            json!({
                "ModelMonitorConfigNameOrArn": "refusalRuns",
                "NextToken": state::encode_page_token("1.000000000"),
            }),
            STALE_PAGE_TOKEN.to_string(),
        ),
    ];
    for (case, request, expected) in &cases {
        let (status, parsed) = emulator.call("ListModelMonitorExecutions", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {parsed}"
        );
        assert_eq!(
            &message_field(&parsed),
            expected,
            "case {case:?}: expected the refusal to read {expected:?}, got {parsed}"
        );
    }

    // `MaxResults` is modelled `range 1..100`, so a value one past either bound never reaches
    // the handler: the validating walk refuses it.
    for (case, max_results) in [
        ("max-results-below-one", 0),
        ("max-results-above-one-hundred", 101),
    ] {
        let (status, parsed) = emulator
            .call(
                "ListModelMonitorExecutions",
                &json!({ "ModelMonitorConfigNameOrArn": "refusalRuns", "MaxResults": max_results }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {parsed}"
        );
    }

    // Nothing above reached state: the configuration still reports its runs.
    let listed = emulator
        .executions(&json!({ "ModelMonitorConfigNameOrArn": "refusalRuns" }))
        .await;
    assert_eq!(
        summaries(&listed).len(),
        4,
        "expected the four runs the schedule has made due to still be reported, got {listed}"
    );
}

/// RULE: a reader of the model monitor CONFIGURATION refuses an identifier this account holds
/// no configuration for with the modelled `ResourceNotFound` (HTTP 400) carrying
/// `Config [<arn>] does not exist` — the subject in SQUARE BRACKETS, no closing period, and the
/// bracketed identifier always the model-monitor-config ARN the request's
/// `ModelMonitorConfigNameOrArn` resolves to in the Region it signed for, whichever of the two
/// forms it arrived in. The error's own class travels in the response's error-code field, never
/// in the sentence.
///
/// The rows differ along what the rule generalises over: the operation that resolves the
/// identifier (every implemented one that reads or writes a configuration by name or ARN), the
/// identifier's FORM (`^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:model-monitor-config/`
/// `\S+|[a-zA-Z][a-zA-Z0-9-_]{0,127})$`, smithy_query query="operation"
/// operation="GetModelMonitorConfig") and its shape — the shortest name, a long one, one
/// carrying both separators the pattern admits, an ARN of another Region and an ARN of another
/// account, each of which addresses no configuration here.
#[tokio::test]
async fn a_configuration_no_identifier_resolves_to_is_refused_naming_its_resolved_arn() {
    let emulator = Emulator::new();
    create_config(&emulator, "heldConfig", "rate(1 hour)").await;

    let long_name = format!("c{}", "a".repeat(120));
    let rows: Vec<(&str, String)> = vec![
        ("the shortest name", "c".to_string()),
        ("a long name", long_name),
        ("a name carrying both separators", "mm-config_9".to_string()),
        ("a near miss of the held configuration", "heldConfigs".to_string()),
        (
            "an ARN nothing was created under",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-monitor-config/nobody"),
        ),
        (
            "an ARN of another Region",
            format!("arn:aws:sagemaker:eu-west-3:{ACCOUNT}:model-monitor-config/heldConfig"),
        ),
        (
            "an ARN of another account",
            format!("arn:aws:sagemaker:{REGION}:210987654321:model-monitor-config/heldConfig"),
        ),
    ];

    for (case, identifier) in rows {
        // A NAME is resolved against the Region the request signed for; an ARN is the
        // identifier the caller already sent, so it is echoed as it arrived.
        let resolved = if identifier.starts_with("arn:") {
            identifier.clone()
        } else {
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-monitor-config/{identifier}")
        };
        let expected = format!("Config [{resolved}] does not exist");
        for operation in [
            "GetModelMonitorConfig",
            "DeleteModelMonitorConfig",
            "UpdateModelMonitorConfig",
        ] {
            let case = format!("{case}/{operation}");
            let (status, refused) = emulator
                .call(
                    operation,
                    &json!({ "ModelMonitorConfigNameOrArn": &identifier }),
                )
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ResourceNotFound"),
                "case {case}: expected 400 ResourceNotFound, got {status} with {refused}"
            );
            let reported = message_field(&refused);
            assert_eq!(
                reported, expected,
                "case {case}: expected {expected:?}, got {reported:?}"
            );
            assert!(
                !reported.contains("ResourceNotFound"),
                "case {case}: the sentence repeats no error code, got {reported:?}"
            );
        }
    }

    // The configuration this account DOES hold is still read back by either form of its
    // identifier, so the refusals above are the identifier failing to resolve.
    let held_arn = format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-monitor-config/heldConfig");
    for identifier in ["heldConfig".to_string(), held_arn.clone()] {
        let read = emulator
            .ok(
                "GetModelMonitorConfig",
                &json!({ "ModelMonitorConfigNameOrArn": identifier }),
            )
            .await;
        assert_eq!(
            str_field(&read, "ModelMonitorConfigArn"),
            held_arn,
            "case the held configuration: it must be served, got {read}"
        );
    }
}
