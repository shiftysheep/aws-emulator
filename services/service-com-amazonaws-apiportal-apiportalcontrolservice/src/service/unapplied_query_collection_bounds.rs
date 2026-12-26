// SPDX-License-Identifier: CC0-1.0

//! The modelled LENGTH of a collection bound to the QUERY STRING, which this service declares
//! and does not apply to a request.
//!
//! # The rule
//!
//! A collection the caller writes as repeated query parameters is read off the request line
//! rather than out of a body, and this endpoint serves such a call however many values the line
//! carries: the `@length` the model declares on a member bound with `@httpQuery` is a
//! documentation bound, not one applied on the wire, so a request past it is SERVED rather than
//! refused. Every other requirement of that member is applied as before — a constraint one of
//! its ELEMENTS breaks is still refused, at the collection member, over the element shape's
//! whole declared set — and so is every bound on every member the request carries in its body or
//! its URI path.
//!
//! The one member this model binds that way is `tagKeys`
//! (`UntagResource`, `@httpQuery("tagKeys")`, `TagKeys` `@length 0..50`, whose removal "requires
//! the keys to be removed to be passed as a query string parameter":
//! `smithy_query(query="operation", operation="UntagResource")`), so a removal naming more keys
//! than that bound admits answers the operation's own `204` with no body, having removed every
//! key it named. WHICH members those are is never spelled out here: it is read off the operation's
//! own generated schema — a member bound with `@httpQuery` whose target is a list — so the rule
//! follows the model rather than a list kept by hand.
//!
//! # Why a seam in front of the request walk
//!
//! The walk that refuses such a request is model-driven and runs inside the framework's own
//! deserialize -> validate -> handle -> serialize sequence
//! (`vendor/smithy-server-runtime/src/operation.rs`), before any handler is reached, so no
//! handler can admit a collection that walk rejects. The only layer that can is one in FRONT of
//! that sequence: [`WhateverTheQueryCollectionsLength`], which runs the SAME three steps that
//! sequence runs with the walk between the read and the handler left out
//! (`::service_common::past_the_walk`, the one home for those steps).
//!
//! The refusal this service words for a request that breaks a requirement it DOES apply states
//! only the applied ones ([`is_unapplied`], read by
//! [`super::submitted_values`] where it words a refusal), so no caller is ever told about a
//! bound this endpoint would have served.
//!
//! Serving past that bound leaves the request no larger than it already was: how many values a
//! request line can carry is bounded by the request the framework admits at all, and the keys a
//! removal names are read into the operation's own input and then dropped, so nothing of this
//! endpoint's state grows with them — a resource still holds at most the tags its own write
//! bound admits (`crate::state::MAX_TAGS_PER_RESOURCE`).

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::{Violation, ViolationKind};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Service,
};

/// Whether `input_schema` binds a COLLECTION to the query string under the member name `member`.
///
/// Read off the operation's OWN generated schema: the member's `@httpQuery` binding and its list
/// shape are the model's statement that the collection travels on the request line. A member of
/// the same name bound to a body or a path, and a member of any other operation, is therefore not
/// this member.
fn binds_a_query_collection(input_schema: &Schema, member: &str) -> bool {
    input_schema.members().iter().any(|declared| {
        declared.member_name() == Some(member)
            && declared.http_query().is_some()
            && matches!(declared.shape_type(), ShapeType::List)
    })
}

/// Whether `violation` is one this service does NOT hold a request to: the declared `@length` of a
/// collection `input_schema` binds to the query string ([`binds_a_query_collection`]).
///
/// Keyed on the member the violation is reported at and the CLASS of violation, so every other
/// requirement of that member keeps its refusal — including one an ELEMENT breaks, which the walk
/// reports at the element's own path (`<collection>.<position>.member`) and never at the
/// collection member, and so does every member of every other binding.
///
/// Both ends of the bound go unapplied, because what is not applied is the one `@length` trait
/// rather than one side of it. The floor is unobservable on this model: the only collection it
/// binds to the query string declares `@length(min: 0)`, which no collection can break, so a
/// request is only ever served past the ceiling.
#[must_use]
pub(crate) fn is_unapplied(input_schema: &Schema, violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) && binds_a_query_collection(input_schema, &violation.path)
}

/// Whether `violation` is one this service APPLIES — the complement of [`is_unapplied`], as the
/// wording layer reads it.
#[must_use]
pub(crate) fn is_applied(input_schema: &Schema, violation: &Violation) -> bool {
    !is_unapplied(input_schema, violation)
}

