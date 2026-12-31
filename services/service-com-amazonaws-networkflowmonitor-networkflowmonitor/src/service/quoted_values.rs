// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a boundary constraint refusal's clause: the value the request carried,
//! for a COLLECTION member as much as for a scalar one.
//!
//! ## The rule
//!
//! A clause of this service's boundary refusal states the value the request carried at the
//! member it is about — `Value '<the submitted value>' at '<member path>' failed to satisfy
//! constraint: …` — whatever shape that member targets. A LIST is stated as the list the
//! request carried, `[]` for an empty one and otherwise its elements in position order, a
//! structure element printed under its own shape's name over the members that shape declares.
//! The clause names no value only where there is none to name.
//!
//! The framework's own constraint walk (`vendor/smithy-schema-server/src/constraints.rs`)
//! cannot state it: it length-checks a collection BEFORE it descends into the elements, so the
//! only rendering it holds for a refused list is its own size summary (`<n> items`) — wire
//! text no caller sent, which the shared envelope then drops altogether, leaving
//! `Value at 'targets' …` where this service states the targets themselves.
//!
//! ## Where it is applied
//!
//! That walk is read-only (`vendor/` cannot be edited) and the refusal seam
//! [`super::EmulatedService::override_refusal`] is handed the violations ALONE, by which time
//! the request they were found in is out of reach. So the value is restored at the one place
//! the REQUEST is still at hand: around the operation, through the shared wrapper
//! [`::service_common::quoted_refusals::QuotedRefusals`], which re-reads the request through
//! the framework's own deserializer and constraint walk — so it can neither refuse a request
//! the framework would accept nor accept one it would refuse — and words the refusal through
//! this service's own [`super::EmulatedService::override_refusal`] and the generated envelope.
//! The envelope, the clause count, the member paths, the clause order and every requirement
//! are therefore untouched; only the value half of a clause changes, and only where the
//! framework wrote something other than the submitted value.
//!
//! The wrapper sits INSIDE the layer that names every answer of this service by the one id it
//! reports ([`super::sdk_envelope`]), so a refusal it renders is named exactly as every other
//! answer is. Because it is handed the operation itself, every question about the operation it
//! does not answer — the auth schemes the model says must sign the request among them — is
//! forwarded to that modelled operation and not re-decided here.

use ::std::collections::HashMap;
use ::std::sync::Arc;

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, Operation};

/// The most elements a refused collection of this model can hold: the largest `@length`
/// maximum it publishes for a list (`TargetResourceList`, 1..1000 —
/// `smithy_query(query="operation",operation="CreateScope")`) plus the one element that breaks
/// that maximum, which is the smallest request the bound refuses.
const MAX_REFUSED_ELEMENTS: usize = 1000 + 1;

/// The member positions ONE element of such a collection occupies: the element itself, the
/// members its shape declares, and the members of a structure nested inside it — two for a
/// `PerformanceMonitorTarget` or a `MonitorRemoteResource`, three for a `FilterParameter`, and
/// a `TargetResource`'s nested identifier beside them
/// (`smithy_query(query="shape",shape="TargetResource,FilterParameter")`).
const MAX_ELEMENT_POSITIONS: usize = 8;

/// The positions the members BESIDE the refused collection are given, so a request carrying a
/// whole collection is still rendered when the input holds other members and other lists.
const POSITION_SLACK: usize = 256;

/// How many member positions the collecting walk may visit before it stops: a composite renders
/// only from the children the walk reached, so the largest refusable collection needs one
/// position per element and per member that element carries, with slack for the rest of the
/// input. A request that fills it leaves the clause stating the validating walk's own size
/// summary, which is the fail-safe direction.
const MAX_RENDERED_POSITIONS: usize =
    MAX_REFUSED_ELEMENTS * MAX_ELEMENT_POSITIONS + POSITION_SLACK;

/// The text ONE element's printed form carries BESIDE the values: the shape name, the member
/// names the form writes and the `(`, `=`, `, ` and `)` between them — under 128 characters for
/// every element shape of this model, with room for a model that renames one of them.
const MAX_RENDERED_ELEMENT_FRAME: usize = 128;

