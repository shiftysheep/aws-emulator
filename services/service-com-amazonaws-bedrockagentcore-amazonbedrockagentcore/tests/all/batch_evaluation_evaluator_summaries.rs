// SPDX-License-Identifier: CC0-1.0

//! What a batch evaluation reports its EVALUATORS made of the sessions they rated.
//!
//! RULE under test: beside its session counters, a batch evaluation's `evaluationResults`
//! carries one `EvaluatorSummary` for every evaluator that rated at least one of the job's
//! sessions — "a list of per-evaluator summary statistics" (source: smithy_query
//! query="shape" shape="EvaluationJobResults", member `evaluatorSummaries`) — whose
//! `statistics.averageScore` is "the average score across all evaluated sessions for this
//! evaluator" (same call, shape `EvaluatorStatistics`), whose `totalEvaluated` is "the total
//! number of sessions evaluated by this evaluator" and whose `totalFailed` counts the sessions
//! that evaluator could not rate. An evaluator that rated nothing has no summary, and a job
//! whose run rated nothing at all carries no `evaluatorSummaries` member.
//!
//! `totalFailed` is nought on every row because this emulator's run cannot leave a session
//! reached but unrated: a session's rating is a MEASUREMENT over the spans the run has already
//! read, so every session it reaches is scored and the failure that member counts has no way to
//! arise here. The rows state the member rather than leaving it unread, so a later change that
//! can produce one is seen here.
//!
//! The rows below span what the rule generalises over: how many evaluators rated, how many
//! sessions each of them rated, what the scores were (so the reported mean is not any single
//! score), an evaluator the start asked for that rated nothing, a job that names no evaluator
//! at all, and a score recorded under an evaluator the start did not name.
//!
//! WHAT THE SCORES ARE here: the ones a RUN recorded on the job
//! ([`agentcore::state::BatchEvaluationRecord::scores`]). This suite mounts this service alone
//! and records them itself, because what each row pins is the FOLD over a chosen set of scores —
//! five unequal values whose mean is no one of them, two evaluators scored apart, an evaluator
//! scored not at all — and a run measuring real spans chooses its own values rather than those.
//! Each case therefore waits for the job's own run to be over and then records what a run that
//! found sessions would have recorded, which is the test reaching into the store the handlers
//! share rather than an emulator behaviour. The run that PRODUCES those scores — discovering its
//! sessions in a log group, rating them and writing the results — is driven end to end by
//! `batch_evaluation_results_reach_their_log_group.rs` in this same test target.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// One score a run recorded: the session it is of, the evaluator that rated it (absent for a
/// job that names no evaluator at all) and the value it came to.
type Score = (&'static str, Option<&'static str>, f64);

/// One expected summary: the evaluator it belongs to, its average score and how many sessions
/// it rated.
type Summary = (Option<&'static str>, f64, i64);

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can record a run's scores and age a job's clock without sleeping.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body. The SigV4 credential scope is
/// what routes the request to this service.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |v| bytes::Bytes::from(v.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Start one job and answer the `batchEvaluationId` this emulator minted for it.
async fn start(router: &MultiServiceRouter, case: &str, name: &str, evaluators: &[&str]) -> String {
    let mut request = json!({
        "batchEvaluationName": name,
        "dataSourceConfig": {"cloudWatchLogs": {
            "serviceNames": ["checkout-agent"],
            "logGroupNames": ["/aws/bedrock-agentcore/checkout"],
        }},
    });
    if !evaluators.is_empty() {
        request["evaluators"] = Value::Array(
            evaluators
                .iter()
                .map(|id| json!({"evaluatorId": id}))
                .collect(),
        );
    }
    let (status, started) = send(
        router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(request),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
    );
    started
        .get("batchEvaluationId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a minted batchEvaluationId, got {started}")
        })
        .to_string()
}

