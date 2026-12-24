// SPDX-License-Identifier: CC0-1.0

//! The one structure a job worker reports a failure with, and the failure types it admits.
//!
//! The `@generated` marker is absent on purpose, and this file is HAND-WRITTEN at a
//! generated path: the published model snapshot beside it is kept EXACTLY as shipped, and
//! the one shape whose admitted value set is not the published one —
//! `FailureType`, which the snapshot declares with six failure types where the service
//! admits eleven — is declared from the small overlay model
//! `smithy-model/local-additions.json` instead (see `smithy-model/LOCAL-ADDITIONS.md`).
//! The overlay restates `FailureDetails` against the snapshot's own member names and
//! target shapes, so every other part of it — the two required members, the optional
//! external id, and the length bound on each of the two strings — is captured exactly as
//! the snapshot spells it, and only the failure-type set is the service's. Nothing about
//! the wire is hand-written: the member names, the shape ids and the constraints all come
//! from a model file.
//!
//! The structure is declared ONCE for the whole service, so the failure types the
//! custom-action worker plane (`PutJobFailureResult`) admits and the ones the partner
//! plane (`PutThirdPartyJobFailureResult`) admits can never be two different sets.
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-codepipeline-codepipeline-20150709.json");

/// What a worker reports about work that failed, declared from the overlay model — the
/// structure whose `type` member targets the enum the snapshot declares short (see the
/// module docs).
#[smithy_macros::smithy(
    shape = "com.amazonaws.codepipeline#FailureDetails",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct FailureDetails {
    pub r#type: String,
    pub message: String,
    pub external_execution_id: Option<String>,
}

/// The values the overlay's `FailureType` enum declares, in the form every generated enum
/// value list takes — the catalogue a reported failure type is admitted from.
///
/// Written out here because the shape is declared in the overlay rather than in the
/// snapshot, whose own catalogue
/// ([`FAILURE_TYPE_VALUES`](super::shared_types::FAILURE_TYPE_VALUES)) is short of the five
/// types the service admits beyond it; `tests/all/enum_value_set_order.rs` checks this list
/// against the overlay file itself. The order is the generated catalogue's (sorted), and is
/// not the order a refusal STATES the set in — that order belongs to the front door
/// (`crate::service::enum_value_sets`), not to the model.
pub const ADMITTED_FAILURE_TYPES: &[&str] = &[
    "CancelFailed",
    "CancelIgnored",
    "CancelInternalError",
    "ConfigurationError",
    "InternalError",
    "JobFailed",
    "PermissionError",
    "ReplicationFailed",
    "RevisionOutOfSync",
    "RevisionUnavailable",
    "SystemUnavailable",
];
