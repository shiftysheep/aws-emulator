// SPDX-License-Identifier: CC0-1.0

//! The dataset/metric configuration an evaluation job carries, declared from the OVERLAY
//! model.
//!
//! The `@generated` marker is absent on purpose, and this file is HAND-WRITTEN at a generated
//! path: the published model snapshot beside it is kept EXACTLY as shipped, and the one member
//! whose published constraint is not the one the service enforces —
//! `EvaluationDatasetMetricConfig$taskType`, which the snapshot declares over a closed value set
//! while the service validates it for a MODEL evaluation alone — is declared from the small
//! overlay model `smithy-model/local-additions.json` instead (see
//! `smithy-model/LOCAL-ADDITIONS.md`). The overlay restates this structure against the
//! snapshot's own target shapes, so every other part of it — the member names, the required
//! markers, the metric-name list with its element's bounds, the nested dataset structure — is
//! captured exactly as the snapshot spells it, and only the task type's own constraints are the
//! service's. Nothing about the wire is hand-written: the member names, the shape ids and the
//! constraints all come from a model file.
//!
//! WHERE the value set is enforced is [`crate::state::evaluation_job_input`], beside the rest of
//! the input rules `CreateEvaluationJob` enforces itself.
//!
//! Each structure/union is declared exactly once across this service's `types/` modules, and
//! `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

/// The dataset, metrics and task type of one entry of an evaluation job's configuration,
/// declared from the overlay model — the structure whose task-type member the snapshot declares
/// over a value set the service does not enforce at the boundary (see the module docs).
#[smithy_macros::smithy(
    shape = "com.amazonaws.bedrock#EvaluationDatasetMetricConfig",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct EvaluationDatasetMetricConfig {
    pub task_type: String,
    pub dataset: EvaluationDataset,
    pub metric_names: Vec<String>,
}
