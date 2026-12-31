// SPDX-License-Identifier: CC0-1.0

//! The `Application` item, declared from this crate's overlay model.
//!
//! AWS reports an application with its ASSIGNMENT configuration — whether a principal needs a
//! direct assignment to reach it, the same value `GetApplicationAssignmentConfiguration`
//! reports — as an `AssignmentConfig` structure on the item, while the upstream model declares
//! the item without it. The model snapshot is kept exactly as the refresh wrote it (see
//! `smithy-model/LOCAL-ADDITIONS.md`), so this one shape is generated from the small overlay
//! model `smithy-model/local-additions.json`, which restates it with that member against the
//! snapshot's own member targets. Nothing about the wire is hand-written: the shape is still
//! declared by `#[smithy_macros::smithy]` from a model.
#![allow(unused_imports)]

use super::super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// One application, as every read that reports one projects it
/// ([`crate::state::ApplicationRecord::to_shape`]): the item `ListApplications` enumerates
/// and the envelope `DescribeApplication` repeats beside its flat members.
#[smithy_macros::smithy(shape = "com.amazonaws.ssoadmin#Application")]
#[derive(Debug, Clone, Default)]
pub struct Application {
    pub application_arn: Option<String>,
    pub application_provider_arn: Option<String>,
    pub name: Option<String>,
    pub application_account: Option<String>,
    pub instance_arn: Option<String>,
    pub identity_store_arn: Option<String>,
    pub status: Option<String>,
    pub portal_options: Option<PortalOptions>,
    pub description: Option<String>,
    pub created_date: Option<::aws_smithy_types::DateTime>,
    pub created_from: Option<String>,
    pub assignment_config: Option<AssignmentConfig>,
}

/// The assignment configuration a reported application carries: whether a principal needs a
/// direct assignment to this application to reach it.
#[smithy_macros::smithy(shape = "com.amazonaws.ssoadmin#AssignmentConfig")]
#[derive(Debug, Clone, Default)]
pub struct AssignmentConfig {
    pub assignment_required: Option<bool>,
}
