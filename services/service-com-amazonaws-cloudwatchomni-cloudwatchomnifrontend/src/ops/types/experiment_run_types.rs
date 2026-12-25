// SPDX-License-Identifier: CC0-1.0

//! The shapes an experiment RUN is made of.
//!
//! `ExperimentRunDetails` and everything it reaches is answered by `CompleteExperimentRun`,
//! `StopExperimentRun` and `GetExperimentRun`, and the definition a run is created from
//! (`ReportedRunInfo`) and the cases reported into it (`ExperimentCaseResult`) are read by
//! `PutExperimentRunResults` — so the family is declared once, here, beside the
//! `shared_types` the experiment itself lives in, rather than in any one operation's module.
//!
//! `RunMetric` carries HAND-WRITTEN schema and codec for the same reason
//! [`super::shared_types::TargetDefinition`] does: six of its seven members target
//! `smithy.api#Unit`, a prelude shape the model's `shapes` map does not carry, which the
//! vendored codegen cannot classify. What follows that union is exactly what the derive emits
//! for one — one `M_<MEMBER>` member schema per member in the model's member order, a `SCHEMA`
//! of type `Union` naming them in that order, the `<SHAPE>_SCHEMA` static and the
//! `SerializableStruct` / `DeserializableStruct` pair — with each valueless member written as
//! an empty structure ([`super::shared_types::TargetUnitValue`]).
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ExperimentRunDetails")]
#[derive(Debug, Clone)]
pub struct ExperimentRunDetails {
    pub experiment_id: String,
    pub run_id: String,
    pub source: String,
    pub status: String,
    pub status_reason: Option<String>,
    pub status_detail: Option<String>,
    pub producer: Option<ExperimentProducer>,
    pub producer_principal: String,
    pub target: TargetConfig,
    pub control: Option<ControlSource>,
    pub control_run_id: Option<String>,
    pub role: String,
    pub target_run_id: Option<String>,
    pub dataset: Option<ExperimentRunDataset>,
    pub evaluators: Option<Vec<ExperimentEvaluator>>,
    pub rule: Option<ExperimentRule>,
    pub metadata: Option<std::collections::HashMap<String, String>>,
    pub description: Option<String>,
    pub trace_stats: Option<RunTraceStats>,
    pub batch_evaluation: Option<BatchEvaluationProgress>,
    pub summary: Option<ExperimentCaseSummary>,
    pub metrics: Option<Vec<EvaluatorMetric>>,
    pub case_records_written: Option<i32>,
    pub verdict: Option<String>,
    pub verdict_reason_code: Option<String>,
    pub verdict_reason: Option<String>,
    pub checks: Option<Vec<VerdictCheck>>,
    pub created_at: ::aws_smithy_types::DateTime,
    pub started_at: Option<::aws_smithy_types::DateTime>,
    pub completed_at: Option<::aws_smithy_types::DateTime>,
    pub updated_at: ::aws_smithy_types::DateTime,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ReportedRunInfo")]
#[derive(Debug, Clone)]
pub struct ReportedRunInfo {
    pub producer: ExperimentProducer,
    pub rule: Option<ExperimentRule>,
    pub control: Option<ControlSource>,
    pub evaluators: Option<Vec<ExperimentEvaluator>>,
    pub target: Option<TargetConfig>,
    pub dataset: ExperimentRunDataset,
    pub metadata: Option<std::collections::HashMap<String, String>>,
    pub description: Option<String>,
    pub started_at: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ExperimentProducer")]
#[derive(Debug, Clone, Default)]
pub struct ExperimentProducer {
    pub kind: String,
    pub name: String,
    pub version: Option<String>,
    pub external_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ExperimentRunDataset")]
#[derive(Debug, Clone, Default)]
pub struct ExperimentRunDataset {
    pub source: String,
    pub id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub case_count: Option<i32>,
    pub content_hash: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ExperimentEvaluator")]
#[derive(Debug, Clone, Default)]
pub struct ExperimentEvaluator {
    pub evaluator_id: String,
    pub rating_scale: Option<String>,
    pub score_direction: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ExperimentRule")]
#[derive(Debug, Clone, Default)]
pub struct ExperimentRule {
    pub source: String,
    pub name: Option<String>,
    pub case_criteria: Option<Vec<CaseCriterion>>,
    pub gates: Vec<RunGate>,
    pub content_hash: Option<String>,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.cloudwatchomni#CaseCriterion")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum CaseCriterion {
    Evaluator(EvaluatorCriterion),
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#EvaluatorCriterion")]
#[derive(Debug, Clone)]
pub struct EvaluatorCriterion {
    pub evaluator_id: String,
    pub threshold: RuleThreshold,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.cloudwatchomni#RuleThreshold")]
#[allow(clippy::large_enum_variant)]
#[allow(non_camel_case_types)]
#[derive(Debug, Clone)]
pub enum RuleThreshold {
    minScore(f64),
    maxScore(f64),
    passLabels(Vec<String>),
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#RunGate")]
#[derive(Debug, Clone)]
pub struct RunGate {
    pub metric: RunMetric,
    pub bound: Option<GateBound>,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.cloudwatchomni#GateBound")]
#[allow(clippy::large_enum_variant)]
#[allow(non_camel_case_types)]
#[derive(Debug, Clone)]
pub enum GateBound {
    Min(f64),
    Max(f64),
    vsControl(ControlBound),
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ControlBound")]
#[derive(Debug, Clone, Default)]
pub struct ControlBound {
    pub min_delta: f64,
    pub mode: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#EvaluatorRef")]
#[derive(Debug, Clone, Default)]
pub struct EvaluatorRef {
    pub evaluator_id: String,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.cloudwatchomni#ControlSource")]
#[allow(clippy::large_enum_variant)]
#[allow(non_camel_case_types)]
#[derive(Debug, Clone)]
pub enum ControlSource {
    Target(TargetConfig),
    runId(String),
    latestPassed(LatestPassedFilter),
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#LatestPassedFilter")]
#[derive(Debug, Clone, Default)]
pub struct LatestPassedFilter {
    pub endpoint_arn: Option<String>,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.cloudwatchomni#TargetConfig")]
#[allow(clippy::large_enum_variant)]
#[allow(non_camel_case_types)]
#[derive(Debug, Clone)]
pub enum TargetConfig {
    agentCoreRuntime(AgentCoreRuntimeTarget),
    httpsEndpoint(HttpsEndpointTarget),
    Custom(CustomTarget),
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#AgentCoreRuntimeTarget")]
#[derive(Debug, Clone, Default)]
pub struct AgentCoreRuntimeTarget {
    pub endpoint_arn: String,
    pub request_template: Option<String>,
    pub version: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#HttpsEndpointTarget")]
#[derive(Debug, Clone, Default)]
pub struct HttpsEndpointTarget {
    pub url: Option<String>,
    pub version: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#CustomTarget")]
#[derive(Debug, Clone, Default)]
pub struct CustomTarget {
    pub version: Option<String>,
    pub endpoint: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ExperimentCaseResult")]
#[derive(Debug, Clone)]
pub struct ExperimentCaseResult {
    pub case_id: String,
    pub session_id: Option<String>,
    pub execution_status: String,
    pub status_reason: Option<String>,
    pub turns: Option<Vec<CaseTurn>>,
    pub evaluators: Option<Vec<CaseEvaluatorResult>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#CaseTurn")]
#[derive(Debug, Clone, Default)]
pub struct CaseTurn {
    pub trace_id: Option<String>,
    pub input: Option<String>,
    pub output: Option<String>,
    pub truncated: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#CaseEvaluatorResult")]
#[derive(Debug, Clone, Default)]
pub struct CaseEvaluatorResult {
    pub evaluator_id: String,
    pub score: Option<f64>,
    pub label: Option<String>,
    pub explanation: Option<String>,
    pub explanation_truncated: Option<bool>,
    pub error: Option<ScoringError>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ScoringError")]
#[derive(Debug, Clone, Default)]
pub struct ScoringError {
    pub code: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#CaseWriteResult")]
#[derive(Debug, Clone, Default)]
pub struct CaseWriteResult {
    pub case_id: String,
    pub status: String,
    pub status_reason: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ExperimentCaseSummary")]
#[derive(Debug, Clone, Default)]
pub struct ExperimentCaseSummary {
    pub cases_total: Option<i32>,
    pub cases_reported: Option<i32>,
    pub cases_done: Option<i32>,
    pub passed: Option<i32>,
    pub failed: Option<i32>,
    pub completed: Option<i32>,
    pub target_error: Option<i32>,
    pub timed_out: Option<i32>,
    pub not_scored: Option<i32>,
    pub not_run: Option<i32>,
    pub pass_rate: Option<f64>,
    pub not_scored_rate: Option<f64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#EvaluatorMetric")]
#[derive(Debug, Clone, Default)]
pub struct EvaluatorMetric {
    pub evaluator_id: String,
    pub average: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub label_counts: Option<std::collections::HashMap<String, i32>>,
    pub scored_count: Option<i32>,
    pub passed_count: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#VerdictCheck")]
#[derive(Debug, Clone)]
pub struct VerdictCheck {
    pub metric: RunMetric,
    pub bound: Option<GateBound>,
    pub observed: Option<f64>,
    pub control_observed: Option<f64>,
    pub delta: Option<f64>,
    pub passed: bool,
    pub decisive: bool,
    pub observed_by_evaluator: Option<Vec<EvaluatorCount>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#EvaluatorCount")]
#[derive(Debug, Clone, Default)]
pub struct EvaluatorCount {
    pub evaluator_id: String,
    pub count: i32,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#BatchEvaluationProgress")]
#[derive(Debug, Clone, Default)]
pub struct BatchEvaluationProgress {
    pub batch_evaluation_arn: Option<String>,
    pub total_sessions: Option<i32>,
    pub sessions_completed: Option<i32>,
    pub sessions_in_progress: Option<i32>,
    pub sessions_failed: Option<i32>,
    pub sessions_ignored: Option<i32>,
}

// ---------------------------------------------------------------------------
// `RunMetric`, the union the derive cannot type
// ---------------------------------------------------------------------------

/// `RunMetric` — "What a gate measures", the metric one of a rule's gates is checked on.
///
/// HAND-WRITTEN schema and codec: every member but `evaluatorAverage` targets
/// `smithy.api#Unit`, a prelude shape the model's `shapes` map does not carry, so
/// `#[smithy_macros::smithy(union_for = ..)]` fails on this union. See this module's own doc
/// for what the derive would have emitted; the valueless members are written as the empty
/// structure [`TargetUnitValue`] is.
#[allow(clippy::large_enum_variant)]
#[allow(non_camel_case_types)]
#[derive(Debug, Clone)]
pub enum RunMetric {
    /// The share of the run's cases that passed.
    passRate(TargetUnitValue),
    /// The share of the run's cases that could not be scored.
    notScoredRate(TargetUnitValue),
    /// The average score of one evaluator across the run's scored cases.
    evaluatorAverage(EvaluatorRef),
    /// How many cases the control passed and this run did not.
    regressedCases(TargetUnitValue),
    /// How many cases the control failed and this run passed.
    fixedCases(TargetUnitValue),
    /// Whether any evaluator scored a case worse than the control did.
    regressedScores(TargetUnitValue),
    /// The share of cases this run and its control do not share.
    unpairedCaseRate(TargetUnitValue),
}

#[allow(non_upper_case_globals)]
impl RunMetric {
    pub const M_PASS_RATE: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_member(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.cloudwatchomni#RunMetric$passRate",
            "com.amazonaws.cloudwatchomni",
            "passRate",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        "passRate",
        0,
    );

