// SPDX-License-Identifier: CC0-1.0

//! The shapes `list_applications` reaches, as the upstream model declares them.
//!
//! Every shape the operation reaches except the `Application` item, which this service
//! answers with the `AssignmentConfig` member the upstream model declares nowhere and which
//! is therefore declared in [`super::overlay`].
#![allow(unused_imports)]

use super::super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json");

#[smithy_macros::smithy(shape = "com.amazonaws.ssoadmin#ListApplicationsRequest")]
#[derive(Debug, Clone, Default)]
pub struct ListApplicationsInput {
    pub instance_arn: String,
    pub max_results: Option<i32>,
    pub next_token: Option<String>,
    pub filter: Option<ListApplicationsFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ssoadmin#ListApplicationsFilter")]
#[derive(Debug, Clone, Default)]
pub struct ListApplicationsFilter {
    pub application_account: Option<String>,
    pub application_provider: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ssoadmin#ListApplicationsResponse")]
#[derive(Debug, Clone, Default)]
pub struct ListApplicationsOutput {
    pub applications: Option<Vec<Application>>,
    pub next_token: Option<String>,
}

