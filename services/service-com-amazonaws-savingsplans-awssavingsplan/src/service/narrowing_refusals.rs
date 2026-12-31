// SPDX-License-Identifier: CC0-1.0

//! A value one of the two PLAN searches cannot narrow by, refused the way those two
//! searches refuse it: in their own words, naming no request path and no constraint.
//!
//! ## The rule
//!
//! `DescribeSavingsPlans` and `DescribeSavingsPlanRates` resolve the dimension a
//! `filters[].name` (and, for the plan search, a `states[]` entry) names against the
//! attributes they can narrow by, and a name they cannot resolve is refused by that
//! resolution rather than by the constraint walk in front of them. The refusal is
//! therefore a sentence of the SERVICE's: one prose message, stated whole, with no
//! `N validation error(s) detected` count, no member path and no requirement clause —
//! the parts of a constraint clause a caller would otherwise parse. The status
//! and the code are unchanged (400 `ValidationException`, which is what both searches
//! model and what the framework already answers); only the words are the searches'
//! own.
//!
//! The two word it differently, each as its own recordings show:
//!
//! * the plan search names the operation, quotes the value and ADVERTISES what it
//!   accepts ([`unsupported_narrowing`]), because the set a caller is to choose from is
//!   the remediation;
//! * the plan-rate search states the bare [`INVALID_FILTER_NAME`] sentence and the
//!   name, advertising nothing.
//!
//! ## Where the advertised set comes from
//!
//! From the refusal itself: the walk reports an enumerated member with the values the
//! MODEL declares, in declaration order, so the set a clause would have advertised is
//! the set this sentence advertises — one spelling, read off the model.
//!
//! The two sets are advertised in the order each is HELD in, which the recordings show
//! differing:
//!
//! * the filter names are listed in the order the API declares them — a published
//!   list;
//! * the plan states are listed the way a table of them keyed on each state's own text
//!   is walked ([`service_common::validation_message::tabled_enum_order_by_value`]),
//!   not in the order the model declares them.
//!
//! One name is left out of the filter list, and only that one: a filter the plan search
//! accepts as an ALIAS of another ([`ALIASED_PLAN_FILTER_NAME`]). The two name the one
//! plan attribute (`crate::state::SavingsPlanRecord::matches_filter` resolves both to
//! the EC2 instance family a commitment is scoped to), and the advertised list names
//! each attribute once, by the spelling the rest of the API uses — so the list tells a
//! caller which ATTRIBUTES it can narrow by rather than how many ways each can be
//! spelled.
//!
//! ## What it does NOT change
//!
//! Nothing is re-checked here: the violations are the framework's own, so a name
//! either search admits is never refused by this, and a violation about anything but a
//! filter name or a state keeps the clause this service already states for it
//! ([`super::rooted_at_request`]) — a malformed `nextToken`, a plan ARN outside its
//! class, a `maxResults` outside its range. A request that breaks one of THOSE as well
//! keeps the clause for all of its violations: the live service resolves a name only
//! once the request has passed its constraint validator, so a request that validator
//! refuses is never answered with one of these sentences — which [`stated`] states by
//! wording a refusal only where EVERY violation in it is one of these two searches' own.
//! A filter name the model admits but the handler cannot narrow by does not reach here
//! either: it is no violation at all, and the searches' own narrowing already answers
//! it.

use aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use service_common::validation::list_of_element;
use service_common::validation_message::tabled_enum_order_by_value;
use smithy_server_runtime::Operation;

/// The member of a plan search's input carrying the filters it narrows by.
const FILTERS: &str = "filters";

/// The member of `SavingsPlanFilter`/`SavingsPlanRateFilter` naming the attribute one
/// filter narrows by, as a violation path reaches it — the member whose value these
/// sentences are about.
const FILTER_NAME_STEP: &str = ".name";

/// The member of the plan search's input carrying the plan states it narrows by.
const STATES: &str = "states";

/// What the plan-rate search calls a filter name it cannot resolve, stated whole: no
/// count, no path, no requirement, and the name itself appended.
const INVALID_FILTER_NAME: &str = "Invalid filter name ";

