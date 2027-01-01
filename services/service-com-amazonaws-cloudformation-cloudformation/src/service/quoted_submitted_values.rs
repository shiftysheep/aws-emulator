// SPDX-License-Identifier: CC0-1.0

//! How much of the value it refused a constraint clause of this service QUOTES.
//!
//! ## The rule
//!
//! An AWS constraint message is BUILT FROM THE REQUEST — `1 validation error detected: Value
//! '<value>' at '<member>' failed to satisfy constraint: <requirement>` — so the value it
//! echoes is the value the caller sent, which is the one place the refusal reports the
//! offending input back. The framework's own constraint walk elides a long value into that
//! clause at a flat ceiling sized for the members most models declare
//! (`vendor/smithy-schema-server/src/constraints.rs`, [`SHARED_QUOTED_VALUE_BYTES`]), so a
//! member whose own declared maximum is ABOVE that ceiling is refused with a clause quoting a
//! prefix nobody submitted: every value such a member can be refused the maximum for is longer
//! than the shared ceiling keeps.
//!
//! So a clause stating a maximum LENGTH above that ceiling quotes the submitted value WHOLE,
//! under this service's own per-clause ceiling ([`LARGEST_QUOTED_VALUE_BYTES`]) rather than the
//! shared default — which is what
//! [`::service_common::validation::refusing_violations_with_lists_quoting_up_to`] exists for.
//! WHICH members those are is read off the clause itself, which carries the maximum the model
//! declares for the member it is about, so no member of this model is named here and one the
//! model gains needs no row: the `TemplateURL` every operation that takes a template by
//! reference carries (`@length(1..5120)`,
//! `smithy_query(query="shape",shape="TemplateURL")`), the `StackPolicyURL` and
//! `StackPolicyDuringUpdateURL` a stack policy is submitted by reference as
//! (`@length(1..5120)`), the `StackPolicyBody` and `StackPolicyDuringUpdateBody` it is
//! submitted by value as (`@length(1..16384)`), the `SchemaHandlerPackage` an extension's
//! package is addressed by (`@length(1..4096)`) and the `PolicyDocument` a type policy is
//! stated in (`@length(1..8192)`) among them. Both ceilings are constants of this service and
//! not functions of the request, so no response is sized by the request.
//!
//! Nothing else about the refusal changes: the violations are the framework's own walk's, over
//! the same built input, so this cannot refuse a request the framework would accept; the member
//! paths, the clause order and every requirement are the framework's, restated only where this
//! service states one in its own words ([`super::as_the_service_states_them`]); and the code is
//! the one code its Query API publishes for a refused request.
//!
//! ## Where it is applied
//!
//! Off the ONE collecting walk this service already makes per request
//! ([`super::list_element_refusals`]), which states this ceiling for it: the two choices a
//! service makes about a clause's value half — how much of one value it quotes, and whether a
//! clause stated at a LIST member quotes the whole list — are read out of the same walk rather
//! than out of two.

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::smithy_server_runtime::Refused;

use super::VALIDATION_REFUSAL_CODE;

/// The largest single value one clause of this service quotes.
///
/// Stated by the SERVICE because this model declares members above the shared default: a
/// template or a stack policy submitted by reference may be 5,120 bytes and one submitted by
/// value 16,384, and a value refused FOR being past such a maximum is longer still, so the
/// ceiling sits a bounded multiple above the largest of those maxima rather than at it — a
/// template, a policy or a package location refused for its length is quoted whole, as the
/// clause echoes it. A constant, so the refusal's size does not follow the request's; a member
/// the model declares ABOVE this ceiling (an extension's configuration document) is quoted up
/// to it, bounded exactly as the shared default bounds a value past its own ceiling.
pub const LARGEST_QUOTED_VALUE_BYTES: usize = 32 * 1024;

/// How much of one value the SHARED per-clause ceiling keeps.
///
/// Source: the framework's own constraint walk (`MAX_ECHOED_VALUE` in
/// `vendor/smithy-schema-server/src/constraints.rs`), the flat ceiling sized for the members
/// most models declare. A clause whose member is declared no longer than this is quoted the
/// same either way, so the reading below is about the members declared past it.
const SHARED_QUOTED_VALUE_BYTES: i64 = 256;

/// Whether `violation` is a clause whose member the model declares longer than the value the
/// SHARED ceiling keeps — the clause whose echo this service therefore states itself.
///
/// Read off the clause: a maximum-length requirement carries the maximum the model declares for
/// the member it is about, so this asks the MODEL rather than a table of member names.
fn states_a_maximum_past_the_shared_ceiling(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MaxLength(max) if max > SHARED_QUOTED_VALUE_BYTES)
}

