// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `update_experiment` operation.
//!
//! The experiment itself is `ExperimentDetails`, which `CreateExperiment` and
//! `GetExperiment` answer too, so it lives in `shared_types`; only this operation's own
//! input and output are declared here.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#UpdateExperimentInput")]
#[derive(Debug, Clone)]
pub struct UpdateExperimentInput {
    pub experiment_id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub experiment_config: Option<ExperimentConfig>,
    pub baseline_run_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#UpdateExperimentOutput")]
#[derive(Debug, Clone)]
pub struct UpdateExperimentOutput {
    pub experiment: ExperimentDetails,
}
