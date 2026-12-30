// SPDX-License-Identifier: CC0-1.0

//! The answer a read of a job's upgrade ANALYSIS carries, which names members the model SNAPSHOT
//! does not declare.
//!
//! The snapshot in `smithy-model/` is kept exactly as shipped, and the derive admits only
//! members the model it is given declares — so this shape is declared here instead, from the
//! small overlay model beside the snapshot (`local-additions.json`), which restates the
//! snapshot's own member list and adds the ones AWS answers with. Nothing about the wire is
//! hand-written: the member names, the shape ids and the traits all come from that file.
//!
//! | Shape | What the overlay adds |
//! |---|---|
//! | `GetJobUpgradeAnalysisResponse` | `createdOn`, `lastModifiedOn` — the analysis's own timestamps; `currentVersion` — the release the job is running while this assessment has not upgraded it; `resultPath` — where the analysis's results are written; and the four configuration blocks it runs under (`encryptionSettings`, `logConfiguration`, `runConfiguration`, `validationConfigurations`) |
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, for the reason stated there —
//! `types/mod.rs` carries `@generated`, so a model update would drop a hand-authored module's
//! `mod` line from it.
#![allow(unused_imports)]

// The shapes these ones' members target are the MODELLED ones, rendered from the snapshot
// beside the other generated types, reached by their absolute path rather than through
// `super` because this module is declared from `crate::service::types_local`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The ENCRYPTION an upgrade analysis's artefacts are written under, as a read of the analysis
/// answers it.
///
/// A structure of its own with no member of its own: the recorded read answers the block for
/// every analysis, and an analysis of a job on the automatic release channel is encrypted the
/// way the account's own defaults encrypt it rather than under settings of the analysis's,
/// which is what an empty block states.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#UpgradeAnalysisEncryptionSettings",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct UpgradeAnalysisEncryptionSettings {}

/// Where an upgrade analysis writes its LOGS, as a read of the analysis answers it; empty for
/// the same reason the encryption block is.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#UpgradeAnalysisLogConfiguration",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct UpgradeAnalysisLogConfiguration {}

/// What an upgrade analysis RUNS the job under while it observes it, as a read of the analysis
/// answers it; empty for the same reason the encryption block is.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#UpgradeAnalysisRunConfiguration",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct UpgradeAnalysisRunConfiguration {}

/// What an upgrade analysis VALIDATES the upgrade it proposes against, as a read of the analysis
/// answers it: the kind of data quality check it runs over the job's output.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#UpgradeAnalysisValidationConfigurations",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct UpgradeAnalysisValidationConfigurations {
    pub data_quality_check_type: Option<String>,
}

/// The OUTPUT of `GetJobUpgradeAnalysis`: the whole stored assessment, which carries eight
/// members the snapshot's response shape does not declare.
///
/// The recorded read answers the analysis's own timestamps, the release the job is running
/// while the assessment has not upgraded it, the location its results are written at and the
/// four configuration blocks it runs under, beside the identity and status members the snapshot
/// declares — so a client polling an assessment can read when it was created and last modified,
/// what it is upgrading FROM and what it is validating against.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#GetJobUpgradeAnalysisResponse",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct GetJobUpgradeAnalysisOutput {
    pub job_name: String,
    pub analysis_id: String,
    pub status: String,
    pub source_version: Option<String>,
    pub target_version: String,
    pub analysis_type: Option<String>,
    pub auto_upgrade_evaluation_summary: Option<String>,
    pub error_message: Option<String>,
    pub auto_upgrade_eligibility_summary: Option<String>,
    pub created_on: Option<::aws_smithy_types::DateTime>,
    pub last_modified_on: Option<::aws_smithy_types::DateTime>,
    pub current_version: Option<String>,
    pub result_path: Option<String>,
    pub encryption_settings: Option<UpgradeAnalysisEncryptionSettings>,
    pub log_configuration: Option<UpgradeAnalysisLogConfiguration>,
    pub run_configuration: Option<UpgradeAnalysisRunConfiguration>,
    pub validation_configurations: Option<UpgradeAnalysisValidationConfigurations>,
}
