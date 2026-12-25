// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `stop_experiment_run` operation.
//!
//! The run the operation answers with — `ExperimentRunDetails` — is reached by every run
//! operation, so it lives in `experiment_run_types`. Only this operation's own input and
//! output are declared here.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#StopExperimentRunInput")]
#[derive(Debug, Clone, Default)]
pub struct StopExperimentRunInput {
    pub experiment_id: String,
    pub run_id: String,
    pub detail: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#StopExperimentRunOutput")]
#[derive(Debug, Clone)]
pub struct StopExperimentRunOutput {
    pub run: ExperimentRunDetails,
}
