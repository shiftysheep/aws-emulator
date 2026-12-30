// SPDX-License-Identifier: CC0-1.0

//! How this service's operations are served so that the error bodies they answer with are
//! the ones THIS service answers with.
//!
//! Two facts are stated here, and both are about every operation the model declares rather
//! than about any one of them:
//!
//! * WHICH operations report an error body's text in the member this model declares
//!   ([`super::error_message_member`]) — all of them, because the member is a property of
//!   this service's error bodies;
//! * WHICH operations state a constraint clause QUOTING the value the request carried — all
//!   of them too, for the same reason: the framework's own walk elides a rejected value into
//!   a byte-bounded prefix plus `... [<n> bytes]`, which is wire text AWS never emits, and
//!   it renders a collection that broke its own `@length` as a summary of that collection's
//!   SIZE, which is text no caller sent. Both are restored by the shared wrapper
//!   (`service_common::quoted_refusals`), which re-reads the request through the framework's
//!   own machinery and words the refusal through this service's own refusal seam
//!   ([`super::EmulatedService::override_refusal`]), so a clause's requirement half, its
//!   member path and the envelope around it stay exactly what that seam already states.
//!
//! The member itself, the renaming, the restoring and the whole
//! deserialize -> validate -> handle -> serialize walk stay where they already live.

use std::sync::Arc;

use service_common::quoted_refusals::QuotedRefusals;
use service_common::submitted_collections::AnsweringAs;
use smithy_server_runtime::OperationRoutingTable;

/// The `@length` maximum the model declares on `GetProducts$Filters`
/// (`smithy_query(query="shape", shape="GetProductsRequest")`), which is the only bounded
/// collection member this model declares.
const FILTERS_MAX_LENGTH: usize = 50;

/// The longest rendering of ONE `Filter` element a clause quotes: the `Field` and `Value`
/// members the model declares `@length(1..1024)` on (`smithy_query(query="shape",
/// shape="Filter")`), plus the fixed `Filter(type=…, field=…, value=…)` text around them and
/// the longest `FilterType` value.
const FILTER_RENDERING_MAX: usize = 2 * 1024 + 64;

/// How many ELEMENTS of a collection one clause of this service quotes.
///
/// The clause that quotes a collection is the refusal of that collection's own `@length`
/// maximum, so the list it quotes is by definition LONGER than [`FILTERS_MAX_LENGTH`] — the
/// ceiling is therefore stated above that maximum, and still from the model rather than from
/// the request. Past it the framework's own count summary stands, which is the fail-safe
/// direction.
const MAX_QUOTED_ELEMENTS: usize = 2 * FILTERS_MAX_LENGTH;

/// The members a `Filter` declares (`Type`, `Field`, `Value`), each of which is a member
/// position of its own in the request.
const FILTER_MEMBERS: usize = 3;

/// The members `GetProducts` declares beside `Filters` (`ServiceCode`, `FormatVersion`,
/// `NextToken`, `MaxResults`), which occupy member positions of the same request.
const GET_PRODUCTS_MEMBERS: usize = 4;

/// How many member POSITIONS of one request the walk behind a clause reads a value from: a
/// quoted collection renders from the positions its ELEMENTS occupy, and each element of the
/// one bounded collection this model declares occupies one position per member it declares.
/// A model constant, so no response is sized by the request.
const MAX_QUOTED_POSITIONS: usize =
    MAX_QUOTED_ELEMENTS * FILTER_MEMBERS + GET_PRODUCTS_MEMBERS;

/// The bytes one clause of this service quotes a collection's rendering, or a single value,
/// up to: the elements above, each holding a `Filter` rendered at its longest
/// ([`FILTER_RENDERING_MAX`]). A model constant, so no response is sized by the request.
const MAX_QUOTED_RENDERING: usize = MAX_QUOTED_ELEMENTS * FILTER_RENDERING_MAX;

/// Serve `$operation` with its error bodies reporting their text in the member this model
/// declares and its constraint clauses quoting the value the request carried: one
/// `crate::ops::<module>::<Operation>` per line, filed under its own modelled name.
macro_rules! answering {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as ::smithy_server_runtime::Operation>::NAME,
                Box::new(
                    QuotedRefusals::over_restoring_elided_values_and_declared_collections_rendering_up_to::<
                        MAX_QUOTED_POSITIONS,
                        MAX_QUOTED_RENDERING,
                        crate::ops::$module::$operation<Eng>,
                    >(Box::new(AnsweringAs::new(
                        crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                        super::error_message_member::with_modelled_message_member,
                    )))
                    .answering(super::error_message_member::with_modelled_message_member),
                ),
            );
        )+
    };
}

/// The same modelled operations the generated table holds, each wrapped so that the error
/// bodies it answers with are the ones this service answers with, and built from the SAME
/// shared engine, so a wrapped operation reads and writes the one store.
pub(super) fn stated_error_bodies<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    answering!(
        table,
        engine,
        describe_services::DescribeServices,
        get_attribute_values::GetAttributeValues,
        get_price_list_file_url::GetPriceListFileUrl,
        get_products::GetProducts,
        list_price_lists::ListPriceLists,
    );
    table
}
