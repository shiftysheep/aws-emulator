// SPDX-License-Identifier: CC0-1.0

//! The ORDER a constraint refusal of this service states its clauses in.
//!
//! # The rule
//!
//! A request breaking the constraints of more than one member is refused with ONE message
//! counting every clause it states (`N validation errors detected: <clause>; <clause>`), and
//! the order those clauses are stated in is not the order the request was read: this front
//! door collects what it found per MEMBER in a hash table keyed on the member path, and
//! states the table as it walks it — ascending bucket of the path's own string hash
//! ([`::service_common::validation_message::in_hashed_member_path_order`], the tree's one
//! derivation of that order and of the table's width).
//!
//! The framework's own walk reports violations in the order it REACHED them, which is the
//! input shape's member order — a fact about the model rather than about the request — so a
//! refusal naming two members reads in a different order there. The bucket is computed from
//! the member path alone, so the order belongs to the PATHS a refusal names: it needs no row
//! per operation, and a member the model gains needs nothing added here.
//!
//! Within ONE member the clauses run the EXPRESSION first: the requirement about the SHAPE of
//! the value — the expression it must match — then the length FLOOR, the length CEILING and
//! every other requirement
//! ([`::service_common::validation_message::in_pattern_first_order`]). The expression is the
//! shape of the value and every bound is a measure OF it, so a value outside both the
//! expression and a bound is stated as the wrong shape first; the framework's own walk reports
//! the expression it checked last. A value outside both is one refusal of two clauses either
//! way; only their order moves.
//!
//! The order is STABLE, so two clauses neither key separates keep the order the framework's
//! walk collected them in. Nothing else moves either: each clause, its member path, its
//! echoed value and its requirement all keep coming from the one place that writes them, so
//! a service that takes this cannot word a constraint differently from one that does not.
//!
//! # Evidence
//!
//! The refusals of this service recorded naming more than one clause, in the
//! `simparity-wire-aws-v1` corpus: an import whose token is longer than its blob admits AND
//! whose expiration model is outside its value set states `expirationModel` first
//! (`kms-import-key-material-import-token-length-bound#task#4`), a custom-key-store update
//! whose new name is longer than the member admits AND whose connectivity is outside its
//! value set states `xksProxyConnectivity` first
//! (`kms-update-custom-key-store-name-length-bound#task#2`) — neither the model's member
//! order nor the paths sorted, and both the order this table is walked in.
//!
//! The clauses about ONE member, every one of them the expression ahead of the bound: an EMPTY
//! policy is stated as outside its expression and then as too short
//! (`kms-create-key-policy-size-bounds#task#4`), and an update carrying an EMPTY new name for a
//! key store likewise (`kms-update-custom-key-store-name-length-bound#task#3`).

use ::service_common::validation_message::{in_hashed_member_path_order, in_pattern_first_order};
use smithy_server_runtime::{Refusal, Violation};

/// `violations` in the order this service states their clauses (see the module docs): the
/// members as the table holding them is walked, and within one member the expression its value
/// has to match before the bounds that measure it.
///
/// Both orders are the shared derivations', called rather than restated, and neither is
/// keyed to a member or an operation: the member order is over the PATHS a refusal names and
/// the order inside one member is over the CLASS of each requirement, so a member the model
/// gains needs nothing added here.
pub(super) fn as_this_service_orders(violations: &[Violation]) -> Vec<Violation> {
    let by_member: Vec<Violation> = in_hashed_member_path_order(violations)
        .into_iter()
        .cloned()
        .collect();
    in_pattern_first_order(&by_member)
        .into_iter()
        .cloned()
        .collect()
}

