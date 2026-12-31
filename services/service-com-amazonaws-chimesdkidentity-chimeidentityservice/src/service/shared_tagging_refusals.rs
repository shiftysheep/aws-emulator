// SPDX-License-Identifier: CC0-1.0

//! The family's shared `/tags` routes, served so that a constraint clause about a TAG KEY
//! LIST states what AWS states: the member the model declares, and the keys the request sent.
//!
//! # Why it is here
//!
//! The generic `/tags` space is the one space five of the six Amazon Chime services bind
//! identically, and a request that names no family endpoint host is served by the family's
//! ONE declared owner of it — this service ([`::service_common::chime_family`]). So the
//! refusal a caller of ANY member gets for a tag key outside its declared bounds is worded
//! here, and it has to be the wording that space's recordings show whichever member's
//! resource the call addressed.
//!
//! # The rule
//!
//! The framework's validating walk checks a list's element shape on each element and reports
//! the violation AT that element (`tagKeys.<1-based position>.member`), naming the one
//! requirement that failed and — for a key, which the model marks `@sensitive` — no value at
//! all. The recorded refusal states ONE clause at the MEMBER: the value half is the whole key
//! list as the caller submitted it, the path carries no position and no collection step, and
//! the requirement is the element shape's whole declared constraint set nested inside
//! `Member must satisfy constraint: [ … ]`. So one offending key and two are ONE validation
//! error about one member the model declares, and the caller is told WHICH keys it sent.
//!
//! # What is not spelled here
//!
//! Nothing of the sentence. The grouping, each clause, the nested set's wrapper, every
//! requirement sentence and the envelope are the shared home's
//! ([`::service_common::validation_message`]); the collection a grouped clause quotes is read
//! off the request by the shared wrapper that still holds it ([`QuotedRefusals`]), because no
//! violation carries it and [`::smithy_server_runtime::Service::override_refusal`] is handed
//! the violations alone; and the `@pattern` rendering and the empty-collection rendering are
//! the two this service already states at that seam ([`super::stating_empty_collections`]), so
//! a refusal this layer words and one that seam words cannot differ.

use ::aws_smithy_schema::Schema;
use ::service_common::query_error_envelope::RequestIdReportedOperation;
use ::service_common::quoted_refusals::QuotedRefusals;
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating, element_constraint_set, element_set_requirement,
    requirement,
};
use ::smithy_server_runtime::{ErasedOperation, OperationRoutingTable, Refusal, Refused};

/// The largest single value one constraint clause of this space quotes: the shared ceiling,
/// which these routes need no exception to — the longest member either of them declares is a
/// resource ARN (`@length` 5..1600), and a key list of at most fifty keys of at most 128
/// characters each stays far below it.
const MAX_QUOTED_VALUE: usize = ::service_common::validation::MAX_RESTORED_ECHO;

/// The shapes a member path of this space can name a collection member of: the two tagging
/// inputs that carry one.
///
/// Read off the model rather than off the violations, because codegen attaches a collection
/// member's element constraints to that member's own schema while a refusal carries only the
/// constraints that FAILED — a set read off the violations would be missing every constraint
/// the value satisfied.
const TAGGING_SHAPES: &[&Schema] = &[
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
];

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each served behind
/// [`QuotedRefusals`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by, so a
/// wrapped operation can never land under a key the protocol never resolves.
macro_rules! serve_operations {
    ($table:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(
                    QuotedRefusals::over_grouping_elements_keeping_withheld_quoting_up_to::<
                        MAX_QUOTED_VALUE,
                        crate::ops::$module::$operation<Eng>,
                    >(
                        ::std::boxed::Box::new(RequestIdReportedOperation::new(
                            super::report_request_id,
                        )),
                        stated_quoting,
                    )
                    .answering(super::report_request_id),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// The operations of the shared tagging space, each served behind [`QuotedRefusals`] and keyed
/// by the routing key the protocol resolves — the same key the generated table is keyed by, so
/// a wrapped operation serves exactly the request that table would have served.
///
/// The operation BEHIND each row is the same request-id-reported delegation every other
/// operation of this service is served through ([`super::report_request_id`]), which resolves
/// the generated table's own row for the request; no second operation and no second store is
/// built here. A refusal this wrapper answers runs before that delegation, so it is reported
/// through the same writer ([`QuotedRefusals::answering`]) and every answer of this space still
/// names the request it answered.
pub(super) fn operations<Eng: Send + Sync + 'static>() -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    serve_operations!(
        table,
        list_tags_for_resource::ListTagsForResource,
        tag_resource::TagResource,
        untag_resource::UntagResource,
    );
    table
}

/// State `refusal` the way this space states it, asking `quoted_collection` for the collection
/// a clause stated at a COLLECTION member quotes.
///
/// The two renderings this service states at its own refusal seam — a `@pattern` quoted as the
/// expression the API publishes, and an EMPTY collection stated as the empty list it is — plus
/// the one this layer exists for: a constraint broken by one key of the key list stated at that
/// member, over the element shape's whole declared set ([`stated_element_set`]).
fn stated_quoting(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    aws_validation_refusal_over_elements_stating(
        &super::stating_empty_collections(refusal),
        unanchored,
        |collection| quoted_collection(collection),
        stated_element_set,
    )
}

/// The requirement a grouped clause nests for the collection member `collection`: every
/// constraint its element shape declares, in the order AWS's element clauses state them.
///
/// `None` for a member these shapes declare no collection of constrained scalars at — the tag
/// LIST a tagging call carries holds structures, whose members are reported at their own paths
/// — which keeps the framework's own clause.
fn stated_element_set(collection: &str) -> Option<String> {
    let declared = element_constraint_set(TAGGING_SHAPES, declaring_member(collection))?;
    let requirements: Vec<String> = declared.into_iter().map(requirement).collect();
    Some(element_set_requirement(&requirements))
}

/// The member a collection path names, as the shape declaring it names it: the LAST step of
/// the path, because a nested collection is declared by the structure that holds it rather
/// than by the operation's input.
fn declaring_member(collection: &str) -> &str {
    collection.rsplit('.').next().unwrap_or(collection)
}

#[cfg(test)]
mod tests {
    use super::stated_element_set;

    /// RULE: the set a grouped clause nests is every constraint the element shape declares, in
    /// the order AWS's element clauses state them — and a member that is no collection of
    /// constrained scalars nests none.
    #[test]
    fn a_grouped_clause_nests_the_declared_element_set() {
        // (case, the collection a clause is stated at, the set it nests)
        let rows: [(&str, &str, Option<&str>); 3] = [
            (
                "the tag keys a removal names",
                "tagKeys",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 128, Member must have length greater than or equal to 1]",
                ),
            ),
            // The tag list holds STRUCTURES: its members are reported at their own paths.
            ("the tag list a tagging call carries", "tags", None),
            ("a member that is no collection", "resourceARN", None),
        ];
        for (case, collection, expected) in rows {
            let stated = stated_element_set(collection);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
