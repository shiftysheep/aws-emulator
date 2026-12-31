// SPDX-License-Identifier: CC0-1.0

//! What a RULE makes of a reported run: the per-gate checks a run reports and the hash that
//! identifies the rule those checks were taken against.
//!
//! The rule under test: **a run with a rule reports one check per gate it is CHECKED against —
//! every gate the rule declares, preceded by the maximum the service applies to the share of
//! cases that could not be scored when no `min` or `max` gate of the rule names that metric —
//! each check carrying ITS gate's metric and bound, `observed` being what the run measured for
//! that metric, `passed` whether that value satisfies that gate's bound, and `decisive` marking
//! the first gate that did not hold once the run has ended; and every response echoing the rule
//! carries the `contentHash` of its case criteria and gates.** The checks are a reading of the
//! run's own cases, so a run still open reports what its gates read over the cases reported so
//! far, with no verdict until it ends.
//!
//! The rows differ along what the rule's gates measure (the pass rate, the unscored share, one
//! evaluator's average), along the kind of bound each carries, along whether the rule bounds the
//! unscored share itself, and along which gate — the applied one or a declared one — is the one
//! that does not hold.

use std::sync::Arc;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use serde_json::json;
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::complete_experiment_run::CompleteExperimentRun;
use omni::ops::create_experiment::CreateExperiment;
use omni::ops::get_experiment_run::GetExperimentRun;
use omni::ops::put_experiment_run_results::PutExperimentRunResults;
use omni::ops::types::{
    CaseCriterion, CaseEvaluatorResult, CaseTurn, CompleteExperimentRunInput,
    CompleteExperimentRunOutput, CreateExperimentInput, CustomTarget, DatasetExperimentConfig,
    EvaluatorCriterion, EvaluatorRef, ExperimentCaseResult, ExperimentConfig, ExperimentEvaluator,
    ExperimentProducer, ExperimentRunDataset, ExperimentRunDetails, ExperimentRule,
    ExperimentTarget, GateBound, GetExperimentRunInput, PutExperimentRunResultsInput,
    ReportedRunInfo, RuleThreshold, RunGate, RunMetric, ScoringError, TargetConfig,
    TargetDefinition, TargetUnitValue, VerdictCheck, COMPLETE_EXPERIMENT_RUN_INPUT_SCHEMA,
};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The evaluator every run below is scored with.
const EVALUATOR: &str = "helpfulness";

/// The emulator with the two services this suite needs — CloudWatch Logs holds the group a
/// completed run writes its records into — mounted on ONE engine, as `core/router/src/lib.rs`
/// mounts them.
struct Omni {
    engine: Arc<engine::InMemoryEngine>,
    service: omni::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
}