    pub const M_NOT_SCORED_RATE: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.cloudwatchomni#RunMetric$notScoredRate",
                "com.amazonaws.cloudwatchomni",
                "notScoredRate",
            ),
            ::aws_smithy_schema::ShapeType::Structure,
            "notScoredRate",
            1,
        );

    pub const M_EVALUATOR_AVERAGE: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.cloudwatchomni#RunMetric$evaluatorAverage",
                "com.amazonaws.cloudwatchomni",
                "evaluatorAverage",
            ),
            ::aws_smithy_schema::ShapeType::Structure,
            "evaluatorAverage",
            2,
        );

    pub const M_REGRESSED_CASES: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.cloudwatchomni#RunMetric$regressedCases",
                "com.amazonaws.cloudwatchomni",
                "regressedCases",
            ),
            ::aws_smithy_schema::ShapeType::Structure,
            "regressedCases",
            3,
        );

    pub const M_FIXED_CASES: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_member(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.cloudwatchomni#RunMetric$fixedCases",
            "com.amazonaws.cloudwatchomni",
            "fixedCases",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        "fixedCases",
        4,
    );

    pub const M_REGRESSED_SCORES: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.cloudwatchomni#RunMetric$regressedScores",
                "com.amazonaws.cloudwatchomni",
                "regressedScores",
            ),
            ::aws_smithy_schema::ShapeType::Structure,
            "regressedScores",
            5,
        );

