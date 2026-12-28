// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request that sets other than EXACTLY ONE member of a
//! union-typed value its input carries.
//!
//! # The rule
//!
//! A union carries exactly one member, and the union this service's inputs reach documents
//! that rule for the caller and names the error it is refused with: `FinancialRecordKey` is
//! "a way to identify a financial record. Specify exactly one member … If you specify both or
//! neither, the request fails with `ValidationException`"
//! (`smithy_query(query="shape",shape="FinancialRecordKey")`). So a request that sets both of
//! a union's members, or none of them, is refused with the modelled `ValidationException` at
//! its `@httpError(400)` — reason `FIELD_VALIDATION_FAILED`, "one or more members failed
//! validation. `fieldList` names them" — with one `fieldList` entry per alternative the union
//! declares, each stating the rule the two of them share
//! ([`crate::state::refusals::exactly_one_of`]).
//!
//! That is the SAME refusal this service states when a request names both ways of identifying
//! a record directly ([`crate::ops::get_financial_record`]): one rule, stated once, so the
//! half of it a request body spells inside a union and the half it spells as two members of a
//! request cannot read differently.
//!
//! # Why a front is needed for it
//!
//! A union's arity is not one of the model's constraints: it is decided while the request is
//! READ, by the generated union reader, which fails with a codec error carrying no violation
//! at all. That error travels the framework's pre-dispatch renderer, which words it from the
//! reader's own text and files it under this model's `ValidationException` — an envelope
//! without the `reason` the model declares `@required` on that shape, and a sentence that
//! names the shape the model declares rather than the rule the API documents. It reaches no
//! handler, so no handler can state it instead, and the validating walk in front of the
//! handler ([`super::validation`]) finds nothing to state either: a body no input can be
//! built from leaves no member to name.
//!
//! [`refusal_of`] closes that gap for the one stage that can see it — in front of the
//! operation ([`super::gate`]), where the request itself is still in hand. It asks the
//! workspace's shared walk what the request left unstated about the operation's input shapes
//! ([`::service_common::unstated_members`], which drives the operation's OWN generated reader
//! and reports every union-typed member the request set other than once), so this layer
//! cannot disagree with the read behind it about how many members a union carried. A request
//! that breaks one of the MODEL's own constraints never reaches here: the gate states those
//! refusals first, from the violations the framework's walk reported.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::Schema;
use ::service_common::unstated_members::unstated_members;
use ::smithy_server_runtime::{BoxFuture, Operation, ServerHttpProtocol};

use crate::ops::types::{ValidationException, FINANCIAL_RECORD_KEY_SCHEMA};
use crate::state::refusals;

/// How one operation's union-typed input values are judged, which is the only thing about it
/// that depends on its input TYPE: the walk reads the request into that type, so it travels as
/// a function pointer and one copy of the gate serves every operation ([`super::gate::Gated`]).
pub(super) type ArityRefusal = for<'r> fn(
    &'r dyn ServerHttpProtocol,
    &'r RtRequest,
) -> BoxFuture<'r, Option<ValidationException>>;

/// The modelled refusal of a union-typed value of `req` the caller did not set exactly one
/// member of, or `None` when every union it carries carries exactly one.
///
/// ASYNC because the shared walk is: it re-reads the request a bounded number of times and
/// yields between the passes, so a timeout or a shutdown lands between two of them.
pub(super) fn refusal_of<'r, Op: Operation>(
    protocol: &'r dyn ServerHttpProtocol,
    req: &'r RtRequest,
) -> BoxFuture<'r, Option<ValidationException>> {
    Box::pin(async move {
        let unstated = unstated_members::<Op>(protocol, req).await;
        unstated
            .unions
            .first()
            .and_then(|member| union_targeted_by(Op::NAME, member))
            .map(not_exactly_one_member)
    })
}

/// The union the input member `member` of `operation` targets, whose own alternatives a
/// refusal of its arity names.
///
/// The binding is the MODEL's and cannot be read off the runtime member schema the walk
/// reports a member name through — a member schema carries its member's name and kind, not its
/// target shape — so it is stated here from the model:
/// `smithy_query(query="operation",operation="BatchGetFinancialRecord")` reports `keys` as
/// targeting `FinancialRecordKeyList`, whose element is `FinancialRecordKey`. That is the only
/// union any input of this model reaches; a member the model gains belongs here the moment it
/// does.
fn union_targeted_by(operation: &str, member: &str) -> Option<&'static Schema> {
    match (operation, member) {
        ("BatchGetFinancialRecord", "keys") => Some(FINANCIAL_RECORD_KEY_SCHEMA),
        _ => None,
    }
}