impl Omni {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(omni::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        let (parts, ()) = http::Request::builder()
            .method("POST")
            .uri("/service/CloudWatchOmniFrontend/operation/Unused")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEMULATOR/20260101/{REGION}/cloudwatch/aws4_request, \
                     SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(())
            .expect("a well-formed request")
            .into_parts();
        Self {
            service: omni::EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
            parts,
        }
    }

    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    /// Create the results log group — the ACCOUNT's, held by CloudWatch Logs — and an
    /// experiment writing its run records into it, and answer the experiment's id.
    async fn experiment(&self, leaf: &str) -> (String, String) {
        let group = format!("{}{leaf}", omni::state::RESULTS_LOG_GROUP_PREFIX);
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("logs.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{LOGS_TARGET_PREFIX}.CreateLogGroup"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEMULATOR/20260101/{REGION}/logs/aws4_request, \
                     SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(bytes::Bytes::from(
                json!({ "logGroupName": group }).to_string(),
            ))
            .expect("a well-formed request");
        let created = self.router.dispatch(request).await;
        assert_eq!(
            created.status().as_u16(),
            200,
            "expected the results log group to be created, got {:?}",
            created.body()
        );
        let experiment_id = CreateExperiment::new(Arc::clone(&self.engine))
            .handle(
                CreateExperimentInput {
                    client_token: None,
                    name: Some(format!("answers-{leaf}")),
                    description: None,
                    target: ExperimentTarget {
                        name: Some("Answer service".to_string()),
                        service_name: "answer-service".to_string(),
                        environment: "staging".to_string(),
                        definition: TargetDefinition::Custom(TargetUnitValue {}),
                    },
                    experiment_type: "DATASET".to_string(),
                    experiment_config: ExperimentConfig::Dataset(DatasetExperimentConfig {
                        execution_role_arn: "arn:aws:iam::000000000000:role/OmniRunner".to_string(),
                        results_log_group: group.clone(),
                        trace_log_groups: None,
                        collect_trace_stats: None,
                    }),
                    tags: None,
                },
                &self.ctx(),
            )
            .await
            .expect("the create is accepted")
            .experiment
            .experiment_id;
        (experiment_id, group)
    }

    /// Report `scores` into `run_id` of `experiment_id` under a rule whose gates are `gates`,
    /// and answer the run as the completion reports it.
    async fn reported_run(
        &self,
        case: &str,
        experiment_id: &str,
        run_id: &str,
        gates: Vec<RunGate>,
        scores: &[Option<f64>],
    ) {
        PutExperimentRunResults::new(Arc::clone(&self.engine))
            .handle(
                PutExperimentRunResultsInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                    client_token: None,
                    run: Some(run_info(gates, i32::try_from(scores.len()).unwrap_or(0))),
                    results: scores
                        .iter()
                        .enumerate()
                        .map(|(index, score)| reported_case(index, *score))
                        .collect(),
                },
                &self.ctx(),
            )
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: expected the report to be accepted, got {error:?}")
            });
    }

    async fn complete(&self, case: &str, experiment_id: &str, run_id: &str) -> ExperimentRunDetails {
        CompleteExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                CompleteExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: expected the completion to be accepted, got {error:?}")
            })
            .run
    }

    async fn get(&self, case: &str, experiment_id: &str, run_id: &str) -> ExperimentRunDetails {
        GetExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                GetExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: expected the run to be readable, got {error:?}")
            })
            .run
    }

    /// Dispatch one rpcv2Cbor request over HTTP and return the status and the body, so a row is
    /// proved in the bytes a client reads as well as through the handler.
    async fn over_the_wire<I: SerializableStruct>(
        &self,
        operation: &str,
        input_schema: &Schema,
        input: &I,
    ) -> (u16, bytes::Bytes) {
        let codec = CborCodec::default();
        let mut serializer = codec.create_serializer();
        serializer
            .write_struct(input_schema, input)
            .expect("the input shape serializes");
        let mut builder = http::Request::builder()
            .method("POST")
            .uri(format!(
                "/service/CloudWatchOmniFrontend/operation/{operation}"
            ))
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor");
        for (name, value) in &self.parts.headers {
            builder = builder.header(name, value);
        }
        let request = builder
            .body(bytes::Bytes::from(serializer.finish()))
            .expect("a well-formed rpcv2Cbor request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().clone())
    }
}

/// A gate on the share of cases that could not be scored, bounded above.
fn not_scored_at_most(max: f64) -> RunGate {
    RunGate {
        metric: RunMetric::notScoredRate(TargetUnitValue {}),
        bound: Some(GateBound::Max(max)),
    }
}

/// A gate on the run's pass rate, bounded below.
fn pass_rate_at_least(min: f64) -> RunGate {
    RunGate {
        metric: RunMetric::passRate(TargetUnitValue {}),
        bound: Some(GateBound::Min(min)),
    }
}

/// A gate on the evaluator's average score, bounded below.
fn average_at_least(min: f64) -> RunGate {
    RunGate {
        metric: RunMetric::evaluatorAverage(EvaluatorRef {
            evaluator_id: EVALUATOR.to_string(),
        }),
        bound: Some(GateBound::Min(min)),
    }
}

/// The rule every run below is judged by: a case passes when the evaluator scored it at least
/// 0.5, and the run passes when every one of `gates` holds.
fn rule(gates: Vec<RunGate>) -> ExperimentRule {
    ExperimentRule {
        source: "INLINE".to_string(),
        name: Some("answers must help".to_string()),
        case_criteria: Some(vec![CaseCriterion::Evaluator(EvaluatorCriterion {
            evaluator_id: EVALUATOR.to_string(),
            threshold: RuleThreshold::minScore(0.5),
        })]),
        gates,
        content_hash: None,
    }
}