    pub const M_UNPAIRED_CASE_RATE: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.cloudwatchomni#RunMetric$unpairedCaseRate",
                "com.amazonaws.cloudwatchomni",
                "unpairedCaseRate",
            ),
            ::aws_smithy_schema::ShapeType::Structure,
            "unpairedCaseRate",
            6,
        );

    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.cloudwatchomni#RunMetric",
            "com.amazonaws.cloudwatchomni",
            "RunMetric",
        ),
        ::aws_smithy_schema::ShapeType::Union,
        &[
            &Self::M_PASS_RATE,
            &Self::M_NOT_SCORED_RATE,
            &Self::M_EVALUATOR_AVERAGE,
            &Self::M_REGRESSED_CASES,
            &Self::M_FIXED_CASES,
            &Self::M_REGRESSED_SCORES,
            &Self::M_UNPAIRED_CASE_RATE,
        ],
    );
}

pub static RUN_METRIC_SCHEMA: &::aws_smithy_schema::Schema = &RunMetric::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for RunMetric {
    fn serialize_members(
        &self,
        s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        match self {
            Self::passRate(value) => s.write_struct(&Self::M_PASS_RATE, value)?,
            Self::notScoredRate(value) => s.write_struct(&Self::M_NOT_SCORED_RATE, value)?,
            Self::evaluatorAverage(value) => s.write_struct(&Self::M_EVALUATOR_AVERAGE, value)?,
            Self::regressedCases(value) => s.write_struct(&Self::M_REGRESSED_CASES, value)?,
            Self::fixedCases(value) => s.write_struct(&Self::M_FIXED_CASES, value)?,
            Self::regressedScores(value) => s.write_struct(&Self::M_REGRESSED_SCORES, value)?,
            Self::unpairedCaseRate(value) => s.write_struct(&Self::M_UNPAIRED_CASE_RATE, value)?,
        }
        Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct for RunMetric {
    fn deserialize(
        d: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        let mut out: Option<Self> = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            // A union carries EXACTLY one member, so a second member on the wire is
            // ambiguous and is refused here rather than silently overwritten — the same
            // arity rule the derive enforces for every other union.
            let read = match member.member_index() {
                Some(0) => Some(Self::passRate(unit_member(d)?)),
                Some(1) => Some(Self::notScoredRate(unit_member(d)?)),
                Some(2) => Some(Self::evaluatorAverage(
                    <EvaluatorRef as ::aws_smithy_schema_server::DeserializableStruct>::deserialize(d)?,
                )),
                Some(3) => Some(Self::regressedCases(unit_member(d)?)),
                Some(4) => Some(Self::fixedCases(unit_member(d)?)),
                Some(5) => Some(Self::regressedScores(unit_member(d)?)),
                Some(6) => Some(Self::unpairedCaseRate(unit_member(d)?)),
                _ => None,
            };
            if let Some(read) = read {
                if out.is_some() {
                    return ::std::result::Result::Err(
                        ::aws_smithy_schema::serde::SerdeError::custom(
                            "union 'RunMetric' had more than one member set".to_string(),
                        ),
                    );
                }
                out = Some(read);
            }
            Ok(())
        })?;
        out.ok_or_else(|| {
            ::aws_smithy_schema::serde::SerdeError::custom(
                "union 'RunMetric' had no member set".to_string(),
            )
        })
    }
}

/// One `smithy.api#Unit` member of [`RunMetric`], read off the wire as the empty structure it
/// is written as.
fn unit_member(
    d: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
) -> ::std::result::Result<TargetUnitValue, ::aws_smithy_schema::serde::SerdeError> {
    <TargetUnitValue as ::aws_smithy_schema_server::DeserializableStruct>::deserialize(d)
}
