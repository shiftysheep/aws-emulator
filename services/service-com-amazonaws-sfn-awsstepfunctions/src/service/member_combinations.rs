// SPDX-License-Identifier: CC0-1.0

//! The members of one request that cannot be sent TOGETHER, judged ahead of the modelled
//! constraints on the values they carry.
//!
//! # The rule
//!
//! Where this service declares that a member is only meaningful BESIDE another — or
//! instead of it — the request is refused for the combination it sent, and that is
//! decided on the members the request CARRIES rather than on what they hold: the caller
//! has to stop sending the member at all, so a legal value for it would be refused just
//! the same and the sentence states the rule the pair broke instead of a requirement on
//! one value. The combination is therefore judged before the modelled constraints on
//! those values, which is the order the handler that owns the rule already applies
//! ([`crate::ops::list_executions`], where the combinations are read off the request
//! before anything it names is resolved).
//!
//! RECORDED, for the one shape of refusal this service has of that kind: a listing of
//! executions scoped to a state machine and asking for a `redriveFilter` is answered the
//! combination's own sentence, where the emulator answered the enum clause about the
//! value that filter carried — so the combination outranks the value's own constraint.
//!
//! What is NOT here: a rule keyed to a VALUE one of the members holds (a `statusFilter`
//! of `PENDING_REDRIVE` beside a state machine), because a value outside the member's
//! declared set is not that value and the clause about the set is the whole answer; and
//! the rule that a request must name one of two members, since a member the request did
//! not send carries no value for a constraint to be stated about either.
//!
//! # Where it sits
//!
//! In the per-operation layer that holds the request ([`super::submitted_values`]): the
//! members a refusal is about are read off the request the walk refused, which
//! [`::smithy_server_runtime::Service::override_refusal`] is never handed. A request the
//! walk refuses for nothing at all never reaches this stage — the operation serves it,
//! and its handler states these same sentences for a request whose values are all
//! within their bounds.
//!
//! The refusal is the modelled `ValidationException` (client, HTTP 400) the handler
//! answers such a request with, worded from the handler's own sentence so the boundary
//! and the handler cannot state one rule two ways, and reached through the framework's
//! refusal channel like every other pre-handler refusal of this service
//! ([`super::validation`]).

use ::smithy_server_runtime::{Refused, Violation};

/// The error code this stage refuses with: the modelled
/// `com.amazonaws.sfn#ValidationException`, "the input does not satisfy the constraints
/// specified by an Amazon Web Services service", declared `@error("client")` with
/// `@httpError(400)` and the error `ListExecutions` answers a combination it cannot serve
/// with (`smithy_query(query="operation",operation="ListExecutions")`).
const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// One pair of members that cannot be sent together: the operation they belong to, the
/// two members, and the sentence the service refuses the pair with.
struct Combination {
    operation: &'static str,
    /// The member whose presence the rule is about.
    member: &'static str,
    /// The member it cannot be sent beside.
    beside: &'static str,
    /// The sentence the handler that owns the rule states it in.
    message: &'static str,
}

/// Every such pair this service declares, in the order the handler that owns them judges
/// them: a request carrying more than one of these pairs is answered the same sentence
/// here as it would be once past the walk.
///
/// Source: the members' own documentation, quoted where each sentence is defined
/// ([`crate::ops::list_executions`]) — `mapRunArn` and `stateMachineArn` scope a listing
/// to one resource or the other, and `redriveFilter` "sets a filter to list child workflow
/// executions" a Map Run redrove, so it is only meaningful beside that Map Run.
const COMBINATIONS: &[Combination] = &[
    Combination {
        operation: "ListExecutions",
        member: "mapRunArn",
        beside: "stateMachineArn",
        message: crate::ops::list_executions::BOTH_EXECUTION_FILTERS,
    },
    Combination {
        operation: "ListExecutions",
        member: "redriveFilter",
        beside: "stateMachineArn",
        message: crate::ops::list_executions::REDRIVE_FILTER_WITH_STATE_MACHINE,
    },
];

/// Whether any pair of `operation`'s members is stated here — asked before the request is
/// read, so a refusal of an operation that declares none costs nothing.
pub(super) fn any_of(operation: &str) -> bool {
    COMBINATIONS
        .iter()
        .any(|combination| combination.operation == operation)
}

/// The combination refusal `submitted` earns for `operation`, or `None` when the request
/// carries no such pair.
///
/// The members come from the leaves the REQUEST carried, which is also where the clauses
/// the walk stated were found, so a member this stage reads as sent is one the request
/// really sent — at any value, since what the pair broke is not about the value.
pub(super) fn refusal_of(operation: &str, submitted: &[(String, String)]) -> Option<Refused> {
    let carried = |member: &str| submitted.iter().any(|(path, _)| path == member);
    COMBINATIONS
        .iter()
        .find(|combination| {
            combination.operation == operation
                && carried(combination.member)
                && carried(combination.beside)
        })
        .map(|combination| Refused {
            code: VALIDATION_EXCEPTION_CODE.to_string(),
            message: combination.message.to_string(),
        })
}

