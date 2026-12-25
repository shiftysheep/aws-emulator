// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `describe_cluster_versions` operation.
//!
//! The `@generated` marker is absent on purpose, and this file is HAND-WRITTEN at a
//! generated path: the published model snapshot beside it is kept EXACTLY as shipped, and
//! the one member whose published constraint is not the one the service enforces —
//! `DescribeClusterVersionsRequest$maxResults`, whose target shape carries a `@range` whose
//! minimum is one where the recorded service also accepts zero, reading it as "no page
//! limit" and answering the whole calendar — is declared from the small overlay model
//! `smithy-model/local-additions.json` instead (see `smithy-model/LOCAL-ADDITIONS.md`).
//! The overlay restates that structure against the snapshot's own members and query
//! bindings, so the request is read exactly as the snapshot binds it, and only the page
//! size's range is dropped: the range this listing IS held to, and the sentence it refuses
//! one outside it with, are the operation's own
//! (`crate::service::parameter_contract::page_size_contract`), which answers such a request
//! before dispatch. Nothing about the wire is hand-written: the member names, the shape
//! ids, the query bindings and the remaining constraints all come from a model file.
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-eks-awswesleyfrontend.json");

/// The published cluster-version calendar's input, declared from the overlay model — one of
/// the two shapes of this service whose page-size range is not the published one (see the
/// module docs).
#[smithy_macros::smithy(
    shape = "com.amazonaws.eks#DescribeClusterVersionsRequest",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct DescribeClusterVersionsInput {
    pub cluster_type: Option<String>,
    pub max_results: Option<i32>,
    pub next_token: Option<String>,
    pub default_only: Option<bool>,
    pub include_all: Option<bool>,
    pub cluster_versions: Option<Vec<String>>,
    pub status: Option<String>,
    pub version_status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#DescribeClusterVersionsResponse")]
#[derive(Debug, Clone, Default)]
pub struct DescribeClusterVersionsOutput {
    pub next_token: Option<String>,
    pub cluster_versions: Option<Vec<ClusterVersionInformation>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#ClusterVersionInformation")]
#[derive(Debug, Clone, Default)]
pub struct ClusterVersionInformation {
    pub cluster_version: Option<String>,
    pub cluster_type: Option<String>,
    pub default_platform_version: Option<String>,
    pub default_version: bool,
    pub release_date: Option<::aws_smithy_types::DateTime>,
    pub end_of_standard_support_date: Option<::aws_smithy_types::DateTime>,
    pub end_of_extended_support_date: Option<::aws_smithy_types::DateTime>,
    pub status: Option<String>,
    pub version_status: Option<String>,
    pub kubernetes_patch_version: Option<String>,
    pub control_plane_scaling_tiers: Option<Vec<ControlPlaneScalingTierInfo>>,
    pub control_plane_component_config: Option<ControlPlaneConfigInfo>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#ControlPlaneScalingTierInfo")]
#[derive(Debug, Clone, Default)]
pub struct ControlPlaneScalingTierInfo {
    pub tier_name: Option<String>,
    pub api_request_concurrency: Option<i32>,
    pub pod_scheduling_rate_per_second: Option<i32>,
    pub cluster_database_size_gb: Option<i32>,
    pub control_plane_component_config_overrides: Option<ControlPlaneConfigInfo>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#ControlPlaneConfigInfo")]
#[derive(Debug, Clone, Default)]
pub struct ControlPlaneConfigInfo {
    pub kube_api_server_config: Option<KubeApiServerVersionConfig>,
    pub kube_scheduler_config: Option<KubeSchedulerVersionConfig>,
    pub kube_controller_manager_config: Option<KubeControllerManagerVersionConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#KubeApiServerVersionConfig")]
#[derive(Debug, Clone, Default)]
pub struct KubeApiServerVersionConfig {
    pub event_ttl: Option<DurationParameterConfig>,
    pub service_node_port_range: Option<PortRangeParameterConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#DurationParameterConfig")]
#[derive(Debug, Clone, Default)]
pub struct DurationParameterConfig {
    pub default_value: Option<String>,
    pub constraints: Option<DurationConstraints>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#DurationConstraints")]
#[derive(Debug, Clone, Default)]
pub struct DurationConstraints {
    pub min: Option<String>,
    pub max: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#PortRangeParameterConfig")]
#[derive(Debug, Clone, Default)]
pub struct PortRangeParameterConfig {
    pub default_value: Option<ServiceNodePortRange>,
    pub constraints: Option<PortRangeConstraints>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#PortRangeConstraints")]
#[derive(Debug, Clone, Default)]
pub struct PortRangeConstraints {
    pub min_port: Option<IntegerRangeConstraint>,
    pub max_port: Option<IntegerRangeConstraint>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#IntegerRangeConstraint")]
#[derive(Debug, Clone, Default)]
pub struct IntegerRangeConstraint {
    pub min: Option<i32>,
    pub max: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#KubeSchedulerVersionConfig")]
#[derive(Debug, Clone, Default)]
pub struct KubeSchedulerVersionConfig {
    pub node_resources_fit: Option<NodeResourcesFitVersionConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#NodeResourcesFitVersionConfig")]
#[derive(Debug, Clone, Default)]
pub struct NodeResourcesFitVersionConfig {
    pub scoring_strategy: Option<ScoringStrategyConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#ScoringStrategyConfig")]
#[derive(Debug, Clone, Default)]
pub struct ScoringStrategyConfig {
    pub default_value: Option<ScoringStrategy>,
    pub constraints: Option<ScoringStrategyConstraints>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#ScoringStrategyConstraints")]
#[derive(Debug, Clone, Default)]
pub struct ScoringStrategyConstraints {
    pub scoring_strategy: Option<AllowedValuesConstraint>,
    pub resources: Option<ResourceConstraints>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#AllowedValuesConstraint")]
#[derive(Debug, Clone, Default)]
pub struct AllowedValuesConstraint {
    pub allowed_values: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#ResourceConstraints")]
#[derive(Debug, Clone, Default)]
pub struct ResourceConstraints {
    pub name: Option<AllowedValuesConstraint>,
    pub weight: Option<IntegerRangeConstraint>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#KubeControllerManagerVersionConfig")]
#[derive(Debug, Clone, Default)]
pub struct KubeControllerManagerVersionConfig {
    pub pod_gc_controller_config: Option<PodGcControllerVersionConfig>,
    pub horizontal_pod_autoscaler_controller_config: Option<HorizontalPodAutoscalerControllerVersionConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#PodGcControllerVersionConfig")]
#[derive(Debug, Clone, Default)]
pub struct PodGcControllerVersionConfig {
    pub terminated_pod_gc_threshold: Option<IntegerParameterConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#IntegerParameterConfig")]
#[derive(Debug, Clone, Default)]
pub struct IntegerParameterConfig {
    pub default_value: Option<i32>,
    pub constraints: Option<IntegerConstraints>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#IntegerConstraints")]
#[derive(Debug, Clone, Default)]
pub struct IntegerConstraints {
    pub min: Option<i32>,
    pub max: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#HorizontalPodAutoscalerControllerVersionConfig")]
#[derive(Debug, Clone, Default)]
pub struct HorizontalPodAutoscalerControllerVersionConfig {
    pub horizontal_pod_autoscaler_sync_period: Option<DurationParameterConfig>,
}