/// `GetBatchEvaluation`: `GET /evaluations/batch-evaluate/{batchEvaluationId}`.
async fn get_batch_evaluation(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, read) = send(
        router,
        "GET",
        &format!("/evaluations/batch-evaluate/{id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetBatchEvaluation, got {status} with {read}"
    );
    read
}

/// The summary `ListBatchEvaluations` carries for one job, so a listing and a read of the same
/// job can be held to the same results.
async fn listed(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = send(router, "GET", "/evaluations/batch-evaluate?maxResults=100", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListBatchEvaluations, got {status} with {body}"
    );
    body.get("batchEvaluations")
        .and_then(Value::as_array)
        .and_then(|summaries| {
            summaries
                .iter()
                .find(|summary| summary.get("batchEvaluationId").and_then(Value::as_str) == Some(id))
                .cloned()
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected {id} among the listed jobs, got {body}"))
}

/// A deadline far longer than a run of a job with nothing to read needs, so a loaded host is
/// never the reason a case fails.
const GENEROUS_DEADLINE: Duration = Duration::from_secs(60);

/// Wait until the job's own run is over — the run records the instant it finished on the job as
/// the last thing it does, so a job carrying that instant has finished recording whatever it
/// found. Waits for the CONDITION rather than for a span, and nothing a case records afterwards
/// can be overwritten by a run still going.
async fn once_the_run_is_over(engine: &engine::InMemoryEngine, case: &str, id: &str) {
    let deadline = Instant::now() + GENEROUS_DEADLINE;
    loop {
        {
            let state = agentcore::state::service_state(engine).expect("the service state");
            let store = state.lock();
            if store
                .batch_evaluations
                .get(id)
                .is_none_or(|job| job.run_finished_at.is_some())
            {
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run of {id} was still going after {GENEROUS_DEADLINE:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Record on the stored job what a run that discovered sessions would have recorded: the
/// sessions it got through and what each evaluator rated each of them.
fn record_the_run(engine: &engine::InMemoryEngine, case: &str, id: &str, scores: &[Score]) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .batch_evaluations
        .get_mut(id)
        .unwrap_or_else(|| panic!("case {case:?}: expected the job {id} that was just started"));
    let mut sessions: Vec<String> = Vec::new();
    for (session, _, _) in scores {
        if !sessions.iter().any(|held| held == session) {
            sessions.push((*session).to_string());
        }
    }
    job.evaluated_sessions = sessions;
    job.scores = scores
        .iter()
        .map(|(session, evaluator, value)| agentcore::state::EvaluationScore {
            session_id: (*session).to_string(),
            evaluator_id: evaluator.map(str::to_string),
            value: *value,
            label: agentcore::state::label_for(*value).to_string(),
        })
        .collect();
}

/// Move the stored job's clock back past the end of its run, so the clock reports it
/// `COMPLETED` without a case waiting for the span.
fn carry_to_completion(engine: &engine::InMemoryEngine, case: &str, id: &str) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .batch_evaluations
        .get_mut(id)
        .unwrap_or_else(|| panic!("case {case:?}: expected the job {id} that was just started"));
    job.created_at -= agentcore::state::BATCH_EVALUATION_RUN_SPAN + GENEROUS_DEADLINE;
}

/// How close two scores must be to be the same score: the mean is carried as a `Double`, so
/// the comparison allows for the last bits of one division.
const SCORE_TOLERANCE: f64 = 1e-9;

/// The rows: what each job's start asked for, what its run recorded, and the summaries it must
/// therefore report.
#[allow(clippy::type_complexity)]
fn summary_cases() -> Vec<(&'static str, &'static str, Vec<&'static str>, Vec<Score>, Vec<Summary>)>
{
    vec![
        (
            "one evaluator over one session",
            "one_session",
            vec!["Builtin.Helpfulness"],
            vec![("session-01", Some("Builtin.Helpfulness"), 0.5)],
            vec![(Some("Builtin.Helpfulness"), 0.5, 1)],
        ),
        (
            "one evaluator over five sessions, no score equal to the mean of them",
            "five_sessions",
            vec!["Builtin.Helpfulness"],
            vec![
                ("session-01", Some("Builtin.Helpfulness"), 1.0),
                ("session-02", Some("Builtin.Helpfulness"), 0.0),
                ("session-03", Some("Builtin.Helpfulness"), 0.25),
                ("session-04", Some("Builtin.Helpfulness"), 0.75),
                ("session-05", Some("Builtin.Helpfulness"), 0.4),
            ],
            vec![(Some("Builtin.Helpfulness"), 0.48, 5)],
        ),
        (
            "two evaluators over the same two sessions, each summarised on its own scores",
            "two_evaluators",
            vec!["Builtin.Correctness", "Builtin.Helpfulness"],
            vec![
                ("session-01", Some("Builtin.Correctness"), 1.0),
                ("session-01", Some("Builtin.Helpfulness"), 0.0),
                ("session-02", Some("Builtin.Correctness"), 0.5),
                ("session-02", Some("Builtin.Helpfulness"), 1.0),
            ],
            vec![
                (Some("Builtin.Correctness"), 0.75, 2),
                (Some("Builtin.Helpfulness"), 0.5, 2),
            ],
        ),
        (
            "an evaluator the start asked for that rated nothing has no summary",
            "rated_nothing",
            vec![
                "Builtin.Correctness",
                "Builtin.Helpfulness",
                "ThirdParty.Ragas.Faithfulness",
            ],
            vec![
                ("session-01", Some("Builtin.Correctness"), 0.2),
                ("session-02", Some("Builtin.Correctness"), 0.4),
                ("session-01", Some("ThirdParty.Ragas.Faithfulness"), 1.0),
            ],
            vec![
                (Some("Builtin.Correctness"), 0.3, 2),
                (Some("ThirdParty.Ragas.Faithfulness"), 1.0, 1),
            ],
        ),
        (
            "a job that names no evaluator summarises the rating with no evaluatorId",
            "no_evaluator",
            vec![],
            vec![
                ("session-01", None, 1.0),
                ("session-02", None, 0.0),
                ("session-03", None, 0.5),
            ],
            vec![(None, 0.5, 3)],
        ),
        (
            "a score recorded under an evaluator the start did not name is summarised too",
            "unnamed_evaluator",
            vec!["Builtin.Helpfulness"],
            vec![
                ("session-01", Some("Builtin.Helpfulness"), 1.0),
                ("session-01", Some("Builtin.Goal.Accuracy"), 0.25),
                ("session-02", Some("Builtin.Goal.Accuracy"), 0.75),
            ],
            vec![
                (Some("Builtin.Helpfulness"), 1.0, 1),
                (Some("Builtin.Goal.Accuracy"), 0.5, 2),
            ],
        ),
    ]
}

/// RULE: a finished batch evaluation reports one summary per evaluator that rated at least one
/// of its sessions, each carrying the mean of the scores THAT evaluator recorded, how many
/// sessions it rated and how many of them it could not rate.
#[tokio::test]
async fn evaluator_summaries_fold_the_scores_each_evaluator_recorded() {
    let (router, engine) = emulator();

    for (case, name, evaluators, scores, expected) in summary_cases() {
        let id = start(&router, case, name, &evaluators).await;
        once_the_run_is_over(&engine, case, &id).await;
        record_the_run(&engine, case, &id, &scores);
        carry_to_completion(&engine, case, &id);

        let read = get_batch_evaluation(&router, case, &id).await;
        assert_eq!(
            read.get("status").and_then(Value::as_str),
            Some("COMPLETED"),
            "case {case:?}: expected the job to be reported COMPLETED, got {read}"
        );
        let results = read
            .get("evaluationResults")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected evaluationResults, got {read}"));

        // The counters report the sessions the run got through, so the summaries and the
        // counters are about the same sessions.
        let sessions = scores
            .iter()
            .map(|(session, _, _)| *session)
            .collect::<std::collections::BTreeSet<&str>>()
            .len() as i64;
        assert_eq!(
            results.get("totalNumberOfSessions").and_then(Value::as_i64),
            Some(sessions),
            "case {case:?}: expected {sessions} session(s) in total, got {results}"
        );

        let summaries = results
            .get("evaluatorSummaries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected evaluatorSummaries on a finished job, got {results}")
            });
        assert_eq!(
            summaries.len(),
            expected.len(),
            "case {case:?}: expected {} summary/summaries, got {results}",
            expected.len()
        );
        for (at, (evaluator_id, average, total_evaluated)) in expected.iter().enumerate() {
            let summary = &summaries[at];
            assert_eq!(
                summary.get("evaluatorId").and_then(Value::as_str),
                *evaluator_id,
                "case {case:?}: expected summary {at} to belong to {evaluator_id:?}, got {summary}"
            );
            let reported = summary
                .get("statistics")
                .and_then(|statistics| statistics.get("averageScore"))
                .and_then(Value::as_f64)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected an averageScore on summary {at}, got {summary}")
                });
            assert!(
                (reported - average).abs() < SCORE_TOLERANCE,
                "case {case:?}: expected summary {at} to average {average}, got {reported} in \
                 {summary}"
            );
            assert_eq!(
                summary.get("totalEvaluated").and_then(Value::as_i64),
                Some(*total_evaluated),
                "case {case:?}: expected summary {at} to have evaluated {total_evaluated} \
                 session(s), got {summary}"
            );
            assert_eq!(
                summary.get("totalFailed").and_then(Value::as_i64),
                Some(0),
                "case {case:?}: expected summary {at} to report no failed session, since every \
                 session the run reached was rated, got {summary}"
            );
            // `evaluationDimensionName` "is set only for evaluators that use a
            // multi-dimensional rating scale" (source: smithy_query query="shape"
            // shape="EvaluatorSummary"), and every rating here is on one scale.
            assert_eq!(
                summary.get("evaluationDimensionName"),
                None,
                "case {case:?}: expected no evaluationDimensionName on a single-scale rating, got \
                 {summary}"
            );
        }

        // A listing of the same job reports the same aggregated results, so a client that reads
        // the summaries from either surface reads one answer.
        let summary = listed(&router, case, &id).await;
        assert_eq!(
            summary.get("evaluationResults"),
            Some(&results),
            "case {case:?}: expected the listed job to carry the same evaluationResults as a read \
             of it, got {summary}"
        );
    }
}

/// RULE: a job whose run rated nothing reports its session counters alone — there is no
/// evaluator to summarise, so the member is absent rather than an empty list.
#[tokio::test]
async fn a_job_that_rated_nothing_reports_no_evaluator_summary() {
    let (router, engine) = emulator();
    let case = "a finished job whose run rated no session";

    let id = start(&router, case, "rated_none", &["Builtin.Helpfulness"]).await;
    once_the_run_is_over(&engine, case, &id).await;
    carry_to_completion(&engine, case, &id);

    let read = get_batch_evaluation(&router, case, &id).await;
    assert_eq!(
        read.get("status").and_then(Value::as_str),
        Some("COMPLETED"),
        "case {case:?}: expected the job to be reported COMPLETED, got {read}"
    );
    let results = read
        .get("evaluationResults")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected evaluationResults, got {read}"));
    assert_eq!(
        results.get("evaluatorSummaries"),
        None,
        "case {case:?}: expected no per-evaluator summary for a job that rated nothing, got \
         {results}"
    );
    assert_eq!(
        results.get("totalNumberOfSessions").and_then(Value::as_i64),
        Some(0),
        "case {case:?}: expected no session to be counted, got {results}"
    );
}
