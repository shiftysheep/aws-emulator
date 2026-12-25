// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `put_experiment_run_results` operation.
//!
//! The shapes a run itself is made of — `ReportedRunInfo`, `ExperimentCaseResult` and
//! `CaseWriteResult` among them — are reached by the other run operations as well, so they
//! live in `experiment_run_types`. Only this operation's own input and output are declared
//! here.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#PutExperimentRunResultsInput")]
#[derive(Debug, Clone)]
pub struct PutExperimentRunResultsInput {
    pub experiment_id: String,
    pub run_id: String,
    pub client_token: Option<String>,
    pub run: Option<ReportedRunInfo>,
    pub results: Vec<ExperimentCaseResult>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#PutExperimentRunResultsOutput")]
#[derive(Debug, Clone, Default)]
pub struct PutExperimentRunResultsOutput {
    pub experiment_id: String,
    pub run_id: String,
    pub case_writes: Vec<CaseWriteResult>,
    pub run_created: bool,
}
