// SPDX-License-Identifier: CC0-1.0

//! The shapes `launch_instances` reaches, as the upstream model declares them.
//!
//! Every shape the operation reaches except the collection of launched instances, which
//! this service answers with the `Origin` member the upstream model declares nowhere and
//! which is therefore declared in [`super::overlay`].
#![allow(unused_imports)]

use super::super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json");

#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#LaunchInstancesRequest")]
#[derive(Debug, Clone, Default)]
pub struct LaunchInstancesInput {
    pub auto_scaling_group_name: String,
    pub requested_capacity: i32,
    pub client_token: String,
    pub availability_zones: Option<Vec<String>>,
    pub availability_zone_ids: Option<Vec<String>>,
    pub subnet_ids: Option<Vec<String>>,
    pub retry_strategy: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#LaunchInstancesResult")]
#[derive(Debug, Clone, Default)]
pub struct LaunchInstancesOutput {
    pub auto_scaling_group_name: Option<String>,
    pub client_token: Option<String>,
    pub instances: Option<Vec<InstanceCollection>>,
    pub errors: Option<Vec<LaunchInstancesError2>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#LaunchInstancesError")]
#[derive(Debug, Clone, Default)]
pub struct LaunchInstancesError2 {
    pub instance_type: Option<String>,
    pub market_type: Option<String>,
    pub subnet_id: Option<String>,
    pub availability_zone: Option<String>,
    pub availability_zone_id: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#IdempotentCallInProgressFault")]
#[derive(Debug, Clone, Default)]
pub struct IdempotentCallInProgressFault {
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#IdempotentParameterMismatchError")]
#[derive(Debug, Clone, Default)]
pub struct IdempotentParameterMismatchError {
    pub message: Option<String>,
}
