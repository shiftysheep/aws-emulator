// SPDX-License-Identifier: CC0-1.0

//! The `@pattern` this model DECLARES for a string member, applied to the request.
//!
//! # The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit
//! is refused with HTTP 400 before any state this service holds is read or written, in the
//! constraint envelope naming the member and quoting the expression. That holds for every
//! operation that carries such a member, on the read path exactly as on the write path —
//! nothing has to be stored under the name for the check to run.
//!
//! # Why the boundary does not apply it here
//!
//! The framework's constraint walk compiles each expression with the `regex` crate and
//! treats one it cannot compile as SATISFIED (`pattern_matches` in
//! `vendor/smithy-schema-server/src/constraints.rs`, read-only from here). Every string
//! shape of this model declares the printable range of XML, whose planes above the Basic
//! Multilingual Plane are written as a UTF-16 surrogate-PAIR range, and a lone surrogate
//! escape is no scalar value: that engine rejects the expression, so the requirement the
//! model states reaches no request at all and a value Amazon EMR refuses as invalid input
//! travels into a handler instead, where it is answered — or stored — as if it were a name
//! like any other.
//!
//! Nothing about the model is written down here. WHICH members carry such an expression is
//! read off the operation's own input schema and the CHECK is the model's own expression
//! text, both by [`::service_common::unapplied_patterns`] — this tree's one home for that
//! gap, shared with every other emulated service whose boundary declares an expression it
//! cannot compile, so the check, its step budget and its readings of a model's spelling
//! cannot drift per crate. The positions it reaches are the ones an input SCHEMA can name:
//! a top-level member's own value and the elements of a collection member. A member of a
//! structure the body NESTS is out of that walk's reach and keeps the boundary's own
//! treatment.
//!
//! The clauses are stated in this service's own envelope by
//! [`crate::service::EmulatedService`] — Amazon EMR's modelled client-input error for a
//! value its own input shape carries, the generic validator's otherwise — with the
//! expression quoted the way AWS quotes one: the body inside the `^`/`$` pair a whole-value
//! expression wraps it in, and no anchors
//! ([`::service_common::validation::unanchored`]). The CHECK still ran the model's
//! expression exactly as written; only the rendering drops them.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::service_common::unapplied_patterns::{unapplied_violations_under, NestedBodyShapes};
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{envelope_over, stated_clauses};
use ::smithy_server_runtime::{Refusal, ServerHttpProtocol, Violation};

/// Dispatch [`unapplied_violations`] on the routing key, one line per modelled operation.
///
/// The arm's key is the operation type's own name, because this service's one protocol
/// (`smithy_query(query="service_info")`: awsJson1_1) resolves its routing key to the
/// operation shape name, which is also the name of the generated operation type — the same
/// dispatch [`crate::service::request_layer`] makes for the same reason.
macro_rules! unapplied_by_key {
    ($key:expr, $protocol:expr, $req:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        match $key {
            $(
                stringify!($operation) => {
                    unapplied_violations_under::<crate::ops::$module::$operation<Eng>>(
                        $protocol,
                        $req,
                        nested_body_shapes($key),
                    )
                }
            )+
            _ => ::std::vec::Vec::new(),
        }
    };
}

