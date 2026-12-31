// SPDX-License-Identifier: CC0-1.0

//! `PortalOptions`, declared from this crate's overlay model.
//!
//! Every read that reports an application — each `ListApplications` entry, the
//! `DescribeApplication` response and the application envelope on it — carries the access
//! portal options as a `Visibility` enum AND a `Visible` boolean, while the upstream model
//! declares the enum alone. The model snapshot is kept exactly as the refresh wrote it (see
//! `smithy-model/LOCAL-ADDITIONS.md`), so this one shape is generated from the small overlay
//! model `smithy-model/local-additions.json`, which restates it with that member against the
//! snapshot's own member targets. Nothing about the wire is hand-written: the shape is still
//! declared by `#[smithy_macros::smithy]` from a model.
#![allow(unused_imports)]

use super::super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The options for the access portal associated with an application.
///
/// `visible` is the boolean form of the visibility `visibility` carries, which is why
/// [`crate::state::portal_options_record`] is the one place either is decided: the two
/// members are one stored value, so they cannot disagree about whether the application is
/// visible in the access portal.
#[smithy_macros::smithy(shape = "com.amazonaws.ssoadmin#PortalOptions")]
#[derive(Debug, Clone, Default)]
pub struct PortalOptions {
    pub sign_in_options: Option<SignInOptions>,
    pub visibility: String,
    pub visible: Option<bool>,
}