/// The definition of a reported run of `case_count` cases under the rule `gates`.
fn run_info(gates: Vec<RunGate>, case_count: i32) -> ReportedRunInfo {
    ReportedRunInfo {
        producer: ExperimentProducer {
            kind: "SDK".to_string(),
            name: "omni-harness".to_string(),
            version: Some("1.2.3".to_string()),
            external_id: None,
        },
        rule: Some(rule(gates)),
        control: None,
        evaluators: Some(vec![ExperimentEvaluator {
            evaluator_id: EVALUATOR.to_string(),
            rating_scale: Some("NUMERIC".to_string()),
            score_direction: Some("HIGHER_IS_BETTER".to_string()),
        }]),
        target: Some(TargetConfig::Custom(CustomTarget {
            version: Some("answers-v7".to_string()),
            endpoint: None,
        })),
        dataset: ExperimentRunDataset {
            source: "FILE".to_string(),
            id: None,
            name: Some("answer-cases".to_string()),
            version: Some("3".to_string()),
            case_count: Some(case_count),
            content_hash: None,
        },
        metadata: None,
        description: Some("the nightly answer check".to_string()),
        started_at: None,
    }
}

/// A trace id of the form `ExperimentTraceId` admits — 32 hexadecimal digits — which every turn
/// of a COMPLETED case carries.
fn trace_id(case_id: &str) -> String {
    let digits: String = case_id.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("{digits:0<32}").chars().take(32).collect()
}

/// One case as a producer reports it: scored with `score`, or reported with a scoring error when
/// it carries none, which is what makes a case one the run could not score.
fn reported_case(index: usize, score: Option<f64>) -> ExperimentCaseResult {
    let case_id = format!("case-{index}");
    ExperimentCaseResult {
        session_id: None,
        execution_status: "COMPLETED".to_string(),
        status_reason: None,
        turns: Some(vec![CaseTurn {
            trace_id: Some(trace_id(&case_id)),
            input: Some(format!("ask {index}")),
            output: Some(format!("answer {index}")),
            truncated: None,
        }]),
        evaluators: Some(vec![CaseEvaluatorResult {
            evaluator_id: EVALUATOR.to_string(),
            score,
            label: None,
            explanation: None,
            explanation_truncated: None,
            error: score.is_none().then(|| ScoringError {
                code: "SCORING_ERROR".to_string(),
            }),
        }]),
        case_id,
    }
}

/// One check as a row states it: the metric's member name, its bound as a member name and a
/// value, what was observed, whether the gate held, and whether it was decisive.
type CheckShape = (String, String, f64, Option<f64>, bool, bool);

/// The shape of one check the service answered, in the terms a row states.
fn shape_of(check: &VerdictCheck) -> CheckShape {
    let metric = match &check.metric {
        RunMetric::passRate(_) => "passRate".to_string(),
        RunMetric::notScoredRate(_) => "notScoredRate".to_string(),
        RunMetric::evaluatorAverage(reference) => {
            format!("evaluatorAverage({})", reference.evaluator_id)
        }
        RunMetric::regressedCases(_) => "regressedCases".to_string(),
        RunMetric::fixedCases(_) => "fixedCases".to_string(),
        RunMetric::regressedScores(_) => "regressedScores".to_string(),
        RunMetric::unpairedCaseRate(_) => "unpairedCaseRate".to_string(),
    };
    let (bound, value) = match &check.bound {
        Some(GateBound::Min(min)) => ("min".to_string(), *min),
        Some(GateBound::Max(max)) => ("max".to_string(), *max),
        Some(GateBound::vsControl(control)) => ("vsControl".to_string(), control.min_delta),
        None => ("none".to_string(), 0.0),
    };
    (
        metric,
        bound,
        value,
        check.observed,
        check.passed,
        check.decisive,
    )
}

/// A row's statement of one expected check.
fn expect(
    metric: &str,
    bound: &str,
    value: f64,
    observed: f64,
    passed: bool,
    decisive: bool,
) -> CheckShape {
    (
        metric.to_string(),
        bound.to_string(),
        value,
        Some(observed),
        passed,
        decisive,
    )
}

/// Require that `run` reports exactly `expected`, check for check.
fn assert_checks(case: &str, run: &ExperimentRunDetails, expected: &[CheckShape]) {
    let checks = run
        .checks
        .as_ref()
        .unwrap_or_else(|| panic!("case {case:?}: a run with a rule reports its checks, got {run:?}"));
    let shapes: Vec<CheckShape> = checks.iter().map(shape_of).collect();
    assert_eq!(
        shapes, expected,
        "case {case:?}: expected the checks {expected:?}, got {checks:?}"
    );
}

