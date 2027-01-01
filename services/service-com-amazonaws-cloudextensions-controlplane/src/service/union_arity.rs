// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request that does not set EXACTLY ONE member of a union-typed
//! input member.
//!
//! # The rule
//!
//! A union carries exactly one member — "Exactly one member is set" (`ValidationError`), and
//! `Authentication` "Controls how clients identify themselves" through one of `none`,
//! `runtimeCredentials` or `extensionKey`. A request that sets two of them, or none, states no
//! value the model can carry, and that is "A problem with the request that a single field
//! constraint doesn't describe": the modelled `ValidationException` whose one
//! `errors[].semanticError` names the problem code, the dotted path of the offending union and
//! the members the request did set ([`crate::state::union_arity_refusal`]).
//!
//! # Why a front is needed for it
//!
//! A union's arity is not a constraint: it is decided while the request is READ, by the
//! generated union reader, which fails with a codec error carrying no violation. That error
//! travels the framework's pre-dispatch renderer, which can state a sentence and nothing else
//! — no `reason`, no `errors` — and reaches no handler, so no handler can state it instead.
//!
//! [`UnionArity`] closes that gap. Every operation of this service whose input reaches a union
//! is served through it: it asks the workspace's shared walk what the request left unstated
//! about its input shapes (`service_common::unstated_members`, which drives the operation's OWN
//! generated reader and reports every union-typed member the request set other than once,
//! with the position it sits at) and answers the modelled shape. A request that breaks one of
//! the MODEL's own constraints is handed to the generated walk, and so is every request this
//! front finds nothing to state.

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::unstated_members::unstated_members;
use service_common::validation::refusing_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext, Service,
};

use crate::ops::types::{ValidationException, SCHEMA_VALIDATION_EXCEPTION};

/// The HTTP status a `ValidationException` carries: the `@httpError(400)` the model declares
/// on it, restated here because this front serializes the error itself rather than returning
/// it through an operation's error channel.
const VALIDATION_STATUS: u16 = 400;

/// The segment the shared walk puts between a COLLECTION and one of its elements, which this
/// service's own member paths do not carry.
const COLLECTION_STEP: &str = "member";

/// `path` spelled the way this service names a member path: the collection steps dropped, so
/// an interface's options read as `interfaces.<id>` — the same path this service's own
/// refusals about that member state ("The path of the field that failed validation, with
/// nested members joined by dots").
///
/// A map key spelled exactly like the collection step is dropped with it; no interface id of
/// this service is spelled that way, and a key that were would simply be named one segment
/// short.
fn stated_path(path: &str) -> String {
    path.split('.')
        .filter(|segment| *segment != COLLECTION_STEP)
        .collect::<Vec<&str>>()
        .join(".")
}

/// Serves `O` through the modelled `ValidationException` when the request set a union-typed
/// input member other than exactly once, and hands every other request to the generated walk.
///
/// Holds no operation and no engine: it carries the operation TYPE, which is all the walks
/// need (the input shape to read the request into and its `Schema` to validate against),
/// beside the auth schemes the generated operation reports for itself. A request this front
/// states nothing about is delegated to the one operation instance the service's own routing
/// table built, so there is no second instance of any operation and no second store.
pub(super) struct UnionArity<O: Operation> {
    /// The operation this front stands in front of, carried as a type alone.
    operation: PhantomData<fn() -> O>,
    /// The auth schemes the GENERATED operation of this key reports, read off the service's
    /// own routing table when this front was built and answered verbatim
    /// ([`ErasedOperation::auth_schemes`]), so standing in front of an operation cannot change
    /// what authentication its requests are held to.
    auth_schemes: Option<&'static [&'static str]>,
}

impl<O: Operation> UnionArity<O> {
    /// The front for `O` as the boxed operation a service's own table holds, keyed by
    /// [`Operation::NAME`] — the model-derived key the generated table is keyed by, so a
    /// fronted operation cannot be filed under a key the protocol never resolves.
    pub(super) fn serving(
        served: &dyn ErasedServiceDefinition,
    ) -> (&'static str, Box<dyn ErasedOperation>)
    where
        O: 'static,
    {
        (
            O::NAME,
            Box::new(Self {
                operation: PhantomData,
                auth_schemes: served
                    .routing_table()
                    .get(O::NAME)
                    .and_then(ErasedOperation::auth_schemes),
            }) as Box<dyn ErasedOperation>,
        )
    }
}

impl<O: Operation> ErasedOperation for UnionArity<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol the service answers modelled requests in — its own
            // `override_protocol`, so a failure this front raises is written through the same
            // codec every other answer of this service is.
            let protocol = svc
                .override_protocol()
                .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
            // A request that breaks one of the MODEL's own rules is left to the generated
            // walk, which states those refusals in this service's own wording: the arity is
            // the one thing that walk cannot report, so it is the only thing stated here.
            if refusing_violations::<O>(protocol, req).is_empty() {
                let unstated = unstated_members::<O>(protocol, req).await;
                if let Some(arity) = unstated.arities.first() {
                    let exception =
                        crate::state::union_arity_refusal(&stated_path(&arity.path), &arity.stated);
                    return protocol
                        .serialize_error(
                            &exception,
                            &SCHEMA_VALIDATION_EXCEPTION,
                            ValidationException::shape_name(),
                            VALIDATION_STATUS,
                        )
                        .unwrap_or_else(|error| {
                            svc.definition().framework_error_response(error, req)
                        });
                }
            }
            // Nothing this front states: run the generated deserialize -> validate -> handle
            // -> serialize walk. Reached through the routing table rather than through
            // `override_operation`, which would route straight back here.
            match svc.definition().routing_table().get(O::NAME) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable in practice: this front is only reachable under the key the
                // generated table registered. Answer the framework's own no-such-operation
                // response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The front is not an operation of its own, and it must not be able to widen or narrow
        // what the model requires: what is answered here is what the GENERATED operation of
        // this key reports, read off the routing table when this front was built, since this
        // method is handed no service to look it up through.
        self.auth_schemes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the path a refusal names is this service's own dotted member path — the steps
    /// the shared walk puts between a collection and its element are not part of it.
    ///
    /// The rows span what the rule generalises over: a union nested in structures alone, one
    /// inside a map entry, one inside a map entry of a nested structure, and a path with no
    /// collection in it at all.
    #[test]
    fn the_path_is_this_services_own_member_path() {
        // (case, the path the walk spells, the path this service states)
        let rows: &[(&str, &str, &str)] = &[
            (
                "a profile's default interface authentication",
                "extensionDefaults.interfaceDefaults.http.authentication",
                "extensionDefaults.interfaceDefaults.http.authentication",
            ),
            (
                "one entry of an interface map",
                "interfaces.httpApi.member",
                "interfaces.httpApi",
            ),
            (
                "a member inside one entry of that map",
                "interfaces.httpApi.member.http.authentication",
                "interfaces.httpApi.http.authentication",
            ),
            ("a member the request names directly", "approve", "approve"),
        ];
        for (case, spelled, expected) in rows {
            let stated = stated_path(spelled);
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