/// One modelled operation of this service, served in FRONT of the framework's constraint walk: a
/// request that walk refuses only for the declared length of a query-bound collection
/// ([`is_unapplied`]) is read, handled and serialized by the same three steps that sequence
/// runs, and every other request is handed to the generated [`ErasedOperation::run`], which owns
/// deserialize -> validate -> handle -> serialize and every modelled error.
///
/// Wraps the ONE operation instance this service serves that route with, rather than standing
/// beside a second one, so both paths read and write the one store the shared engine holds.
pub(crate) struct WhateverTheQueryCollectionsLength<O> {
    /// The operation this front stands in front of, built from the shared engine.
    operation: O,
}

impl<O> WhateverTheQueryCollectionsLength<O> {
    /// Wrap one operation, already constructed from the shared engine.
    pub(crate) fn new(operation: O) -> Self {
        Self { operation }
    }
}

impl<O: Operation + ErasedOperation> ErasedOperation for WhateverTheQueryCollectionsLength<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Judged in one call that reads, uses and drops the protocol: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across the await below
            // would make this future non-`Send`.
            if serves_past_the_walk::<O>(svc, req) {
                // `None` is a request that does not read as this operation's input at all,
                // which the framework's own sequence answers in this service's envelope.
                if let Some(served) =
                    ::service_common::past_the_walk::served_past_the_walk(&self.operation, svc, req, ctx)
                        .await
                {
                    return served;
                }
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: standing in front of an operation must not
    /// change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Whether the walk refuses `req` and everything it found is the declared length of a query-bound
/// collection — the request the three steps above serve.
///
/// The violations come from the framework's OWN deserializer and constraint walk, through the one
/// shared judgement (`service_common::past_the_walk`), so this and the walk behind it cannot find
/// a different set.
fn serves_past_the_walk<O: Operation>(svc: &dyn Service, req: &RtRequest) -> bool {
    let protocol = svc.definition().protocol();
    ::service_common::past_the_walk::only_unapplied_requirements::<O>(protocol, req, |violation| {
        is_unapplied(O::INPUT_SCHEMA, violation)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` of class `kind`, as the walk builds one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("a value".to_string()),
            sensitive: false,
        }
    }

    /// RULE: only the declared LENGTH of a collection the operation's OWN input binds to the query
    /// string goes unapplied; every other requirement of that member — one its elements break
    /// included — and every requirement of every member bound to a body or a URI path is applied,
    /// on every operation of this service.
    #[test]
    fn only_a_query_bound_collections_declared_length_is_unapplied() {
        let untag = crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA;
        let tag = crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA;
        let associate = crate::ops::types::ASSOCIATE_MANAGED_APIS_INPUT_SCHEMA;
        let update = crate::ops::types::UPDATE_PRODUCT_INPUT_SCHEMA;
        let list = crate::ops::types::LIST_PRODUCTS_INPUT_SCHEMA;

        // (case, the input the request named, the violation the walk found, whether it is
        // unapplied)
        let cases: Vec<(&str, &'static Schema, Violation, bool)> = vec![
            (
                "more tag keys than the declared maximum",
                untag,
                violation("tagKeys", ViolationKind::MaxLength(50)),
                true,
            ),
            (
                "fewer tag keys than the declared minimum",
                untag,
                violation("tagKeys", ViolationKind::MinLength(0)),
                true,
            ),
            (
                "a tag key below the element floor, reported at the element",
                untag,
                violation("tagKeys.1.member", ViolationKind::MinLength(1)),
                false,
            ),
            (
                "a tag key past the element ceiling, reported at the element",
                untag,
                violation("tagKeys.1.member", ViolationKind::MaxLength(128)),
                false,
            ),
            (
                "the tagKeys member absent from the request altogether",
                untag,
                violation("tagKeys", ViolationKind::MissingRequiredMember),
                false,
            ),
            (
                "the resource ARN of the same operation, bound to the path",
                untag,
                violation("resourceArn", ViolationKind::MaxLength(2048)),
                false,
            ),
            (
                "a member of that name on an operation whose input does not bind it",
                tag,
                violation("tagKeys", ViolationKind::MaxLength(50)),
                false,
            ),
            (
                "an empty tags map in a tagging write's body",
                tag,
                violation("tags", ViolationKind::MinLength(1)),
                false,
            ),
            (
                "more managed API ids than the body collection admits",
                associate,
                violation("managedApiIds", ViolationKind::MaxLength(25)),
                false,
            ),
            (
                "more product page ARNs than the nested collection admits",
                update,
                violation("displayOrder.productPageArns", ViolationKind::MaxLength(40)),
                false,
            ),
            (
                "a query-bound member that is not a collection",
                list,
                violation("nextToken", ViolationKind::MaxLength(2048)),
                false,
            ),
        ];

        for (case, input_schema, violation, expected) in &cases {
            let actual = is_unapplied(input_schema, violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unapplied == {expected}, got {actual}"
            );
            assert_eq!(
                is_applied(input_schema, violation),
                !*expected,
                "case {case:?}: is_applied must be the complement of is_unapplied"
            );
        }
    }
}