/// The longest single value a member of such an element carries: the largest `@length` maximum
/// this model declares for a string member, `Arn`'s 2048
/// (`smithy_query(query="operation",operation="CreateMonitor")`).
const MAX_RENDERED_ELEMENT_VALUE: usize = 2048;

/// The longest text ONE element of a refusable collection renders to: its frame plus one value at
/// the maximum the model declares AT EVERY MEMBER the widest element shape carries
/// ([`MAX_ELEMENT_POSITIONS`]) — a `FilterParameter` carries three and its `values` list carries
/// ten of its own, so budgeting a single value would leave the clause stating the validating
/// walk's own size summary for an element whose members are each at their maximum.
const MAX_RENDERED_ELEMENT: usize =
    MAX_RENDERED_ELEMENT_FRAME + MAX_ELEMENT_POSITIONS * MAX_RENDERED_ELEMENT_VALUE;

/// The ceiling the rendering of ONE refused collection is kept up to: every element such a
/// collection can hold ([`MAX_REFUSED_ELEMENTS`]) at [`MAX_RENDERED_ELEMENT`].
///
/// Read off the model's own maxima, so the text one refusal carries is bounded by the MODEL
/// rather than by the request. Past it the validating walk's own size summary stands and the
/// clause states no value, which is the fail-safe direction.
const MAX_RENDERED_COLLECTION: usize = MAX_REFUSED_ELEMENTS * MAX_RENDERED_ELEMENT;

/// Serve `operation` behind a refusal whose clauses quote the submitted value.
///
/// [`QuotedRefusals::over_restoring_elided_values_and_declared_collections_rendering_up_to`] is
/// the mode whose clause quotes the COLLECTION at a member whose own `@length` the validating
/// walk could only summarise, with a structure element printed over the members its shape
/// declares — the rendering this service's recorded clauses show. Both ceilings it is given are
/// read off the model ([`MAX_RENDERED_POSITIONS`], [`MAX_RENDERED_COLLECTION`]), because a
/// composite renders only from the children the walk reached and the largest list this model
/// declares is past the shared defaults.
#[must_use]
pub fn quoting_submitted_values<Op: Operation + ErasedOperation + 'static>(
    operation: Op,
) -> QuotedRefusals {
    QuotedRefusals::over_restoring_elided_values_and_declared_collections_rendering_up_to::<
        MAX_RENDERED_POSITIONS,
        MAX_RENDERED_COLLECTION,
        Op,
    >(::std::boxed::Box::new(operation))
}

