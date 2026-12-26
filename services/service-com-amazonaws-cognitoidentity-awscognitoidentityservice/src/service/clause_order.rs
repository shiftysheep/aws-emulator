// SPDX-License-Identifier: CC0-1.0

//! The ORDER one constraint refusal states the clauses of ONE member in.
//!
//! One value can break two requirements of the member carrying it at once — a `@length` bound
//! and the `@pattern` beside it — and the refusal then carries a clause about each, joined in
//! one counted envelope ([`super::validation`] owns the words, this module owns only their
//! order).
//!
//! Which of the two comes FIRST is a property of the OPERATION that was called TOGETHER WITH
//! the member the clause names, and of neither the constraint classes nor the shape that
//! member targets: this endpoint's recorded refusals of an EMPTY value are ordered both ways —
//! a pool's developer-provider name is reported as under its floor and then as outside its
//! expression, while a lookup's page token is reported as outside its expression and then as
//! under its floor — though `DeveloperProviderName` and `PaginationKey` each declare the same
//! two constraint classes
//! (`smithy_query(query="shape",shape="DeveloperProviderName,PaginationKey")`).
//!
//! So the operation a request named and the member a clause names are the key, held here as
//! data ([`EXPRESSION_STATED_BEFORE_THE_BOUNDS`]) with the floor-first order as what every
//! pair not listed keeps. A pair is listed only where its OWN refusals are recorded
//! expression-first; nothing is inferred from a neighbouring operation or a neighbouring
//! member, and a key that explains both orders from the model would replace this table rather
//! than extend it.
//!
//! Neither order is written here: both are the tree's own
//! (`service_common::validation_message::in_pattern_first_order` and
//! `in_length_floor_first_order`), so a listed pair cannot word a clause differently from an
//! unlisted one — only the order of the clauses differs.

use ::service_common::validation_message::{in_length_floor_first_order, in_pattern_first_order};
use smithy_server_runtime::Violation;

/// One member of one operation whose recorded refusals state that member's `@pattern` clause
/// BEFORE the `@length` clause the same value broke.
#[derive(Debug)]
struct ExpressionFirst {
    /// The operation, as the model names it and the routing table keys it.
    operation: &'static str,
    /// The member, as a validation path's last segment spells it (lowerCamel), so a member
    /// reached inside a collection is matched by the member it is whatever position it sat at.
    member: &'static str,
}

/// Every member of every operation whose recorded refusals state that member's `@pattern`
/// clause BEFORE the `@length` clause the same value broke.
///
/// Each row is one recorded refusal of an EMPTY value: the lookup of a developer identity,
/// whose refusal of an empty `NextToken` states the expression `PaginationKey` declares and
/// then its floor of 1; the setting of a pool's roles, whose refusal of an empty rule `Claim`
/// states the expression `ClaimName` declares and then ITS floor of 1; the resolution of an
/// identity, whose refusals of an empty `AccountId` and of an empty `IdentityPoolId` each
/// state the expression that member declares and then its floor; the merge and the unlink of
/// a developer identity, each stating the
/// expression `DeveloperProviderName` declares ahead of its floor; the update of a pool,
/// stating the expression `IdentityPoolName` declares ahead of its floor; and the credential
/// exchange, whose refusal of an empty `IdentityId` states the expression `IdentityId` declares
/// and then its floor of 1.
///
/// Every other member of every other operation states the floor first, which is what this
/// endpoint's other recorded refusals carry — the CREATE of a pool with an empty
/// `DeveloperProviderName` among them, which is why the pair and not the member is the key:
/// the same shape is recorded both ways on two operations.
const EXPRESSION_STATED_BEFORE_THE_BOUNDS: &[ExpressionFirst] = &[
    ExpressionFirst {
        operation: "LookupDeveloperIdentity",
        member: "nextToken",
    },
    ExpressionFirst {
        operation: "SetIdentityPoolRoles",
        member: "claim",
    },
    ExpressionFirst {
        operation: "GetId",
        member: "accountId",
    },
    ExpressionFirst {
        operation: "GetId",
        member: "identityPoolId",
    },
    ExpressionFirst {
        operation: "MergeDeveloperIdentities",
        member: "developerProviderName",
    },
    ExpressionFirst {
        operation: "UnlinkDeveloperIdentity",
        member: "developerProviderName",
    },
    ExpressionFirst {
        operation: "UpdateIdentityPool",
        member: "identityPoolName",
    },
    ExpressionFirst {
        operation: "GetCredentialsForIdentity",
        member: "identityId",
    },
];

