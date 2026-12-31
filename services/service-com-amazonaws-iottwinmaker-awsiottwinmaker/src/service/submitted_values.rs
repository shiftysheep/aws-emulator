// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause states the
//! value the REQUEST carried and a constraint one ELEMENT of a list broke is stated at the
//! list.
//!
//! The framework's validating walk stores, in place of the offending value, a rendering of
//! its own: a value past its echo ceiling becomes a bounded prefix plus a marker naming the
//! whole value's byte count, and a collection becomes a count of its items. Neither is wire
//! text AWS emits — an AWS clause that states a value states the one the request carried,
//! whole, and states a list as its bracketed elements — and neither can be recovered from
//! the violations alone, which is all
//! [`smithy_server_runtime::Service::override_refusal`] is handed. So both are restored
//! where the request still is, around the operation, by the shared wrapper that owns that
//! restoring rule and every bound on what one clause may quote ([`QuotedRefusals`]).
//!
//! The WORDING is not restated here: the wrapper renders through this service's own
//! statement of a grouped refusal ([`super::stated_refusal`]) and the generated envelope,
//! exactly as the framework's walk would, so a refusal the wrapper answers and one the walk
//! answers differ in nothing but a clause's value half and where an ELEMENT's broken
//! constraint is stated.

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, OperationRoutingTable};
use std::sync::Arc;

/// The largest `@length` maximum any member of this model declares: the opaque page token
/// every paginated operation carries, a 17,880-character string
/// (`smithy_query(query="shape", shape="NextToken")` declares `@length` 0..17880; every
/// other member of this model is bounded far below that).
const LARGEST_DECLARED_LENGTH: usize = 17_880;

/// The largest single value one constraint clause of this service quotes.
///
/// An AWS constraint clause states the value that broke the constraint as the request
/// carried it, so a ceiling able to quote the refusal of this model's largest member has to
/// sit ABOVE that member's own maximum — a value that breaks a maximum is longer than it.
/// Twice [`LARGEST_DECLARED_LENGTH`]: a value some way past its bound is still quoted whole
/// while one clause can never carry request-sized content, which makes this a MODEL constant
/// rather than a request-sized one. Past it the framework's own bounded rendering stands,
/// which is the fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, so this resolves the operation that table would and never re-routes a request.
///
/// [`QuotedRefusals::over_grouping_elements_quoting_up_to`] is the mode these refusals need:
/// the clause whose stored text is the framework's ELISION of a value is restored to that
/// value, the clause whose stored text is the framework's size SUMMARY of a collection is
/// restored to the collection the request carried, a constraint one ELEMENT of a list broke
/// is stated at the LIST quoting that collection ([`super::stated_refusal`], which words the
/// whole refusal because only this wrapper holds the request the collection is read from),
/// and every other clause keeps the framework's own text. The ceiling is
/// [`MAX_QUOTED_VALUE`], because this model declares a member longer than the shared default.
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(
                    QuotedRefusals::over_grouping_elements_quoting_up_to::<
                        MAX_QUOTED_VALUE,
                        crate::ops::$module::$operation<Eng>,
                    >(
                        ::std::boxed::Box::new(
                            crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                        ),
                        super::stated_refusal::as_stated,
                    ),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`QuotedRefusals`].
pub fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        batch_put_property_values::BatchPutPropertyValues,
        cancel_metadata_transfer_job::CancelMetadataTransferJob,
        create_component_type::CreateComponentType,
        create_entity::CreateEntity,
        create_metadata_transfer_job::CreateMetadataTransferJob,
        create_scene::CreateScene,
        create_sync_job::CreateSyncJob,
        create_workspace::CreateWorkspace,
        delete_component_type::DeleteComponentType,
        delete_entity::DeleteEntity,
        delete_scene::DeleteScene,
        delete_sync_job::DeleteSyncJob,
        delete_workspace::DeleteWorkspace,
        execute_query::ExecuteQuery,
        get_component_type::GetComponentType,
        get_entity::GetEntity,
        get_metadata_transfer_job::GetMetadataTransferJob,
        get_pricing_plan::GetPricingPlan,
        get_property_value::GetPropertyValue,
        get_property_value_history::GetPropertyValueHistory,
        get_scene::GetScene,
        get_sync_job::GetSyncJob,
        get_workspace::GetWorkspace,
        list_component_types::ListComponentTypes,
        list_components::ListComponents,
        list_entities::ListEntities,
        list_metadata_transfer_jobs::ListMetadataTransferJobs,
        list_properties::ListProperties,
        list_scenes::ListScenes,
        list_sync_jobs::ListSyncJobs,
        list_sync_resources::ListSyncResources,
        list_tags_for_resource::ListTagsForResource,
        list_workspaces::ListWorkspaces,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_component_type::UpdateComponentType,
        update_entity::UpdateEntity,
        update_pricing_plan::UpdatePricingPlan,
        update_scene::UpdateScene,
        update_workspace::UpdateWorkspace,
    );
    table
}