/// The filter name the plan search accepts as an ALIAS of another, and so does not
/// advertise.
///
/// Read from the state that RESOLVES it rather than restated here, so the advertised set
/// and the narrowing cannot drift apart: that name and
/// `crate::state::EC2_INSTANCE_FAMILY_FILTER` resolve to the one plan attribute in
/// `crate::state::SavingsPlanRecord::matches_filter`, and the advertised list names that
/// attribute once, by the spelling the rest of the API uses — `SavingsPlan` reports it as
/// `ec2InstanceFamily` and `CreateSavingsPlan` has no other name for it.
const ALIASED_PLAN_FILTER_NAME: &str = crate::state::ALIASED_FILTER_NAME;

/// The message one of the two plan searches states for `violations`, or `None` for an
/// operation neither of them is and for a refusal any of whose violations these two do
/// not word themselves — which leaves the service's other wording exactly as it is.
///
/// EVERY violation has to be one of theirs. The live service resolves a name only once
/// the request has passed its constraint validator, so a request refused for anything
/// else is not answered with one of these sentences; that ordering is what this guard
/// stands for. Where they all are theirs, the FIRST is the whole message: the resolution
/// takes one name at a time, so the request is refused at the first name that does not
/// resolve and nothing after it is reported. `violations` are the framework's own, in
/// the order its walk found them.
pub(super) fn stated(key: &str, violations: &[Violation]) -> Option<String> {
    let mut sentences = violations.iter().map(|violation| sentence(key, violation));
    let first = sentences.next()??;
    sentences.all(|other| other.is_some()).then_some(first)
}

/// The sentence the search `key` states for the one `violation`, or `None` for a
/// violation it does not word itself.
///
/// A value the validating walk WITHHELD is worded by neither: these sentences quote the
/// value, and a value the model marks `@sensitive` is not this layer's to disclose, so
/// such a refusal keeps the clause the framework's own walk earns it.
fn sentence(key: &str, violation: &Violation) -> Option<String> {
    use crate::ops::describe_savings_plan_rates::DescribeSavingsPlanRates;
    use crate::ops::describe_savings_plans::DescribeSavingsPlans;

    if violation.sensitive {
        return None;
    }
    let value = violation.value.as_deref()?;
    if key == <DescribeSavingsPlans<()> as Operation>::NAME {
        let declared = declared_values(violation)?;
        if names_a_filter_name(&violation.path) {
            let advertised: Vec<&str> = declared
                .iter()
                .map(String::as_str)
                .filter(|name| *name != ALIASED_PLAN_FILTER_NAME)
                .collect();
            return Some(unsupported_narrowing(key, "filter", value, &advertised));
        }
        if names_an_element_of(&violation.path, STATES) {
            let advertised = tabled_enum_order_by_value(declared);
            return Some(unsupported_narrowing(key, "state", value, &advertised));
        }
        return None;
    }
    if key == <DescribeSavingsPlanRates<()> as Operation>::NAME {
        // The same gate as the plan search's: a name outside the ENUMERATED set is what
        // this search resolves and refuses, so a filter name that broke some other
        // constraint class keeps the clause the framework's walk earns it.
        declared_values(violation)?;
        return names_a_filter_name(&violation.path)
            .then(|| format!("{INVALID_FILTER_NAME}{value}"));
    }
    None
}

/// The sentence the plan search refuses a value it cannot narrow by with: the
/// operation it was called on, the value as the request spelled it, and the set of
/// names it accepts.
///
/// `noun` is what the rejected value IS to the search — the thing the sentence is
/// about, stated in the singular and pluralised for the advertised set.
fn unsupported_narrowing(operation: &str, noun: &str, value: &str, advertised: &[&str]) -> String {
    format!(
        "Validation error detected when calling the {operation} operation: Unsupported \
         {noun} '{value}' used. Allowed {noun}s: [{}]",
        advertised.join(", ")
    )
}

/// Whether `path` names the NAME member of a filter the request sent —
/// `filters.<1-based position>.member.name`, the path the walk reports a member inside
/// a list's structure element at.
fn names_a_filter_name(path: &str) -> bool {
    path.strip_suffix(FILTER_NAME_STEP)
        .is_some_and(|element| names_an_element_of(element, FILTERS))
}

