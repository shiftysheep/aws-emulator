// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause can state
//! the value the REQUEST carried.
//!
//! The framework's validating walk stores, in place of the offending value, a rendering of
//! its own: a value past its echo ceiling becomes a prefix plus a marker naming the whole
//! value's byte size, and a collection becomes a count of its items. Neither is wire text
//! AWS emits — an AWS clause that states a value states the one the request carried, whole,
//! and states a list as its bracketed elements — and neither can be recovered from the
//! violations alone, which is all [`Service::override_refusal`] is handed. So both are
//! restored where the request still is, around the operation, by the shared wrapper that
//! owns that restoring rule and every bound on what one clause may quote
//! ([`QuotedRefusals`]); the WORDING stays this service's
//! ([`super::validation`]), which that wrapper asks with the collections it read, so a refusal
//! the wrapper answers and one the framework's walk answers cannot differ in anything but a
//! clause's value half.
//!
//! One clause needs those collections rather than merely quoting one: a constraint broken by an
//! ELEMENT of a list is stated at the LIST this service answers for
//! ([`super::collection_constraint_clauses`]), quoting the collection that member held — which
//! no violation carries and only the request can answer. So this layer words the whole refusal
//! through [`super::validation::stated_quoting`] rather than through the framework's wording
//! seam, over the same violations and the same restorations.

use ::service_common::quoted_refusals::QuotedRefusals;
use smithy_server_runtime::{ErasedOperation, OperationRoutingTable};
use std::sync::Arc;

/// The largest single value one constraint clause of this service quotes: the shared ceiling,
/// which this model needs no exception to — its longest member is bounded far below it (the
/// extraction prompt, `@length` 1..30720 characters, is the only one past the shared value and
/// is a member whose clauses quote no value at all).
const MAX_QUOTED_VALUE: usize = ::service_common::validation::MAX_RESTORED_ECHO;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each served behind
/// [`QuotedRefusals`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
///
/// [`QuotedRefusals::over_grouping_elements_quoting_up_to`] is the mode this service's
/// refusals need: the clause whose stored text is the framework's ELISION of a value is
/// restored to that value, the clause whose stored text is the framework's size SUMMARY of a
/// collection is restored to the collection the request carried, and a constraint one ELEMENT
/// of a list broke is stated at the LIST, quoting that collection where the member is one whose
/// clauses quote a value at all ([`super::validation::stated_quoting`], which words the whole
/// refusal because only this wrapper holds the request the collection is read from).
macro_rules! wrap_operations {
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
                        super::validation::stated_quoting,
                    ),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`QuotedRefusals`], keyed by the routing key the protocol resolves — the same key the
/// generated table is keyed by, so this resolves the operation that table would and never
/// re-routes a request.
pub fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    wrap_operations!(
        table,
        engine,
        batch_get_event::BatchGetEvent,
        create_event::CreateEvent,
        create_memory::CreateMemory,
        create_space::CreateSpace,
        delete_event::DeleteEvent,
        delete_memory::DeleteMemory,
        delete_space::DeleteSpace,
        get_event::GetEvent,
        get_memory::GetMemory,
        get_space::GetSpace,
        list_events::ListEvents,
        list_memories::ListMemories,
        list_spaces::ListSpaces,
        list_tags_for_resource::ListTagsForResource,
        search_events::SearchEvents,
        search_memories::SearchMemories,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_memory::UpdateMemory,
        update_space::UpdateSpace,
    );
    table
}