/// `refusal` with its clauses in the order this service states them, and a refusal that
/// carries no violations — an authentication outcome — returned as it came.
pub(super) fn as_this_service_orders_refusal(refusal: &Refusal) -> Refusal {
    match refusal {
        Refusal::Invalid(violations) => Refusal::Invalid(as_this_service_orders(violations)),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// One violation of `member`, of the class `kind`.
    fn broke(member: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: member.to_string(),
            kind,
            value: Some("a submitted value".to_string()),
            sensitive: false,
        }
    }

    /// The member paths a refusal states its clauses at, in order.
    fn paths(violations: &[Violation]) -> Vec<&str> {
        violations
            .iter()
            .map(|violation| violation.path.as_str())
            .collect()
    }

    /// Both refusals of this service recorded naming two members state the member the
    /// table holds first, whichever order the walk reached the two in.
    #[test]
    fn two_members_are_stated_in_the_order_the_table_holds_them() {
        // (case, the paths as the walk reached them, the paths as the refusal states them)
        let cases: [(&str, [&str; 2], [&str; 2]); 2] = [
            (
                "an import's token length and expiration model",
                ["importToken", "expirationModel"],
                ["expirationModel", "importToken"],
            ),
            (
                "a key store update's new name and connectivity",
                ["newCustomKeyStoreName", "xksProxyConnectivity"],
                ["xksProxyConnectivity", "newCustomKeyStoreName"],
            ),
        ];

        for (case, reached, expected) in cases {
            for presented in [reached, [reached[1], reached[0]]] {
                let reported = [
                    broke(presented[0], ViolationKind::MaxLength(8)),
                    broke(
                        presented[1],
                        ViolationKind::EnumValue(vec!["A".to_string(), "B".to_string()]),
                    ),
                ];
                let stated = as_this_service_orders(&reported);
                assert_eq!(
                    paths(&stated),
                    expected.to_vec(),
                    "case {case:?}: presented as {presented:?}: expected {expected:?}, got \
                     {:?}",
                    paths(&stated)
                );
            }
        }
    }

    /// Two requirements of ONE member are stated with the EXPRESSION the value was measured
    /// for ahead of the bound it broke, whichever bound that was and whichever order the walk
    /// reached the two in — at every member, which is what shows the order is over the class
    /// of the requirement and not over the member.
    #[test]
    fn one_members_expression_is_stated_before_its_bound() {
        // (case, the member, the expression its clause quotes)
        let members: [(&str, &str, &str); 8] = [
            (
                "a cluster id",
                "cloudHsmClusterId",
                "cluster-[2-7a-zA-Z]{11,16}",
            ),
            ("a policy name", "policyName", r"[\w]+"),
            ("an alias's target key", "targetKeyId", r"^\p{ASCII}+$"),
            ("the key every operation names", "keyId", r"^\p{ASCII}+$"),
            (
                "a re-encryption's source key",
                "sourceKeyId",
                r"^\p{ASCII}+$",
            ),
            (
                "a key store's new name",
                "newCustomKeyStoreName",
                "[ -~]+",
            ),
            (
                "the name a key store is created under",
                "customKeyStoreName",
                "[ -~]+",
            ),
            ("a key store's id", "customKeyStoreId", r"^\p{ASCII}+$"),
        ];

        for (case, member, expression) in members {
            let pattern = broke(member, ViolationKind::Pattern(expression.to_string()));
            // Each bound the value may have broken: the floor and the ceiling, each stated
            // behind the expression.
            for (bound, broken) in [
                ("the floor", broke(member, ViolationKind::MinLength(1))),
                ("the ceiling", broke(member, ViolationKind::MaxLength(24))),
            ] {
                for reported in [
                    [broken.clone(), pattern.clone()],
                    [pattern.clone(), broken.clone()],
                ] {
                    let stated = as_this_service_orders(&reported);
                    assert_eq!(
                        stated
                            .iter()
                            .map(|violation| violation.message())
                            .collect::<Vec<String>>(),
                        vec![pattern.message(), broken.message()],
                        "case {case:?} breaking {bound:?}: expected the expression first, got \
                         {stated:?}"
                    );
                }
            }
        }

        // Two bounds of one member are stated floor then ceiling, which is the order the
        // walk collected them in.
        let bounds = [
            broke("newCustomKeyStoreName", ViolationKind::MinLength(1)),
            broke("newCustomKeyStoreName", ViolationKind::MaxLength(256)),
        ];
        assert_eq!(
            as_this_service_orders(&bounds)
                .iter()
                .map(|violation| violation.message())
                .collect::<Vec<String>>(),
            bounds
                .iter()
                .map(|violation| violation.message())
                .collect::<Vec<String>>(),
            "two bounds of one member must be stated floor first"
        );
    }

    /// Every other requirement stays BEHIND the expression as well, and the members themselves
    /// stay where the table holds them — so taking this order changes nothing else about a
    /// refusal naming several members.
    #[test]
    fn only_the_expression_moves_ahead_of_the_other_requirements() {
        let pattern = broke(
            "keyId",
            ViolationKind::Pattern(r"^\p{ASCII}+$".to_string()),
        );
        let valued = broke(
            "keyId",
            ViolationKind::EnumValue(vec!["A".to_string(), "B".to_string()]),
        );
        let stated = as_this_service_orders(&[valued.clone(), pattern.clone()]);
        assert_eq!(
            stated
                .iter()
                .map(|violation| violation.message())
                .collect::<Vec<String>>(),
            vec![pattern.message(), valued.message()],
            "expected a value set to stay behind the expression, got {stated:?}"
        );

        // Two members, each breaking a bound and its expression: every clause is stated
        // once, each member's expression ahead of its bound, and the members keep the places
        // the table gives them.
        let reported = [
            broke("policyName", ViolationKind::MinLength(1)),
            broke("policyName", ViolationKind::Pattern(r"[\w]+".to_string())),
            broke("cloudHsmClusterId", ViolationKind::MaxLength(24)),
            broke(
                "cloudHsmClusterId",
                ViolationKind::Pattern("cluster-[2-7a-zA-Z]{11,16}".to_string()),
            ),
        ];
        let stated = as_this_service_orders(&reported);
        for member in ["policyName", "cloudHsmClusterId"] {
            let of_member: Vec<&Violation> = stated
                .iter()
                .filter(|violation| violation.path == member)
                .collect();
            assert!(
                matches!(of_member[0].kind, ViolationKind::Pattern(_)),
                "case {member:?}: expected the expression clause first, got {stated:?}"
            );
            assert!(
                !matches!(of_member[1].kind, ViolationKind::Pattern(_)),
                "case {member:?}: expected the bound clause second, got {stated:?}"
            );
        }
        assert_eq!(
            stated.len(),
            reported.len(),
            "every clause must be stated exactly once, got {stated:?}"
        );
    }

    /// A refusal with no violations at all is not a constraint refusal and is untouched.
    #[test]
    fn a_refusal_with_no_violations_is_untouched() {
        assert_eq!(
            as_this_service_orders_refusal(&Refusal::Unauthenticated),
            Refusal::Unauthenticated,
            "an authentication refusal must come back as it came"
        );
    }
}
