// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause QUOTES
//! the value the request carried.
//!
//! # The rule
//!
//! An AWS constraint clause states the value that broke the constraint as the request
//! sent it — `<N> validation error detected: Value '<the submitted value>' at '<member
//! path>' failed to satisfy constraint: <requirement>` — however long that value was.
//! The framework's own validating walk does not: past an echo ceiling of its own it
//! stores a byte-bounded prefix followed by a marker naming the whole value's byte count
//! (`vendor/smithy-schema-server/src/constraints.rs`), which is wire text no AWS response
//! carries, so a caller that reads the clause to report or repair the value it sent is
//! shown a value it never sent.
//!
//! This model puts that in reach of ordinary requests: every paging operation takes a
//! `nextToken` the model bounds at 1,024 characters
//! (`smithy_query(query="shape",shape="NextToken")`), four times the framework's own
//! ceiling, so a token refused for breaking that maximum has its value elided out of the
//! clause by definition.
//!
//! # Why it is a wrapper rather than the wording seam
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE —
//! by then the value the walk elided is gone and the request it came from is out of reach
//! — so the value is restored where the request still is: around the operation, by the
//! shared wrapper that owns that rule and every bound on what one clause may quote
//! ([`QuotedRefusals`], which re-reads the request through the framework's OWN
//! deserializer and constraint walk, so it cannot find a different set of violations from
//! the walk behind it).
//!
//! [`QuotedRefusals::over_grouping_elements_quoting_up_to`] is the mode these refusals
//! need. Three classes of clause carry something the framework's walk did not write from
//! the request, and this service's recordings show all three as the request sent them:
//!
//! * a value that walk ELIDED, restored to the value the request carried;
//! * a COLLECTION it could only summarise — `<n> items` for a list, `<n> entries` for a
//!   map, neither of them text any caller sent — restored to the collection itself, each
//!   structure element under its own shape name and members;
//! * a constraint one ELEMENT of a collection broke, which that walk states at the element
//!   and this service states at the COLLECTION, quoting it
//!   ([`super::element_constraint_clauses`], which words the whole refusal because only
//!   this wrapper holds the request a collection is read from).
//!
//! All three come out of the one re-read. Nothing about the WORDING is restated here: the
//! clauses, the envelope, the status, the code, the member paths and every requirement
//! sentence are the shared ones, with the two halves this service states its own way
//! ([`super::as_this_service_states_it`]) applied by that module to a grouped clause as
//! well; a request that breaks no modelled constraint is handed straight to the operation
//! behind the wrapper.
//!
//! # Which operations
//!
//! All of them. Every operation of this model binds at least one string member the model
//! constrains — a `@pattern`ed name or ARN on the path, a bounded `nextToken` on the
//! query string, a bounded name or ARN in the body — and a value past the framework's
//! ceiling breaks such a member's own bound, so a clause with an elided value is
//! reachable through every one of them. The list is checked rather than reviewed: the
//! `every_modelled_operation_is_served_with_its_submitted_values` test below drives the
//! generated routing table and fails when an operation the model declares is missing
//! here.

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, Operation, OperationRoutingTable};
use ::std::sync::Arc;

/// The largest `@length` maximum any member of this service's model declares: a resource
/// policy document, a 40,960-character string
/// (`smithy_query(query="shape",shape="PolicyDocument")`; every other member of the model
/// is bounded far below that).
const LARGEST_DECLARED_LENGTH: usize = 40_960;

