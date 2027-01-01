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
//! Within ONE member the clauses run the EXPRESSION first for most members: the requirement
//! about the SHAPE of the value — the expression it must match — then the length FLOOR, the
//! length CEILING and every other requirement
//! ([`::service_common::validation_message::in_pattern_first_order`]). The framework's own walk
//! reports the expression it checked last. A value outside both is one refusal of two clauses
//! either way; only their order moves.
//!
//! WHICH order a member's own clauses run in is not derivable from the constraint classes nor
//! from the shape the member targets: this front door states an IDENTIFIER's bound ahead of its
//! expression and a free-text member's expression ahead of its bound, and two members declaring
//! the very same bound-and-expression pair can fall on either side. So the member a clause names
//! is the key, held here as data ([`LENGTH_BOUND_STATED_BEFORE_THE_EXPRESSION`] and
//! [`LENGTH_CEILING_STATED_BEFORE_THE_EXPRESSION`], whose members put only the CEILING ahead of
//! the expression and keep the floor behind it) with the
//! expression-first order as what every member not listed keeps; a member is listed only where
//! its OWN refusals are stated that way, and nothing is inferred from a neighbouring member.
//! None of the three orders is written here — all are the fleet's own
//! (`::service_common::validation_message::in_pattern_first_order`,
//! `in_length_bounds_first_order` and `in_length_ceiling_first_order`) — which makes this a GATE
//! on those orders rather than a second copy of any of them.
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
//! The clauses about ONE member: an EMPTY
//! policy is stated as outside its expression and then as too short
//! (`kms-create-key-policy-size-bounds#task#4`), and an EMPTY new name for a custom key store
//! likewise (`kms-update-custom-key-store-name-length-bound#task#3`) — while the members of
//! [`LENGTH_BOUND_STATED_BEFORE_THE_EXPRESSION`] are stated the other way round: an
//! EMPTY alias target is stated as too short and then as outside its expression
//! (`create-alias-target-key-id-length-limit#task#6`), an EMPTY policy name likewise
//! (`kms-get-key-policy-policy-name-length-bounds#task#5`) — while an
//! update whose CloudHSM cluster id is past its CEILING and outside the expression at once
//! states that ceiling and then the expression
//! (`update-custom-key-store-cluster-id-length-limit#task#3`), and one whose cluster id is
//! UNDER its FLOOR and outside the expression at once states the expression and then that
//! floor (`update-custom-key-store-cluster-id-bounds#task#1`), which is the third order.

use ::service_common::validation_message::{
    in_hashed_member_path_order, in_length_bounds_first_order, in_length_ceiling_first_order,
    in_pattern_first_order,
};
use smithy_server_runtime::{Refusal, Violation};

/// The members whose refusals state the `@length` BOUND clause BEFORE the `@pattern` clause the
/// same value broke, by the member a clause names the value at — the floor it fell under and the
/// ceiling it passed alike, since the order is the member's and not the bound's.
///
/// Every other member keeps the expression-first order this front door's other refusals carry.
const LENGTH_BOUND_STATED_BEFORE_THE_EXPRESSION: &[&str] = &["policyName", "targetKeyId"];

/// The members whose refusals state the `@length` CEILING clause BEFORE the `@pattern` clause
/// the same value broke and that member's `@length` FLOOR AFTER it — the mirror of the table
/// above, by the member a clause names the value at.
///
/// RECORDED: an update whose CloudHSM cluster id is past its ceiling and outside the
/// expression at once states that ceiling and then the expression, while one whose cluster id
/// is UNDER its floor and outside the expression at once states the expression and then the
/// floor — so neither of the other two orders answers for this member.
const LENGTH_CEILING_STATED_BEFORE_THE_EXPRESSION: &[&str] = &["cloudHsmClusterId"];

/// Whether the clauses about the value at `path` are stated with that member's `@length`
/// ceiling first and its floor last ([`LENGTH_CEILING_STATED_BEFORE_THE_EXPRESSION`]).
fn states_the_length_ceiling_first(path: &str) -> bool {
    let member = path.rsplit('.').next().unwrap_or(path);
    LENGTH_CEILING_STATED_BEFORE_THE_EXPRESSION.contains(&member)
}

/// Whether the clauses about the value at `path` are stated with that member's `@length` bounds
/// first.
///
/// The member is read as the validation path's LAST segment, so one member is stated the same
/// way wherever a request carries it — at the top level, inside a nested structure, or at a
/// list element's own index.
fn states_the_length_bounds_first(path: &str) -> bool {
    let member = path.rsplit('.').next().unwrap_or(path);
    LENGTH_BOUND_STATED_BEFORE_THE_EXPRESSION.contains(&member)
}