/// Whether `violations` are about members of a pair this stage refuses `operation` for:
/// the stage answers a refusal of the members it is about and leaves every other clause
/// of that operation where it was.
///
/// A clause about ANOTHER member is a requirement the caller has to satisfy whatever it
/// does about the pair — a `nextToken` outside its bound is refused for that bound
/// whichever selectors the listing named — so a refusal carrying one is not this stage's
/// to answer.
fn about_the_pair(operation: &str, violations: &[Violation]) -> bool {
    !violations.is_empty()
        && violations.iter().all(|violation| {
            COMBINATIONS.iter().any(|combination| {
                combination.operation == operation
                    && (violation.path == combination.member
                        || violation.path == combination.beside)
            })
        })
}

/// The combination refusal one refused request earns, read against the operation `Op`.
///
/// `None` is "nothing for THIS stage": the operation states no pair, the clauses the walk
/// stated are about other members, or the request carries no such pair. The leaves come
/// from the same collecting walk the violations did, so the request is read once more and
/// only for a refusal this stage could answer.
pub(super) fn violation_refusal<Op: ::smithy_server_runtime::Operation>(
    protocol: &dyn ::smithy_server_runtime::ServerHttpProtocol,
    req: &::aws_smithy_runtime_api::http::Request,
    violations: &[Violation],
) -> Option<Refused> {
    if !any_of(Op::NAME) || !about_the_pair(Op::NAME, violations) {
        return None;
    }
    refusal_of(
        Op::NAME,
        &::service_common::validation::submitted_request_leaves::<Op>(protocol, req),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pair is read off the members the request CARRIED, whatever values they hold, and
    /// the sentence is the one the handler states for that pair.
    #[test]
    fn a_pair_of_members_is_refused_for_the_combination_it_sent() {
        // (case, operation, the members the request carried, the sentence expected)
        let rows: [(&str, &str, &[&str], Option<&str>); 7] = [
            (
                "the filter beside a state machine",
                "ListExecutions",
                &["stateMachineArn", "redriveFilter"],
                Some(crate::ops::list_executions::REDRIVE_FILTER_WITH_STATE_MACHINE),
            ),
            (
                "the same filter beside the Map Run it is meaningful for",
                "ListExecutions",
                &["mapRunArn", "redriveFilter"],
                None,
            ),
            (
                "both selectors at once",
                "ListExecutions",
                &["stateMachineArn", "mapRunArn"],
                Some(crate::ops::list_executions::BOTH_EXECUTION_FILTERS),
            ),
            (
                "both selectors and the filter: the pair the handler judges first",
                "ListExecutions",
                &["stateMachineArn", "mapRunArn", "redriveFilter"],
                Some(crate::ops::list_executions::BOTH_EXECUTION_FILTERS),
            ),
            (
                "one selector alone",
                "ListExecutions",
                &["stateMachineArn", "statusFilter", "maxResults"],
                None,
            ),
            (
                "no member at all",
                "ListExecutions",
                &[],
                None,
            ),
            (
                "the same member names on an operation that states no pair",
                "ListMapRuns",
                &["executionArn", "maxResults"],
                None,
            ),
        ];

        for (case, operation, members, expected) in rows {
            let submitted: Vec<(String, String)> = members
                .iter()
                .map(|member| ((*member).to_string(), "whatever".to_string()))
                .collect();
            let actual = refusal_of(operation, &submitted);
            let stated = actual.as_ref().map(|refused| refused.message.as_str());
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            if let Some(refused) = actual {
                assert_eq!(
                    refused.code, VALIDATION_EXCEPTION_CODE,
                    "case {case:?}: expected the modelled validation code, got {:?}",
                    refused.code
                );
            }
        }
    }

    /// Every operation stated here declares the two members of each of its pairs, so no
    /// pair names a member a request of that operation could not carry.
    #[test]
    fn every_stated_pair_names_members_of_its_operation() {
        for combination in COMBINATIONS {
            assert!(
                any_of(combination.operation),
                "pair {}:{}: expected the operation to be stated here",
                combination.operation,
                combination.member
            );
            assert_ne!(
                combination.member, combination.beside,
                "pair {}:{}: expected two different members",
                combination.operation, combination.member
            );
            assert!(
                !combination.message.is_empty(),
                "pair {}:{}: expected a sentence",
                combination.operation,
                combination.member
            );
        }
    }
}
