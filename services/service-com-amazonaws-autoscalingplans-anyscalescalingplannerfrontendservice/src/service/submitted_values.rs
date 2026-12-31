// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause can state the
//! value the REQUEST carried.
//!
//! The framework's validating walk stores, in place of the offending value, a rendering of its
//! own: a value past its echo ceiling becomes a prefix plus a marker naming the whole value's
//! byte size, and a collection becomes a count of its items. Neither is wire text AWS emits —
//! an AWS clause that states a value states the one the request carried, whole, and states a
//! list as its bracketed elements — and neither can be recovered from the violations alone,
//! which is all [`smithy_server_runtime::Service::override_refusal`] is handed. So both are
//! restored where the request still is, around the operation, by the shared wrapper that owns
//! that restoring rule and every bound on what one clause may quote ([`QuotedRefusals`]).
//!
//! One clause needs those collections rather than merely quoting one: a constraint broken by
//! an ELEMENT of a list is stated at the LIST this service answers for
//! ([`super::element_constraint_clauses`]), quoting the collection that member held — which no
//! violation carries and only the request can answer. So this layer words the whole refusal
//! through that module rather than through the framework's wording seam, over the same
//! violations and the same restorations.

use ::service_common::quoted_refusals::QuotedRefusals;
use smithy_server_runtime::{ErasedOperation, OperationRoutingTable};
use std::sync::Arc;

/// The largest single value one constraint clause of this service quotes: the shared ceiling,
/// which this model needs no exception to — its longest member is the resource id a scaling
/// instruction names (`@length` 1..1600,
/// `smithy_query(query="shape",shape="ResourceIdMaxLen1600")`), bounded far below it, so a
/// value that breaks any of this model's maxima is still quoted whole.
const MAX_QUOTED_VALUE: usize = ::service_common::validation::MAX_RESTORED_ECHO;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name — the
/// routing key `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by,
/// so this resolves the operation that table would and never re-routes a request.
///
/// [`QuotedRefusals::over_grouping_elements_quoting_up_to`] is the mode these refusals need:
/// the clause whose stored text is the framework's ELISION of a value is restored to that
/// value, the clause whose stored text is the framework's size SUMMARY of a collection is
/// restored to the collection the request carried, a constraint one ELEMENT of a list broke is
/// stated at the LIST quoting that collection, and every other clause keeps the framework's
/// own text with only the order of an enumerated type's value set restated
/// ([`super::element_constraint_clauses`], which words the whole refusal because only this
/// wrapper holds the request the collection is read from).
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
                        super::element_constraint_clauses::as_stated,
                    ),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`QuotedRefusals`], so a wrapped operation reads and writes the one store.
pub fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        create_scaling_plan::CreateScalingPlan,
        delete_scaling_plan::DeleteScalingPlan,
        describe_scaling_plan_resources::DescribeScalingPlanResources,
        describe_scaling_plans::DescribeScalingPlans,
        get_scaling_plan_resource_forecast_data::GetScalingPlanResourceForecastData,
        update_scaling_plan::UpdateScalingPlan,
    );
    table
}
