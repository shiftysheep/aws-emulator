// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause QUOTES the
//! value the request carried.
//!
//! # The rule
//!
//! An AWS constraint clause states the value that broke the constraint as the request sent
//! it — `<N> validation error(s) detected: Value '<the submitted value>' at '<member>'
//! failed to satisfy constraint: <requirement>` — however long that value was. The
//! framework's own validating walk does not: past an echo ceiling of its own it stores a
//! byte-bounded prefix plus a marker naming the whole value's byte count, which is wire text
//! AWS never emits, so a caller that reads the clause to report or repair the value it sent
//! is shown a value it never sent.
//!
//! A pagination cursor makes that the NORMAL case for this service rather than an edge:
//! `NextToken` is modelled `@length` 1..1024 on both paginated listings
//! (`smithy_query(query="shape",shape="NextToken")`), four times the framework's own 256-byte
//! ceiling, so every token refused for breaking that maximum is by definition past the
//! ceiling and every such clause was elided.
//!
//! # Why it is restored here
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE — by then the elided value is gone and the request it came from is
//! out of reach — so the value is restored where the request still is: around the operation,
//! by the shared wrapper that owns that rule and every bound on what one clause may quote
//! ([`QuotedRefusals`]). That wrapper re-reads the request through the framework's OWN
//! machinery (the protocol's deserializer and its constraint walk), so it cannot find a
//! different set of violations from the walk behind it.
//!
//! [`QuotedRefusals::restoring_elided_values`] is the mode these refusals need: the clause
//! whose stored text IS the framework's elision of a value is restored to that value, and
//! every other clause keeps the framework's own text. Nothing about the WORDING is restated
//! here — the refusal is rendered through this service's own `override_refusal`
//! ([`super::stated_refusal`]) and the generated envelope, exactly as the walk would have
//! rendered it — and no ceiling of this service's own is stated either: the longest `@length`
//! maximum this model declares is that 1,024-character `NextToken`, which the shared ceiling
//! (`service_common::validation::MAX_RESTORED_ECHO`, 16 KiB) already quotes whole.

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, OperationRoutingTable};
use ::std::sync::Arc;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, so this resolves the operation that table would and never re-routes a request.
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(QuotedRefusals::restoring_elided_values(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`QuotedRefusals`].
///
/// One line per operation the model binds (`smithy_query(query="digest")`: five), so an
/// operation added to the model and left out here keeps the framework's own elided clause
/// rather than silently losing its handler: [`super::EmulatedService::override_operation`]
/// falls back to the generated table for a key this one does not hold.
pub(crate) fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        create_endpoint::CreateEndpoint,
        delete_endpoint::DeleteEndpoint,
        list_endpoints::ListEndpoints,
        list_outposts_with_s3::ListOutpostsWithS3,
        list_shared_endpoints::ListSharedEndpoints,
    );
    table
}

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that no wire test can see: that the
    //! hand-maintained list is the WHOLE surface.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is JSON no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-s3outposts-s3outposts.json"
    );

    /// RULE over the whole surface: every operation the MODEL declares is served behind the
    /// quoted-refusals wrapper, under the same key the generated routing table is keyed by.
    ///
    /// The names come from the model rather than from a second hand-written list, so an
    /// operation added to the model and not to [`operations`] fails here — instead of
    /// silently falling back to the generated table, where its refusals would quote the
    /// framework's elision of a value — and a key spelled differently from the generated
    /// table's fails here rather than silently never being reached by `override_operation`.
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
            operations.len() >= 5,
            "case the model's surface: expected this service's operations, got {operations:?}"
        );

        let service = crate::EmulatedService::new(Arc::new(::engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape name; \
                 this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.submitted_values.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind the \
                 quoted-refusals wrapper; this one is missing from the list in \
                 `operations`, so a constraint refusal of it would quote the framework's \
                 elision of a value instead of the value the caller submitted"
            );
        }
    }
}
