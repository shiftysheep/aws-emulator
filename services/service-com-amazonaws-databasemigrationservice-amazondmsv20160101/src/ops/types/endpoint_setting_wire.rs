// SPDX-License-Identifier: CC0-1.0

//! The `EndpointSetting` object `DescribeEndpointSettings` reports one of per setting an
//! engine publishes, as AWS carries it on the wire.
//!
//! Every setting AWS reports carries, beside its name and type, which object of DMS
//! Serverless the setting may be configured on (`ServerlessObject`): a client that groups the
//! settings of an engine to build a serverless configuration reads that placement from the
//! answer rather than guessing it. The published model snapshot in this crate's
//! `smithy-model/` declares the shape without that member, so the shape is declared HERE
//! rather than beside the types only the report reaches — generated, like every modelled
//! shape in this crate, from the small overlay model `smithy-model/local-additions.json`,
//! which restates the shape with the member AWS answers with and with every other member
//! against the snapshot's own targets (see `smithy-model/LOCAL-ADDITIONS.md`). Nothing about
//! the wire is hand-written: the member names, the shape ids and the targets all come from
//! that file.
//!
//! What the members CARRY is not decided here: it is the catalog each engine's settings are
//! read from ([`crate::state::endpoint_setting_catalog`]), reported by the one projection
//! every reading of that catalog goes through
//! ([`crate::state::EndpointSettingRecord::to_shape`]).
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// One setting an endpoint of a given engine can carry: its name and modelled type, the value
/// set it is constrained to, whether its value is sensitive, which DMS Serverless object it is
/// configured on, and the bounds of an integer setting.
#[smithy_macros::smithy(shape = "com.amazonaws.databasemigrationservice#EndpointSetting")]
#[derive(Debug, Clone, Default)]
pub struct EndpointSetting {
    pub name: Option<String>,
    pub r#type: Option<String>,
    pub enum_values: Option<Vec<String>>,
    pub sensitive: Option<bool>,
    pub units: Option<String>,
    pub serverless_object: Option<String>,
    pub applicability: Option<String>,
    pub int_value_min: Option<i32>,
    pub int_value_max: Option<i32>,
    pub default_value: Option<String>,
}
