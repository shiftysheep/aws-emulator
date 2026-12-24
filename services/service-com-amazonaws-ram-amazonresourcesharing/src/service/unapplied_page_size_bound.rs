// SPDX-License-Identifier: CC0-1.0

//! The page-size range a resource-policy read does not apply.
//!
//! # The rule
//!
//! `GetResourcePolicies$maxResults` targets `MaxResults`, whose declared range is 1..500
//! (`smithy_query(query="operation",operation="GetResourcePolicies")`), and recorded
//! behaviour shows this read ANSWERING a request that asks for more than the declared maximum
//! and one that asks for less than the declared minimum: the range documents the page this
//! read builds, not a value the request may not carry. So such a request is served with the
//! page the SERVICE sizes ([`crate::state::page_size`], which holds every page it builds
//! inside that same range), and is judged by what it actually names — the resource ARNs it is
//! about, classified before any page is built, so an ARN of a type this service cannot share
//! is reported as the malformed ARN it is rather than pre-empted by a page-size clause.
//!
//! Only that one member of that one operation goes unapplied here: every other member of this
//! read, and the same member of every other operation, keeps the refusal the constraint walk
//! raises for it, because nothing recorded shows those served — and this service's model
//! carries a modelled error for a page size one read DOES police
//! (`GetResourceShareInvitations`' `InvalidMaxResultsException`).
//!
//! The seam this needs — serving a request past the walk that would have refused it — is
//! [`super::served_past_the_walk`].

use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::{Violation, ViolationKind};

/// The member this read asks for a page size in, as the model declares it
/// (`GetResourcePoliciesRequest$maxResults`).
const PAGE_SIZE_MEMBER: &str = "maxResults";

/// Whether `violation` is the one requirement this read does not apply: a page size outside
/// the declared range of its own `maxResults`.
///
/// Keyed on the member path, the CLASS of violation and the bound it names, so every other
/// requirement of this request keeps the walk's refusal. The bounds are compared against the
/// range this service sizes its pages inside, so a model whose range moves no longer matches
/// and the walk's refusal returns.
pub(super) fn unapplied_page_size_bound(violation: &Violation) -> bool {
    if violation.path != path::member(PAGE_SIZE_MEMBER) {
        return false;
    }
    match &violation.kind {
        ViolationKind::MaxValue(stated) => *stated == crate::state::MAX_PAGE_SIZE.to_string(),
        ViolationKind::MinValue(stated) => *stated == crate::state::MIN_PAGE_SIZE.to_string(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` of class `kind`, as the walk builds one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("501".to_string()),
            sensitive: false,
        }
    }

    /// The declared maximum of the page size, as the walk states it.
    fn declared_maximum() -> ViolationKind {
        ViolationKind::MaxValue(crate::state::MAX_PAGE_SIZE.to_string())
    }

    /// The declared minimum of the page size, as the walk states it.
    fn declared_minimum() -> ViolationKind {
        ViolationKind::MinValue(crate::state::MIN_PAGE_SIZE.to_string())
    }

    /// RULE: only a page size outside the declared range of this read's own `maxResults` is
    /// unapplied; a bound this service does not size its pages by, the same bound reported
    /// for another member, and every other class of requirement keep the walk's own refusal.
    #[test]
    fn only_a_page_size_outside_the_declared_range_is_unapplied() {
        let cases: Vec<(&str, Violation, bool)> = vec![
            (
                "a page size past the declared maximum",
                violation(PAGE_SIZE_MEMBER, declared_maximum()),
                true,
            ),
            (
                "a page size below the declared minimum",
                violation(PAGE_SIZE_MEMBER, declared_minimum()),
                true,
            ),
            (
                "a maximum this service does not size its pages to",
                violation(PAGE_SIZE_MEMBER, ViolationKind::MaxValue("50".to_string())),
                false,
            ),
            (
                "a minimum this service does not size its pages to",
                violation(PAGE_SIZE_MEMBER, ViolationKind::MinValue("10".to_string())),
                false,
            ),
            (
                "the same bound reported for another member",
                violation("permissionVersion", declared_maximum()),
                false,
            ),
            (
                "a required member the request left out",
                violation("resourceArns", ViolationKind::MissingRequiredMember),
                false,
            ),
            (
                "a value set of some other member of this request",
                violation(
                    "resourceOwner",
                    ViolationKind::EnumValue(vec!["SELF".to_string()]),
                ),
                false,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = unapplied_page_size_bound(violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected unapplied_page_size_bound == {expected}, got {actual}"
            );
        }
    }
}