/// The refusal this service states over `violations`, or `None` when none of them is about a
/// member whose value the shared ceiling would elide — which leaves the framework's own answer,
/// and this service's other wordings of it, exactly as they are.
///
/// The violations are handed in already collected under [`LARGEST_QUOTED_VALUE_BYTES`], so the
/// sentence is the framework's own envelope over them and only the ECHO inside it is longer
/// than the shared default would have made it.
pub fn stated(violations: &[Violation]) -> Option<Refused> {
    if !violations
        .iter()
        .any(states_a_maximum_past_the_shared_ceiling)
    {
        return None;
    }
    let stated = super::as_the_service_states_them(violations);
    Some(Refused {
        // The one code this service's Query API publishes for a refused request, restated
        // because a chosen refusal carries both halves.
        code: VALIDATION_REFUSAL_CODE.to_string(),
        message: ::aws_smithy_schema_server::envelope(&stated)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One clause, as the collecting walk reports it.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: a clause stating a maximum LENGTH above the value the shared ceiling keeps is
    /// stated by this service, whatever member it is about and whichever requirement the other
    /// clauses of the same refusal state; every other clause keeps the framework's own answer.
    ///
    /// The rows differ along the requirement, along the declared maximum (each published
    /// maximum of a member a caller sizes, the shared ceiling itself and one past it) and along
    /// the member the clause is about.
    #[test]
    fn a_maximum_above_the_shared_ceiling_is_stated_by_this_service() {
        // (case, the clause, whether this service states the refusal)
        let rows: [(&str, Violation, bool); 9] = [
            (
                "a template submitted by reference, past its maximum",
                violation("templateURL", ViolationKind::MaxLength(5120), "https://x"),
                true,
            ),
            (
                "a stack policy submitted by reference, past its maximum",
                violation("stackPolicyURL", ViolationKind::MaxLength(5120), "https://x"),
                true,
            ),
            (
                "a stack policy submitted during an update, past its maximum",
                violation(
                    "stackPolicyDuringUpdateURL",
                    ViolationKind::MaxLength(5120),
                    "https://x",
                ),
                true,
            ),
            (
                "a stack policy submitted by value, past its maximum",
                violation("stackPolicyBody", ViolationKind::MaxLength(16384), "{}"),
                true,
            ),
            (
                "an extension package location, past its maximum",
                violation(
                    "schemaHandlerPackage",
                    ViolationKind::MaxLength(4096),
                    "s3://b/k",
                ),
                true,
            ),
            (
                "one byte past the shared ceiling",
                violation("policyDocument", ViolationKind::MaxLength(257), "{}"),
                true,
            ),
            (
                "a member declared exactly at the shared ceiling",
                violation("configurationAlias", ViolationKind::MaxLength(256), "alias"),
                false,
            ),
            (
                "a member declared under the shared ceiling",
                violation("clientRequestToken", ViolationKind::MaxLength(128), "token"),
                false,
            ),
            (
                "a clause stating no maximum at all",
                violation(
                    "roleARN",
                    ViolationKind::MinLength(20),
                    "arn:aws:iam::123456789012:role/r",
                ),
                false,
            ),
        ];
        for (case, clause, states) in rows {
            let refused = stated(::std::slice::from_ref(&clause));
            assert_eq!(
                refused.is_some(),
                states,
                "case {case:?}: expected this service to state the refusal = {states}, got \
                 {refused:?}"
            );
            if let Some(refused) = refused {
                assert_eq!(
                    refused.code, VALIDATION_REFUSAL_CODE,
                    "case {case:?}: expected the code this API publishes for a refused request, \
                     got {:?}",
                    refused.code
                );
                assert!(
                    refused.message.contains(&clause.path),
                    "case {case:?}: expected the clause to name {:?}, got {:?}",
                    clause.path,
                    refused.message
                );
            }
        }
    }

    /// RULE: one clause past the shared ceiling is enough for this service to state the whole
    /// refusal, and the sentence it states carries every clause the walk reported, in order.
    #[test]
    fn a_refusal_with_one_such_clause_states_them_all() {
        let clauses = vec![
            violation(
                "clientRequestToken",
                ViolationKind::MaxLength(128),
                "a-token",
            ),
            violation("stackPolicyURL", ViolationKind::MaxLength(5120), "https://x"),
        ];
        let refused = stated(&clauses).expect("case \"two clauses, one of them past the ceiling\"");
        for clause in &clauses {
            assert!(
                refused.message.contains(&clause.path),
                "case \"two clauses, one of them past the ceiling\": expected the sentence to \
                 carry {:?}, got {:?}",
                clause.path,
                refused.message
            );
        }
    }
}