/// Require that `hash` is the form the model declares for a rule's content hash.
fn assert_hash_form(case: &str, hash: Option<&str>) {
    let hash = hash.unwrap_or_else(|| {
        panic!("case {case:?}: every response echoing a rule carries its contentHash, got none")
    });
    let digits = hash.strip_prefix("sha256:").unwrap_or_else(|| {
        panic!("case {case:?}: expected a contentHash of the form sha256:<64 hex digits>, got {hash:?}")
    });
    assert!(
        digits.len() == 64
            && digits
                .chars()
                .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit)),
        "case {case:?}: expected 64 lowercase hex digits after sha256:, got {hash:?}"
    );
}

/// One row of the table below: the case, the run id, the rule's gates, the scores reported, the
/// checks the run owes, and its verdict with the reason code and the readable explanation.
type VerdictRow = (
    &'static str,
    &'static str,
    Vec<RunGate>,
    Vec<Option<f64>>,
    Vec<CheckShape>,
    (&'static str, &'static str, &'static str),
);

/// The rule: a completed run reports one check per gate it was checked against — the rule's own
/// gates, preceded by the maximum the service applies to the unscored share when no min or max
/// gate of the rule names that metric — each carrying its own gate's metric and bound, and the
/// verdict follows from the first gate that did not hold.
#[tokio::test]
async fn a_completed_run_reports_one_check_per_gate_it_was_checked_against() {
    let omni = Omni::new();
    let (experiment_id, _) = omni.experiment("verdict-checks").await;

    let rows: Vec<VerdictRow> = vec![
        (
            "a pass-rate gate that did not hold",
            "pass-rate-short",
            vec![pass_rate_at_least(0.75)],
            vec![Some(1.0), Some(0.0)],
            vec![
                expect("notScoredRate", "max", 0.05, 0.0, true, false),
                expect("passRate", "min", 0.75, 0.5, false, true),
            ],
            ("FAILED", "PASS_RATE_BELOW_MIN", "pass rate 50% (required 75%)"),
        ),
        (
            "the same rule on a run every gate of which held",
            "pass-rate-met",
            vec![pass_rate_at_least(0.75)],
            vec![Some(1.0), Some(1.0)],
            vec![
                expect("notScoredRate", "max", 0.05, 0.0, true, false),
                expect("passRate", "min", 0.75, 1.0, true, false),
            ],
            ("PASSED", "PASSED", "all checks passed"),
        ),
        (
            "an evaluator-average gate that held",
            "average-met",
            vec![average_at_least(3.0)],
            vec![Some(4.0), Some(3.0)],
            vec![
                expect("notScoredRate", "max", 0.05, 0.0, true, false),
                expect("evaluatorAverage(helpfulness)", "min", 3.0, 3.5, true, false),
            ],
            ("PASSED", "PASSED", "all checks passed"),
        ),
        (
            "an evaluator-average gate below its minimum",
            "average-short",
            vec![average_at_least(3.0)],
            vec![Some(1.0), Some(2.0)],
            vec![
                expect("notScoredRate", "max", 0.05, 0.0, true, false),
                expect(
                    "evaluatorAverage(helpfulness)",
                    "min",
                    3.0,
                    1.5,
                    false,
                    true,
                ),
            ],
            (
                "FAILED",
                "AVERAGE_BELOW_MIN",
                "average score for helpfulness 1.5 (required 3)",
            ),
        ),
        (
            "a rule bounding the unscored share itself, which the applied maximum does not join",
            "unscored-bounded",
            vec![not_scored_at_most(0.5), pass_rate_at_least(0.5)],
            vec![Some(1.0), None],
            vec![
                expect("notScoredRate", "max", 0.5, 0.5, true, false),
                expect("passRate", "min", 0.5, 0.5, true, false),
            ],
            ("PASSED", "PASSED", "all checks passed"),
        ),
        (
            "the applied maximum deciding the verdict for a rule that bounds it in no gate",
            "unscored-applied",
            vec![pass_rate_at_least(0.5)],
            vec![Some(1.0), None],
            vec![
                expect("notScoredRate", "max", 0.05, 0.5, false, true),
                expect("passRate", "min", 0.5, 0.5, true, false),
            ],
            (
                "FAILED",
                "NOT_SCORED_RATE_ABOVE_MAX",
                "not scored rate 50% (allowed 5%)",
            ),
        ),
    ];

    for (case, run_id, gates, scores, expected, (verdict, code, reason)) in rows {
        omni.reported_run(case, &experiment_id, run_id, gates, &scores)
            .await;
        let completed = omni.complete(case, &experiment_id, run_id).await;
        assert_checks(case, &completed, &expected);
        assert_eq!(
            (
                completed.verdict.as_deref(),
                completed.verdict_reason_code.as_deref(),
                completed.verdict_reason.as_deref()
            ),
            (Some(verdict), Some(code), Some(reason)),
            "case {case:?}: expected {verdict} ({code}) explained as {reason:?}, got {completed:?}"
        );
        assert_hash_form(
            case,
            completed
                .rule
                .as_ref()
                .and_then(|rule| rule.content_hash.as_deref()),
        );

        // The checks are state the run HOLDS, not a reading one response takes: the read-back
        // answers the same checks and the same hash.
        let read_back = omni.get(case, &experiment_id, run_id).await;
        assert_checks(case, &read_back, &expected);
        assert_eq!(
            read_back
                .rule
                .as_ref()
                .and_then(|rule| rule.content_hash.clone()),
            completed
                .rule
                .as_ref()
                .and_then(|rule| rule.content_hash.clone()),
            "case {case:?}: the read-back reports the rule the completion did, got {read_back:?}"
        );
    }
}

/// The checks a run reports are a reading of the cases it holds: a run that is still open
/// reports what each of its gates reads over the cases reported so far, with no check decisive
/// and no verdict, and the verdict arrives only when the run ends.
#[tokio::test]
async fn an_open_run_reports_the_reading_its_gates_take_and_no_verdict() {
    let omni = Omni::new();
    let (experiment_id, _) = omni.experiment("open-run-checks").await;
    let case = "a run still open under a two-gate rule";
    omni.reported_run(
        case,
        &experiment_id,
        "still-open",
        vec![average_at_least(3.0)],
        &[Some(4.0), Some(2.0)],
    )
    .await;

    let open = omni.get(case, &experiment_id, "still-open").await;
    assert_eq!(
        open.status, "RUNNING",
        "case {case:?}: the run has not ended, got {open:?}"
    );
    assert_checks(
        case,
        &open,
        &[
            expect("notScoredRate", "max", 0.05, 0.0, true, false),
            expect("evaluatorAverage(helpfulness)", "min", 3.0, 3.0, true, false),
        ],
    );
    assert_eq!(
        (
            open.verdict.as_deref(),
            open.verdict_reason_code.as_deref(),
            open.verdict_reason.as_deref()
        ),
        (None, None, None),
        "case {case:?}: a run that has not ended has reached no verdict, got {open:?}"
    );

    // One more case, and the gate reads the run as it now stands.
    PutExperimentRunResults::new(Arc::clone(&omni.engine))
        .handle(
            PutExperimentRunResultsInput {
                experiment_id: experiment_id.clone(),
                run_id: "still-open".to_string(),
                client_token: None,
                run: None,
                results: vec![reported_case(2, Some(0.0))],
            },
            &omni.ctx(),
        )
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: expected the second report to be accepted, got {error:?}"));
    let open = omni.get(case, &experiment_id, "still-open").await;
    assert_checks(
        case,
        &open,
        &[
            expect("notScoredRate", "max", 0.05, 0.0, true, false),
            expect("evaluatorAverage(helpfulness)", "min", 3.0, 2.0, false, false),
        ],
    );

    // Ending the run is what decides the verdict, and the gate that did not hold is the
    // decisive check from then on.
    let completed = omni.complete(case, &experiment_id, "still-open").await;
    assert_checks(
        case,
        &completed,
        &[
            expect("notScoredRate", "max", 0.05, 0.0, true, false),
            expect("evaluatorAverage(helpfulness)", "min", 3.0, 2.0, false, true),
        ],
    );
    assert_eq!(
        completed.verdict.as_deref(),
        Some("FAILED"),
        "case {case:?}: the ended run reports the verdict its gates decided, got {completed:?}"
    );
}

/// The rule's content hash identifies its case criteria and gates: two runs judged by the same
/// rule report the same hash whatever hash their creating calls carried, and a run judged by a
/// rule with another gate reports a different one.
#[tokio::test]
async fn the_rule_content_hash_identifies_the_criteria_and_gates_the_run_was_judged_by() {
    let omni = Omni::new();
    let (experiment_id, _) = omni.experiment("rule-hash").await;
    let case = "two runs under one rule and a third under another";

    // The second run's creating call carries a hash of its own, which is "ignored on input".
    omni.reported_run(
        case,
        &experiment_id,
        "hash-a",
        vec![pass_rate_at_least(0.5)],
        &[Some(1.0)],
    )
    .await;
    PutExperimentRunResults::new(Arc::clone(&omni.engine))
        .handle(
            PutExperimentRunResultsInput {
                experiment_id: experiment_id.clone(),
                run_id: "hash-b".to_string(),
                client_token: None,
                run: Some(ReportedRunInfo {
                    rule: Some(ExperimentRule {
                        content_hash: Some(format!("sha256:{}", "0".repeat(64))),
                        ..rule(vec![pass_rate_at_least(0.5)])
                    }),
                    ..run_info(vec![pass_rate_at_least(0.5)], 1)
                }),
                results: vec![reported_case(0, Some(1.0))],
            },
            &omni.ctx(),
        )
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: expected the report to be accepted, got {error:?}"));
    omni.reported_run(
        case,
        &experiment_id,
        "hash-c",
        vec![pass_rate_at_least(0.9)],
        &[Some(1.0)],
    )
    .await;

    let hash = |run: &ExperimentRunDetails| {
        run.rule
            .as_ref()
            .and_then(|rule| rule.content_hash.clone())
            .unwrap_or_else(|| panic!("case {case:?}: expected a contentHash, got {run:?}"))
    };
    let a = hash(&omni.get(case, &experiment_id, "hash-a").await);
    let b = hash(&omni.get(case, &experiment_id, "hash-b").await);
    let c = hash(&omni.get(case, &experiment_id, "hash-c").await);
    assert_hash_form(case, Some(&a));
    assert_eq!(
        a, b,
        "case {case:?}: one rule is one hash, whatever hash the creating call carried"
    );
    assert_ne!(
        a, c,
        "case {case:?}: a rule with another bound is another hash, got {a:?} for both"
    );
}

/// The checks and the rule's hash reach the CLIENT: the same run read over the rpcv2Cbor wire
/// carries every check, each with its own metric and bound.
#[tokio::test]
async fn the_checks_and_the_rule_hash_survive_the_wire() {
    let omni = Omni::new();
    let (experiment_id, _) = omni.experiment("wire-checks").await;
    let case = "a completed run read over the wire";
    omni.reported_run(
        case,
        &experiment_id,
        "wire-run",
        vec![average_at_least(3.0)],
        &[Some(4.0), Some(3.0)],
    )
    .await;

    let (status, body) = omni
        .over_the_wire(
            "CompleteExperimentRun",
            COMPLETE_EXPERIMENT_RUN_INPUT_SCHEMA,
            &CompleteExperimentRunInput {
                experiment_id: experiment_id.clone(),
                run_id: "wire-run".to_string(),
            },
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the completion to be answered, got {status}"
    );
    let codec = CborCodec::default();
    let mut deserializer = codec.create_deserializer(&body);
    let output = CompleteExperimentRunOutput::deserialize(&mut deserializer)
        .unwrap_or_else(|error| panic!("case {case:?}: the response does not decode: {error:?}"));
    assert_checks(
        case,
        &output.run,
        &[
            expect("notScoredRate", "max", 0.05, 0.0, true, false),
            expect("evaluatorAverage(helpfulness)", "min", 3.0, 3.5, true, false),
        ],
    );
    assert_hash_form(
        case,
        output
            .run
            .rule
            .as_ref()
            .and_then(|rule| rule.content_hash.as_deref()),
    );
    assert_eq!(
        output.run.verdict_reason.as_deref(),
        Some("all checks passed"),
        "case {case:?}: the wire carries the explanation of the verdict, got {:?}",
        output.run.verdict_reason
    );
}