/// The largest single value one constraint clause of this service quotes.
///
/// An AWS constraint clause states the value that broke the constraint as the request
/// carried it, so a ceiling able to quote the refusal of this model's largest member has to
/// sit ABOVE that member's own maximum — a value that breaks a maximum is longer than it.
/// Twice [`LARGEST_DECLARED_LENGTH`]: a document some way past its bound is still quoted
/// whole while one clause can never carry request-sized content, which makes this a MODEL
/// constant rather than a request-sized one. Past it the framework's own bounded rendering
/// stands, which is the fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// Put one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name
/// — the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, so this resolves the operation that table would and never re-routes a
/// request.
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(
                    QuotedRefusals::over_grouping_elements_quoting_up_to::<
                        MAX_QUOTED_VALUE,
                        crate::ops::$module::$operation<Eng>,
                    >(
                        ::std::boxed::Box::new(
                            crate::ops::$module::$operation::new(Arc::clone($engine)),
                        ),
                        super::element_constraint_clauses::as_stated,
                    ),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served
/// behind [`QuotedRefusals`].
pub(crate) fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        add_policy_statement::AddPolicyStatement,
        batch_delete_unique_id::BatchDeleteUniqueId,
        create_id_mapping_workflow::CreateIdMappingWorkflow,
        create_id_namespace::CreateIdNamespace,
        create_matching_workflow::CreateMatchingWorkflow,
        create_schema_mapping::CreateSchemaMapping,
        delete_id_mapping_workflow::DeleteIdMappingWorkflow,
        delete_id_namespace::DeleteIdNamespace,
        delete_matching_workflow::DeleteMatchingWorkflow,
        delete_policy_statement::DeletePolicyStatement,
        delete_schema_mapping::DeleteSchemaMapping,
        generate_match_id::GenerateMatchId,
        get_id_mapping_job::GetIdMappingJob,
        get_id_mapping_workflow::GetIdMappingWorkflow,
        get_id_namespace::GetIdNamespace,
        get_match_id::GetMatchId,
        get_matching_job::GetMatchingJob,
        get_matching_workflow::GetMatchingWorkflow,
        get_policy::GetPolicy,
        get_provider_service::GetProviderService,
        get_schema_mapping::GetSchemaMapping,
        list_id_mapping_jobs::ListIdMappingJobs,
        list_id_mapping_workflows::ListIdMappingWorkflows,
        list_id_namespaces::ListIdNamespaces,
        list_matching_jobs::ListMatchingJobs,
        list_matching_workflows::ListMatchingWorkflows,
        list_provider_services::ListProviderServices,
        list_schema_mappings::ListSchemaMappings,
        list_tags_for_resource::ListTagsForResource,
        put_policy::PutPolicy,
        start_id_mapping_job::StartIdMappingJob,
        start_matching_job::StartMatchingJob,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_id_mapping_workflow::UpdateIdMappingWorkflow,
        update_id_namespace::UpdateIdNamespace,
        update_matching_workflow::UpdateMatchingWorkflow,
        update_schema_mapping::UpdateSchemaMapping,
    );
    table
}

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that no wire test can see: that the
    //! hand-maintained list is the WHOLE surface.

    use ::std::sync::Arc;

    /// This service's Smithy model, as it ships beside this crate. Read at test time
    /// rather than embedded: it is megabytes of JSON no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-entityresolution-awsveniceservice.json"
    );

    /// RULE over the whole surface: every operation the MODEL declares is served behind
    /// the quoting wrapper, under the key the generated routing table is keyed by.
    ///
    /// The names come from the model rather than from a second hand-written list, so an
    /// operation added to the model and not to the list above fails here — instead of
    /// silently keeping the framework's elided clause — and a key spelled differently
    /// from the generated table's fails here rather than silently never being reached.
    #[test]
    fn every_modelled_operation_is_served_with_its_submitted_values() {
        let model = ::std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert!(
            operations.len() > 10,
            "case the model's surface: expected this service's operations, got {operations:?}"
        );

        let quoted = super::operations(&Arc::new(::engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                quoted.get(operation).is_some(),
                "case {operation}: the model declares this operation, but it is not served \
                 behind the quoting wrapper, so a constraint refusal of it would quote the \
                 framework's elision of the value instead of the value the caller submitted"
            );
        }
    }
}