/// The member a validation path names: its LAST segment, so a member at any depth is decided
/// by the member it is rather than by the position it sat at.
fn member_of(path: &str) -> &str {
    path.split('.').next_back().unwrap_or(path)
}

/// Whether a refusal of `operation` states the expression clause of the member at `path` ahead
/// of the bounds the same value broke.
fn states_the_expression_first(operation: &str, path: &str) -> bool {
    let member = member_of(path);
    EXPRESSION_STATED_BEFORE_THE_BOUNDS
        .iter()
        .any(|listed| listed.operation == operation && listed.member == member)
}

/// `violations` in the order one refusal of `operation` states them: within one member the
/// expression ahead of every other requirement on the pairs recorded that way, and the
/// `@length` floor ahead of the expression with everything else behind it on every other pair.
///
/// Both readings state the MEMBERS in the order the walk first reported each and keep one
/// member's clauses together, so the two agree on which member each position belongs to, and a
/// position is answered from the reading its own member takes. A refusal the framework made
/// before any operation was resolved names none, and is stated in the floor-first order every
/// unlisted pair takes.
#[must_use]
pub(super) fn in_recorded_clause_order<'v>(
    operation: &str,
    violations: &'v [Violation],
) -> Vec<&'v Violation> {
    let expression_first = in_pattern_first_order(violations);
    let floor_first = in_length_floor_first_order(violations);
    expression_first
        .iter()
        .zip(floor_first.iter())
        .map(|(stated_expression_first, stated_floor_first)| {
            if states_the_expression_first(operation, &stated_expression_first.path) {
                *stated_expression_first
            } else {
                *stated_floor_first
            }
        })
        .collect()
}

