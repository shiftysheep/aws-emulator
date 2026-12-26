// SPDX-License-Identifier: CC0-1.0

//! The shapes `get_predictive_scaling_forecast` reaches, as the upstream model declares
//! them.
//!
//! Every shape the operation reaches except its output, which this service answers without
//! the `UpdateTime` member while no forecast has been computed for the policy and which is
//! therefore declared in [`super::overlay`].
#![allow(unused_imports)]

use super::super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json");

#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#GetPredictiveScalingForecastType")]
#[derive(Debug, Clone)]
pub struct GetPredictiveScalingForecastInput {
    pub auto_scaling_group_name: String,
    pub policy_name: String,
    pub start_time: ::aws_smithy_types::DateTime,
    pub end_time: ::aws_smithy_types::DateTime,
}

#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#LoadForecast")]
#[derive(Debug, Clone, Default)]
pub struct LoadForecast {
    pub timestamps: Vec<::aws_smithy_types::DateTime>,
    pub values: Vec<f64>,
    pub metric_specification: PredictiveScalingMetricSpecification,
}

#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#CapacityForecast")]
#[derive(Debug, Clone, Default)]
pub struct CapacityForecast {
    pub timestamps: Vec<::aws_smithy_types::DateTime>,
    pub values: Vec<f64>,
}