/// Every operation this service publishes (`smithy_query(query="list_operations")`, all 35 of
/// them), each constructed from the ONE shared engine and served behind the refusal whose
/// clauses quote the value the request carried.
///
/// All of them rather than the ones a recording covers: which value a clause states is a
/// property of the WORDING layer in front of the service and not of any handler, so leaving an
/// operation out would word one request's refusal two ways. A stub answers its 501 exactly as
/// before — the wrapper only answers a request the modelled constraints refuse.
///
/// A plain map rather than the framework's own [`smithy_server_runtime::OperationRoutingTable`],
/// whose shape this is: the census that keeps the table and the model in step enumerates the
/// registered names, and that type exposes only `get`
/// (`vendor/smithy-server-runtime/src/service.rs`). A table that could be enumerated would be
/// the better home for it.
pub fn quoting_table<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Arc<Eng>,
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut wrappers: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
    macro_rules! register {
        ($($module:ident :: $operation:ident),+ $(,)?) => {
            $(
                wrappers.insert(
                    <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                    Box::new(quoting_submitted_values(
                        crate::ops::$module::$operation::new(Arc::clone(engine)),
                    )) as Box<dyn ErasedOperation>,
                );
            )+
        };
    }
    register!(
        create_monitor::CreateMonitor,
        create_performance_monitor::CreatePerformanceMonitor,
        create_scope::CreateScope,
        delete_monitor::DeleteMonitor,
        delete_performance_monitor::DeletePerformanceMonitor,
        delete_scope::DeleteScope,
        get_monitor::GetMonitor,
        get_monitor_scope_suggestions::GetMonitorScopeSuggestions,
        get_performance_monitor::GetPerformanceMonitor,
        get_query_results_monitor_top_contributors::GetQueryResultsMonitorTopContributors,
        get_query_results_performance_monitor::GetQueryResultsPerformanceMonitor,
        get_query_results_workload_insights_top_contributors::GetQueryResultsWorkloadInsightsTopContributors,
        get_query_results_workload_insights_top_contributors_data::GetQueryResultsWorkloadInsightsTopContributorsData,
        get_query_status_monitor_top_contributors::GetQueryStatusMonitorTopContributors,
        get_query_status_performance_monitor::GetQueryStatusPerformanceMonitor,
        get_query_status_workload_insights_top_contributors::GetQueryStatusWorkloadInsightsTopContributors,
        get_query_status_workload_insights_top_contributors_data::GetQueryStatusWorkloadInsightsTopContributorsData,
        get_scope::GetScope,
        list_monitors::ListMonitors,
        list_performance_monitors::ListPerformanceMonitors,
        list_scopes::ListScopes,
        list_tags_for_resource::ListTagsForResource,
        start_query_monitor_top_contributors::StartQueryMonitorTopContributors,
        start_query_performance_monitor::StartQueryPerformanceMonitor,
        start_query_workload_insights_top_contributors::StartQueryWorkloadInsightsTopContributors,
        start_query_workload_insights_top_contributors_data::StartQueryWorkloadInsightsTopContributorsData,
        stop_query_monitor_top_contributors::StopQueryMonitorTopContributors,
        stop_query_performance_monitor::StopQueryPerformanceMonitor,
        stop_query_workload_insights_top_contributors::StopQueryWorkloadInsightsTopContributors,
        stop_query_workload_insights_top_contributors_data::StopQueryWorkloadInsightsTopContributorsData,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_monitor::UpdateMonitor,
        update_performance_monitor::UpdatePerformanceMonitor,
        update_scope::UpdateScope,
    );
    wrappers
}

#[cfg(test)]
mod tests {
    use ::std::sync::Arc;

    use ::smithy_server_runtime::ErasedOperation;

    use super::quoting_submitted_values;

    /// RULE: standing the quoting layer in front of an operation does not change which schemes
    /// the model says must sign a request for it — the layer forwards that question to the
    /// modelled operation.
    ///
    /// The rows span the bindings an operation of this service takes its input in: a URI path
    /// label alone, a body alone, and a query string.
    #[test]
    fn wrapping_an_operation_keeps_the_modelled_auth_schemes() {
        // (case, the modelled schemes, the wrapped schemes)
        let rows = [
            (
                "GetMonitor, a path label alone",
                crate::ops::get_monitor::GetMonitor::<()>::new(Arc::new(())).auth_schemes(),
                quoting_submitted_values(crate::ops::get_monitor::GetMonitor::<()>::new(
                    Arc::new(()),
                ))
                .auth_schemes(),
            ),
            (
                "CreateScope, a body alone",
                crate::ops::create_scope::CreateScope::<()>::new(Arc::new(())).auth_schemes(),
                quoting_submitted_values(crate::ops::create_scope::CreateScope::<()>::new(
                    Arc::new(()),
                ))
                .auth_schemes(),
            ),
            (
                "ListScopes, a query string",
                crate::ops::list_scopes::ListScopes::<()>::new(Arc::new(())).auth_schemes(),
                quoting_submitted_values(crate::ops::list_scopes::ListScopes::<()>::new(Arc::new(
                    (),
                )))
                .auth_schemes(),
            ),
        ];
        for (case, modelled, wrapped) in rows {
            assert!(
                modelled.is_some_and(|schemes| !schemes.is_empty()),
                "case {case:?}: expected the model to declare a scheme, got {modelled:?}"
            );
            assert_eq!(
                wrapped, modelled,
                "case {case:?}: expected the wrapper to report the modelled schemes, got \
                 {wrapped:?}"
            );
        }
    }
}