/// The operation named for a refusal the framework raised before any operation was resolved,
/// which no pair of the table above can match.
pub(super) const REFUSED_BEFORE_AN_OPERATION_WAS_RESOLVED: &str = "";

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_schema_server::constraints::ViolationKind;

    /// A violation of the length FLOOR of `path`.
    fn floor(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MinLength(1),
            value: Some(String::new()),
            sensitive: false,
        }
    }

    /// A violation of the length CEILING of `path`.
    fn ceiling(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(128),
            value: Some("over long".to_string()),
            sensitive: false,
        }
    }

    /// A violation of the expression of `path`.
    fn expression(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern(r"^[\w._-]+$".to_string()),
            value: Some(String::new()),
            sensitive: false,
        }
    }

    /// The member path and whether the clause is the expression's, for each clause in the
    /// order stated.
    fn stated(violations: &[&Violation]) -> Vec<(String, bool)> {
        violations
            .iter()
            .map(|violation| {
                (
                    violation.path.clone(),
                    matches!(violation.kind, ViolationKind::Pattern(_)),
                )
            })
            .collect()
    }

    /// One row: the case, the operation, the clauses as collected, and the paths with their
    /// constraint classes in the order stated.
    type Row = (
        &'static str,
        &'static str,
        Vec<Violation>,
        Vec<(&'static str, bool)>,
    );

    /// RULE: the recorded operation/member pair states that member's expression clause ahead of
    /// every other requirement on it; every other pair states the length floor first; and the
    /// members themselves stay where the walk reported them.
    #[test]
    fn only_a_recorded_operation_and_member_states_the_expression_clause_first() {
        let rows: Vec<Row> = vec![
            (
                "an empty page token on the developer-identity lookup: the expression leads",
                "LookupDeveloperIdentity",
                vec![floor("nextToken"), expression("nextToken")],
                vec![("nextToken", true), ("nextToken", false)],
            ),
            (
                "the same member and value on the identity listing: the floor leads, the pair \
                 being what is recorded and not the member",
                "ListIdentities",
                vec![floor("nextToken"), expression("nextToken")],
                vec![("nextToken", false), ("nextToken", true)],
            ),
            (
                "an empty developer provider on the create of a pool: the floor leads",
                "CreateIdentityPool",
                vec![floor("developerProviderName"), expression("developerProviderName")],
                vec![
                    ("developerProviderName", false),
                    ("developerProviderName", true),
                ],
            ),
            (
                "the SAME member on the MERGE of a developer identity: the expression leads, \
                 the pair being what is recorded and not the shape",
                "MergeDeveloperIdentities",
                vec![floor("developerProviderName"), expression("developerProviderName")],
                vec![
                    ("developerProviderName", true),
                    ("developerProviderName", false),
                ],
            ),
            (
                "the same member on the unlink of a developer identity: the expression leads",
                "UnlinkDeveloperIdentity",
                vec![floor("developerProviderName"), expression("developerProviderName")],
                vec![
                    ("developerProviderName", true),
                    ("developerProviderName", false),
                ],
            ),
            (
                "an empty account id on the identity resolution: the expression leads",
                "GetId",
                vec![floor("accountId"), expression("accountId")],
                vec![("accountId", true), ("accountId", false)],
            ),
            (
                "an empty pool id on the identity resolution: the expression leads",
                "GetId",
                vec![floor("identityPoolId"), expression("identityPoolId")],
                vec![("identityPoolId", true), ("identityPoolId", false)],
            ),
            (
                "an empty pool name on the UPDATE of a pool: the expression leads",
                "UpdateIdentityPool",
                vec![floor("identityPoolName"), expression("identityPoolName")],
                vec![("identityPoolName", true), ("identityPoolName", false)],
            ),
            (
                "an empty identity id on the credential exchange: the expression leads",
                "GetCredentialsForIdentity",
                vec![floor("identityId"), expression("identityId")],
                vec![("identityId", true), ("identityId", false)],
            ),
            (
                "the same member on the DESCRIBE of an identity: the floor leads, the pair being \
                 what is recorded and not the member",
                "DescribeIdentity",
                vec![floor("identityId"), expression("identityId")],
                vec![("identityId", false), ("identityId", true)],
            ),
            (
                "the same member on the CREATE of a pool: the floor leads",
                "CreateIdentityPool",
                vec![floor("identityPoolName"), expression("identityPoolName")],
                vec![("identityPoolName", false), ("identityPoolName", true)],
            ),
            (
                "ANOTHER member of the operation whose page token leads with its expression: \
                 the floor leads",
                "LookupDeveloperIdentity",
                vec![floor("identityPoolId"), expression("identityPoolId")],
                vec![("identityPoolId", false), ("identityPoolId", true)],
            ),
            (
                "a value past its ceiling on the recorded pair: the expression leads too",
                "LookupDeveloperIdentity",
                vec![ceiling("nextToken"), expression("nextToken")],
                vec![("nextToken", true), ("nextToken", false)],
            ),
            (
                "a value past its ceiling on an unlisted pair: the expression leads there as \
                 well, the floor being the only requirement stated ahead of it",
                "CreateIdentityPool",
                vec![
                    ceiling("developerProviderName"),
                    expression("developerProviderName"),
                ],
                vec![
                    ("developerProviderName", true),
                    ("developerProviderName", false),
                ],
            ),
            (
                "clauses already collected expression-first on the recorded pair: unchanged",
                "LookupDeveloperIdentity",
                vec![expression("nextToken"), floor("nextToken")],
                vec![("nextToken", true), ("nextToken", false)],
            ),
            (
                "the recorded member beside an unlisted one of the same operation: each in its \
                 own order, where the walk found it",
                "LookupDeveloperIdentity",
                vec![
                    floor("identityPoolId"),
                    expression("identityPoolId"),
                    floor("nextToken"),
                    expression("nextToken"),
                ],
                vec![
                    ("identityPoolId", false),
                    ("identityPoolId", true),
                    ("nextToken", true),
                    ("nextToken", false),
                ],
            ),
            (
                "a refusal raised before any operation was resolved: the floor leads",
                REFUSED_BEFORE_AN_OPERATION_WAS_RESOLVED,
                vec![floor("nextToken"), expression("nextToken")],
                vec![("nextToken", false), ("nextToken", true)],
            ),
            (
                "one clause alone: nothing to order",
                "LookupDeveloperIdentity",
                vec![floor("nextToken")],
                vec![("nextToken", false)],
            ),
        ];

        for (case, operation, collected, expected) in rows {
            let actual = stated(&in_recorded_clause_order(operation, &collected));
            let expected: Vec<(String, bool)> = expected
                .into_iter()
                .map(|(path, pattern)| (path.to_string(), pattern))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