/// The `ValidationException` refusing a union set other than exactly once: the modelled
/// reason, and one `fieldList` entry per alternative the union declares, each stating the rule
/// the alternatives share.
///
/// Every entry states the rule because the rule is about ALL of them together, and a caller
/// correcting the request has to look at each one — the same reading the sibling single-get
/// states it under. Nothing of what the caller sent reaches the refusal: the member names come
/// from the union's own schema.
fn not_exactly_one_member(union_schema: &'static Schema) -> ValidationException {
    let alternatives = alternatives_of(union_schema);
    let requirement = refusals::exactly_one_of(&alternatives);
    let fields: Vec<(String, String)> = alternatives
        .iter()
        .map(|member| ((*member).to_string(), requirement.clone()))
        .collect();
    refusals::field_validation_failed(&fields)
}

/// The alternatives `union_schema` declares, in the order the model declares them.
fn alternatives_of(union_schema: &'static Schema) -> Vec<&'static str> {
    union_schema
        .members()
        .iter()
        .filter_map(|member| ::aws_smithy_schema::Schema::member_name(member))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal of a union's arity names every alternative the union declares, each
    /// stating the one rule the alternatives share, under the modelled reason — whatever the
    /// union's arity. The rows differ along how many alternatives the union has, which is what
    /// the wording generalises over.
    #[test]
    fn the_rule_is_stated_over_the_alternatives_a_union_declares() {
        // (case, the alternatives, the requirement each entry states)
        let rows: &[(&str, &[&str], &str)] = &[
            (
                "the two arms of this model's record key",
                &["identifier", "invoiceIdentifier"],
                "Exactly one of identifier or invoiceIdentifier must be set",
            ),
            (
                "three alternatives",
                &["identifier", "invoiceIdentifier", "orderIdentifier"],
                "Exactly one of identifier, invoiceIdentifier or orderIdentifier must be set",
            ),
            (
                "a single alternative",
                &["identifier"],
                "Exactly one of identifier must be set",
            ),
        ];
        for (case, alternatives, expected) in rows {
            let stated = refusals::exactly_one_of(alternatives);
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the alternatives a refusal names are the union's OWN members, read off the
    /// model-derived schema rather than written down, so the refusal cannot drift from the
    /// model; and a member that targets no union states nothing.
    #[test]
    fn the_alternatives_come_from_the_models_own_union_schema() {
        let declared = alternatives_of(FINANCIAL_RECORD_KEY_SCHEMA);
        assert_eq!(
            declared,
            vec!["identifier", "invoiceIdentifier"],
            "case \"the record key\": the union declares these two arms, in this order, got {declared:?}"
        );
        let targeted = union_targeted_by("BatchGetFinancialRecord", "keys").map(alternatives_of);
        assert_eq!(
            targeted,
            Some(declared.clone()),
            "case \"the batch's keys\": that member's elements are that union, got {targeted:?}"
        );
        for (case, operation, member) in [
            ("a member of another operation", "GetFinancialRecord", "identifier"),
            ("a member that is not union-typed", "BatchGetFinancialRecord", "nextToken"),
        ] {
            assert!(
                union_targeted_by(operation, member).is_none(),
                "case {case:?}: a member targeting no union declares no alternatives"
            );
        }
    }

    /// RULE: the refusal is the modelled `ValidationException` — the member count in its
    /// message, `FIELD_VALIDATION_FAILED` as its reason, and one `fieldList` entry per
    /// alternative — which is exactly the refusal the sibling single-get states for the same
    /// rule, so one rule reads one way wherever a request spells it.
    #[test]
    fn the_refusal_is_the_one_the_same_rule_states_elsewhere() {
        let refused = not_exactly_one_member(FINANCIAL_RECORD_KEY_SCHEMA);
        assert_eq!(
            refused.reason,
            refusals::REASON_FIELD_VALIDATION_FAILED,
            "case \"the record key\": expected the modelled reason, got {:?}",
            refused.reason
        );
        let listed: Vec<(String, String)> = refused
            .field_list
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|field| (field.name, field.message))
            .collect();
        let expected: Vec<(String, String)> = ["identifier", "invoiceIdentifier"]
            .into_iter()
            .map(|member| {
                (
                    member.to_string(),
                    refusals::exactly_one_of(&[
                        refusals::IDENTIFIER_MEMBER,
                        refusals::INVOICE_IDENTIFIER_MEMBER,
                    ]),
                )
            })
            .collect();
        assert_eq!(
            listed, expected,
            "case \"the record key\": expected both members under the shared rule, got {listed:?}"
        );
        assert_eq!(
            refused.message,
            refusals::validation_errors_detected(expected.len()),
            "case \"the record key\": expected the count sentence, got {:?}",
            refused.message
        );
    }
}
