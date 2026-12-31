// SPDX-License-Identifier: CC0-1.0

//! `DescribeApplicationOutput`, declared from this crate's overlay model.
//!
//! AWS answers a reported application with the service's application VIEW — the projection an
//! enumeration serves for it, its `AssignmentConfig` structure included — as an `Application`
//! member beside the flat members the read reports, while the upstream model declares the
//! application only through those flat members. The model snapshot is kept exactly as the
//! refresh wrote it (see `smithy-model/LOCAL-ADDITIONS.md`), so this one shape is generated
//! from the small overlay model `smithy-model/local-additions.json`, which restates it with
//! that member against the snapshot's own member targets. Nothing about the wire is
//! hand-written: the shape is still declared by `#[smithy_macros::smithy]` from a model.
#![allow(unused_imports)]

use super::super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The application a `DescribeApplication` reports.
///
/// `application` is the view [`crate::state::ApplicationRecord::to_shape`] projects — the one
/// `ListApplications` serves for the same application — built from the SAME stored record the
/// flat members are read from, so the two views of one application cannot disagree.
#[smithy_macros::smithy(shape = "com.amazonaws.ssoadmin#DescribeApplicationResponse")]
#[derive(Debug, Clone, Default)]
pub struct DescribeApplicationOutput {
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
    pub application: Option<Application>,
}