/// `violations` in the order this service states their clauses (see the module docs): the
/// members as the table holding them is walked, and within one member either the expression its
/// value has to match before the bounds that measure it, or — at a member of
/// [`LENGTH_BOUND_STATED_BEFORE_THE_EXPRESSION`] — the bound it broke before that expression, or
/// — at a member of [`LENGTH_CEILING_STATED_BEFORE_THE_EXPRESSION`] — the ceiling it passed
/// before that expression and the floor it fell under behind it.
///
/// All three orders are the shared derivations', called rather than restated, and the member
/// order is over the PATHS a refusal names, so a member the model gains needs nothing added here
/// unless its own refusals state a bound first.
pub(super) fn as_this_service_orders(violations: &[Violation]) -> Vec<Violation> {
    let by_member: Vec<Violation> = in_hashed_member_path_order(violations)
        .into_iter()
        .cloned()
        .collect();
    let expression_first = in_pattern_first_order(&by_member);
    if !by_member.iter().any(|violation| {
        states_the_length_bounds_first(&violation.path)
            || states_the_length_ceiling_first(&violation.path)
    }) {
        return expression_first.into_iter().cloned().collect();
    }
    // The listed members' clauses come from the OTHER orders, each computed once over the whole
    // refusal and then read for the member it is to state, so a listed member cannot be worded
    // differently from an unlisted one.
    let bounds_first = in_length_bounds_first_order(&by_member);
    let ceiling_first = in_length_ceiling_first_order(&by_member);
    let mut stated: Vec<Violation> = Vec::with_capacity(by_member.len());
    let mut grouped: Vec<&str> = Vec::new();
    for violation in expression_first {
        let ordered = if states_the_length_bounds_first(&violation.path) {
            &bounds_first
        } else if states_the_length_ceiling_first(&violation.path) {
            &ceiling_first
        } else {
            stated.push(violation.clone());
            continue;
        };
        // The whole member at its FIRST clause, in the order that member is stated in; its
        // later clauses were stated with it.
        if grouped.contains(&violation.path.as_str()) {
            continue;
        }
        grouped.push(violation.path.as_str());
        stated.extend(
            ordered
                .iter()
                .filter(|clause| clause.path == violation.path)
                .map(|clause| (*clause).clone()),
        );
    }
    stated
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

    /// Two requirements of ONE member are stated in that MEMBER's own order, whichever order the
    /// walk reached the two in: a member of the bounds-first table states either bound ahead of
    /// the expression, a member of the ceiling-first table states its CEILING ahead of the
    /// expression and its FLOOR behind it, and every other member states the expression ahead of
    /// both of its bounds.
    #[test]
    fn one_members_clauses_are_stated_in_that_members_order() {
        // (case, the member, the expression its clause quotes, whether the FLOOR leads the
        // expression, whether the CEILING leads it)
        let members: [(&str, &str, &str, bool, bool); 8] = [
            (
                "a cluster id",
                "cloudHsmClusterId",
                "cluster-[2-7a-zA-Z]{11,16}",
                false,
                true,
            ),
            ("a policy name", "policyName", r"[\w]+", true, true),
            (
                "an alias's target key",
                "targetKeyId",
                r"^\p{ASCII}+$",
                true,
                true,
            ),
            (
                "the key every operation names",
                "keyId",
                r"^\p{ASCII}+$",
                false,
                false,
            ),
            (
                "a re-encryption's source key",
                "sourceKeyId",
                r"^\p{ASCII}+$",
                false,
                false,
            ),
            (
                "a key store's new name",
                "newCustomKeyStoreName",
                "[ -~]+",
                false,
                false,
            ),
            (
                "the name a key store is created under",
                "customKeyStoreName",
                "[ -~]+",
                false,
                false,
            ),
            (
                "a key store's id",
                "customKeyStoreId",
                r"^\p{ASCII}+$",
                false,
                false,
            ),
        ];

        for (case, member, expression, floor_leads, ceiling_leads) in members {
            let pattern = broke(member, ViolationKind::Pattern(expression.to_string()));
            // Each bound the value may have broken: the floor and the ceiling, each on the side
            // of the expression that member's own order puts it.
            for (bound, broken, bound_leads) in [
                (
                    "the floor",
                    broke(member, ViolationKind::MinLength(1)),
                    floor_leads,
                ),
                (
                    "the ceiling",
                    broke(member, ViolationKind::MaxLength(24)),
                    ceiling_leads,
                ),
            ] {
                for reported in [
                    [broken.clone(), pattern.clone()],
                    [pattern.clone(), broken.clone()],
                ] {
                    let stated = as_this_service_orders(&reported);
                    let expected = if bound_leads {
                        vec![broken.message(), pattern.message()]
                    } else {
                        vec![pattern.message(), broken.message()]
                    };
                    assert_eq!(
                        stated
                            .iter()
                            .map(|violation| violation.message())
                            .collect::<Vec<String>>(),
                        expected,
                        "case {case:?} breaking {bound:?}: expected {expected:?}, got \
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
        // once, each member's clauses in that member's own order, and the members keep the
        // places the table gives them.
        let reported = [
            broke("targetKeyId", ViolationKind::MinLength(1)),
            broke(
                "targetKeyId",
                ViolationKind::Pattern(r"^\p{ASCII}+$".to_string()),
            ),
            broke("customKeyStoreId", ViolationKind::MaxLength(64)),
            broke(
                "customKeyStoreId",
                ViolationKind::Pattern(r"^\p{ASCII}+$".to_string()),
            ),
        ];
        let stated = as_this_service_orders(&reported);
        // (the member, whether its bound clause leads)
        for (member, bound_leads) in [("targetKeyId", true), ("customKeyStoreId", false)] {
            let of_member: Vec<&Violation> = stated
                .iter()
                .filter(|violation| violation.path == member)
                .collect();
            assert_eq!(
                matches!(of_member[0].kind, ViolationKind::Pattern(_)),
                !bound_leads,
                "case {member:?}: expected the bound clause to lead: {bound_leads}, got \
                 {stated:?}"
            );
            assert_eq!(
                matches!(of_member[1].kind, ViolationKind::Pattern(_)),
                bound_leads,
                "case {member:?}: expected the expression clause to follow: {bound_leads}, got \
                 {stated:?}"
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