/// Every `@pattern` violation of `req` the boundary validator will not find for the
/// operation `key` names, because it could not compile the expression.
///
/// Empty for a request that breaks none, for an operation whose input declares no such
/// expression, and for a body that could not be read into the modelled input at all — the
/// refusals the framework's own layers already state. A key naming no modelled operation is
/// likewise left to the router's own routing failure.
pub fn refused_values<Eng: Send + Sync + 'static>(
    key: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    unapplied_by_key!(
        key,
        protocol,
        req,
        add_instance_fleet::AddInstanceFleet,
        add_instance_groups::AddInstanceGroups,
        add_job_flow_steps::AddJobFlowSteps,
        add_tags::AddTags,
        cancel_steps::CancelSteps,
        create_persistent_app_ui::CreatePersistentAppUI,
        create_security_configuration::CreateSecurityConfiguration,
        create_studio::CreateStudio,
        create_studio_session_mapping::CreateStudioSessionMapping,
        delete_security_configuration::DeleteSecurityConfiguration,
        delete_studio::DeleteStudio,
        delete_studio_session_mapping::DeleteStudioSessionMapping,
        describe_cluster::DescribeCluster,
        describe_job_flows::DescribeJobFlows,
        describe_notebook_execution::DescribeNotebookExecution,
        describe_persistent_app_ui::DescribePersistentAppUI,
        describe_release_label::DescribeReleaseLabel,
        describe_security_configuration::DescribeSecurityConfiguration,
        describe_step::DescribeStep,
        describe_studio::DescribeStudio,
        get_auto_termination_policy::GetAutoTerminationPolicy,
        get_block_public_access_configuration::GetBlockPublicAccessConfiguration,
        get_cluster_session_credentials::GetClusterSessionCredentials,
        get_managed_scaling_policy::GetManagedScalingPolicy,
        get_on_cluster_app_ui_presigned_url::GetOnClusterAppUIPresignedURL,
        get_persistent_app_ui_presigned_url::GetPersistentAppUIPresignedURL,
        get_session::GetSession,
        get_session_endpoint::GetSessionEndpoint,
        get_studio_session_mapping::GetStudioSessionMapping,
        list_bootstrap_actions::ListBootstrapActions,
        list_clusters::ListClusters,
        list_instance_fleets::ListInstanceFleets,
        list_instance_groups::ListInstanceGroups,
        list_instances::ListInstances,
        list_notebook_executions::ListNotebookExecutions,
        list_release_labels::ListReleaseLabels,
        list_security_configurations::ListSecurityConfigurations,
        list_sessions::ListSessions,
        list_steps::ListSteps,
        list_studio_session_mappings::ListStudioSessionMappings,
        list_studios::ListStudios,
        list_supported_instance_types::ListSupportedInstanceTypes,
        modify_cluster::ModifyCluster,
        modify_instance_fleet::ModifyInstanceFleet,
        modify_instance_groups::ModifyInstanceGroups,
        put_auto_scaling_policy::PutAutoScalingPolicy,
        put_auto_termination_policy::PutAutoTerminationPolicy,
        put_block_public_access_configuration::PutBlockPublicAccessConfiguration,
        put_managed_scaling_policy::PutManagedScalingPolicy,
        remove_auto_scaling_policy::RemoveAutoScalingPolicy,
        remove_auto_termination_policy::RemoveAutoTerminationPolicy,
        remove_managed_scaling_policy::RemoveManagedScalingPolicy,
        remove_tags::RemoveTags,
        run_job_flow::RunJobFlow,
        set_keep_job_flow_alive_when_no_steps::SetKeepJobFlowAliveWhenNoSteps,
        set_termination_protection::SetTerminationProtection,
        set_unhealthy_node_replacement::SetUnhealthyNodeReplacement,
        set_visible_to_all_users::SetVisibleToAllUsers,
        start_notebook_execution::StartNotebookExecution,
        start_session::StartSession,
        stop_notebook_execution::StopNotebookExecution,
        terminate_job_flows::TerminateJobFlows,
        terminate_session::TerminateSession,
        update_studio::UpdateStudio,
        update_studio_session_mapping::UpdateStudioSessionMapping,
    )
}

/// The structures a request body of this service carries BELOW the input's own members,
/// keyed by the operation whose input nests them.
///
/// A member schema carries its member's name and type rather than its target shape's
/// members, so the positions INSIDE a structure a body nests are out of reach of a walk over
/// the input schema alone and the shapes themselves are named here
/// ([`NestedBodyShapes`]); the member names and the expressions are the model's, exactly as
/// they are for a top-level member.
///
/// Source: `smithy_query(query="shape", shape="InstanceGroupConfig,
/// InstanceGroupModifyConfig")` — the element of the list an instance-group ADDITION carries
/// and the element of the list an instance-group MODIFICATION carries each declare string
/// members against `XmlStringMaxLen256`, whose expression the boundary cannot compile, and a
/// call naming a value outside it — the bid price of a group being added, the id of a group
/// being changed — is recorded refused in the counted envelope at the position the validating
/// walk reports (`instanceGroups.<n>.member.<member>`) rather than served, or answered for a
/// cluster or a group the service resolves none of. Every other operation's input is reached
/// by the walk over its own schema.
fn nested_body_shapes(key: &str) -> NestedBodyShapes {
    match key {
        "AddInstanceGroups" => INSTANCE_GROUP_ADDITIONS,
        "ModifyInstanceGroups" => INSTANCE_GROUP_MODIFICATIONS,
        _ => &[],
    }
}

/// The structure an instance-group addition names each group it adds by, and the structure a
/// modification names each group it changes by, at the member path the request carries the
/// list of them on.
const INSTANCE_GROUP_ADDITIONS: NestedBodyShapes =
    &[("InstanceGroups", &crate::ops::types::InstanceGroupConfig::SCHEMA)];
const INSTANCE_GROUP_MODIFICATIONS: NestedBodyShapes =
    &[("InstanceGroups", &crate::ops::types::InstanceGroupModifyConfig::SCHEMA)];

/// The sentence a refusal of `violations` states: the framework's counted envelope over the
/// framework's own clauses, with each `@pattern` requirement quoting the expression the way
/// AWS quotes one — without the `^`/`$` pair a whole-value expression wraps it in.
///
/// `None` when there is nothing to state, which is the framework's own answer for an empty
/// refusal.
#[must_use]
pub fn validation_envelope(violations: &[Violation]) -> Option<String> {
    let refusal = Refusal::Invalid(violations.to_vec());
    envelope_over(&stated_clauses(&refusal, unanchored, |_| false))
}