/// Whether `path` names an element of the list member `collection` —
/// `<collection>.<1-based position>.member`.
fn names_an_element_of(path: &str, collection: &str) -> bool {
    list_of_element(path) == Some(collection)
}

/// The values the model declares for the enumerated member `violation` is about, in
/// declaration order, or `None` for a violation of any other constraint class.
fn declared_values(violation: &Violation) -> Option<&Vec<String>> {
    match &violation.kind {
        ViolationKind::EnumValue(declared) => Some(declared),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation about the enumerated member at `path`, carrying `value` as the
    /// caller submitted it — the shape of what the framework's walk hands the seam.
    fn enum_violation(path: &str, value: &str, declared: &[&str]) -> Violation {
        Violation {
            path: path.to_owned(),
            kind: ViolationKind::EnumValue(declared.iter().map(|v| (*v).to_owned()).collect()),
            value: Some(value.to_owned()),
            sensitive: false,
        }
    }

    /// RULE: only a filter's `name` member and a `states` entry are worded by the plan
    /// searches; a path naming the list itself, another member of the same element, or
    /// another member entirely is not.
    #[test]
    fn only_a_filter_name_or_a_state_entry_is_worded() {
        let rows: [(&str, bool, bool); 8] = [
            ("filters.1.member.name", true, false),
            ("filters.12.member.name", true, false),
            ("filters.1.member.values.1.member", false, false),
            ("filters.1.member", false, false),
            ("filters.name", false, false),
            ("states.1.member", false, true),
            ("states", false, false),
            ("savingsPlanArns.1.member", false, false),
        ];
        for (path, is_filter_name, is_state) in rows {
            assert_eq!(
                names_a_filter_name(path),
                is_filter_name,
                "case {path:?}: expected names_a_filter_name {is_filter_name}, got {}",
                names_a_filter_name(path)
            );
            assert_eq!(
                names_an_element_of(path, STATES),
                is_state,
                "case {path:?}: expected a states entry {is_state}, got {}",
                names_an_element_of(path, STATES)
            );
        }
    }

    /// RULE: a refusal is worded by a search only where EVERY violation is one of its
    /// own — an enumerated name it could not resolve — and a value the walk withheld is
    /// worded by neither.
    #[test]
    fn a_refusal_of_anything_else_keeps_its_constraint_clause() {
        let filter = enum_violation("filters.1.member.name", "instance-type", &["region"]);
        let elsewhere = Violation {
            path: "nextToken".to_owned(),
            kind: ViolationKind::Pattern("^[A-Za-z0-9]+$".to_owned()),
            value: Some("not a token".to_owned()),
            sensitive: false,
        };
        let other_class = Violation {
            kind: ViolationKind::MaxLength(64),
            ..filter.clone()
        };
        let withheld = Violation {
            sensitive: true,
            value: None,
            ..filter.clone()
        };
        let rows: [(&str, Vec<Violation>, bool); 6] = [
            ("the filter name alone", vec![filter.clone()], true),
            (
                "a filter name and another member",
                vec![filter.clone(), elsewhere.clone()],
                false,
            ),
            (
                "another member before the filter name",
                vec![elsewhere, filter],
                false,
            ),
            (
                "another constraint class at the filter name",
                vec![other_class.clone()],
                false,
            ),
            ("a withheld value", vec![withheld], false),
            ("no violation at all", Vec::new(), false),
        ];
        for (case, violations, worded) in rows {
            for key in ["DescribeSavingsPlans", "DescribeSavingsPlanRates"] {
                let stated = stated(key, &violations);
                assert_eq!(
                    stated.is_some(),
                    worded,
                    "case {case:?} on {key}: expected the search's own sentence {worded}, \
                     got {stated:?}"
                );
            }
        }
    }

    /// RULE: an operation that is neither plan search is not worded here, whatever its
    /// violations look like.
    #[test]
    fn another_operations_refusal_is_left_alone() {
        let violations = [enum_violation(
            "filters.1.member.name",
            "instance-type",
            &["region"],
        )];
        for key in ["DescribeSavingsPlansOfferings", "TagResource", ""] {
            let stated = stated(key, &violations);
            assert!(
                stated.is_none(),
                "case {key:?}: expected no sentence of these two searches, got {stated:?}"
            );
        }
    }
}
