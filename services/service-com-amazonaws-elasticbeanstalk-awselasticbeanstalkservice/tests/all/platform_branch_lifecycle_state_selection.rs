// SPDX-License-Identifier: CC0-1.0

//! Selecting the platform-branch catalog BY LIFE-CYCLE STATE, the documented way
//! a client finds which branches are still supported and which are on their way
//! out.
//!
//! The rule under test: `PlatformBranchSummary$LifecycleState` is "the support
//! life cycle state of the platform branch" out of the value set "beta |
//! supported | deprecated | retired", and the published catalog stands branches
//! in SEVERAL of those states at one time — in particular in both of the states
//! an account can still launch a branch in, support and the announced-retirement
//! window behind it. A `SearchFilter` term on the attribute therefore selects
//! exactly the branches recorded in the state it names, for every operator the
//! attribute accepts (`=` | `!=` | `in` | `not_in`): each state's answer carries
//! that state and nothing else, two states never select one branch, and the
//! states together cover the catalog.
//!
//! Every row is asserted against the catalog the SERVER reports unfiltered, read
//! over the awsQuery wire, so the rule is checked over whatever the catalog holds
//! rather than against a list written out here; the states come from the
//! operation's documented value set. Each selection is PAGED to exhaustion the
//! way a client enumerates it, at page sizes that do and do not divide the
//! answer, so a state is not reported by one page size and missed by another.
//!
//! The HTTP harness and the branch reader are [`crate::lifecycle`]'s and
//! [`crate::platform_branches`]', so this suite adds no second copy of either.

use std::collections::BTreeSet;

use crate::lifecycle::Emulator;
use crate::platform_branches::{
    branches, filter_params, full_catalog, list, reported, walk_pages, Branch, LIFECYCLE_STATES,
};

/// The documented states an account can still LAUNCH a branch in: the branch is
/// supported, or its retirement is announced and has not fallen due. The catalog
/// publishes branches in both, so a filter on either answers a non-empty list.
const LAUNCHABLE_STATES: &[&str] = &["supported", "deprecated"];

/// The page sizes each selection is enumerated at: the smallest the model allows
/// (`PlatformBranchMaxRecords, range min 1`) and two that do not divide most
/// answers.
const PAGE_SIZES: &[usize] = &[1, 3, 7];

/// The keys of `selected`, sorted, so two selections are compared as sets.
fn keys(selected: &[Branch]) -> Vec<String> {
    let mut keys: Vec<String> = selected.iter().map(Branch::key).collect();
    keys.sort();
    keys
}

/// The branches of `catalog` whose own state is `state`.
fn in_state(catalog: &[Branch], state: &str) -> Vec<Branch> {
    catalog
        .iter()
        .filter(|branch| branch.lifecycle_state == reported(state))
        .cloned()
        .collect()
}

/// RULE: each documented life-cycle state selects exactly the branches recorded
/// in it, under every operator the attribute accepts, and the answer carries that
/// state and nothing else — paged to exhaustion as a client enumerates it.
#[tokio::test]
async fn each_documented_state_selects_exactly_the_branches_recorded_in_it() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;
    assert!(
        !catalog.is_empty(),
        "case \"catalog\": expected the catalog to publish branches, got none"
    );

    for state in LIFECYCLE_STATES {
        let expected = in_state(&catalog, state);
        let complement: Vec<Branch> = catalog
            .iter()
            .filter(|branch| branch.lifecycle_state != reported(state))
            .cloned()
            .collect();

        // `=` and `in` select the state; `!=` and `not_in` select its
        // complement. A term carrying one value is the whole grammar for the
        // single-value operators and a one-element union for the others.
        for (operator, expected) in [
            ("=", &expected),
            ("in", &expected),
            ("!=", &complement),
            ("not_in", &complement),
        ] {
            let params = filter_params(0, "LifecycleState", operator, &[(*state).to_string()]);
            let case = format!("LifecycleState {operator} {state:?}");
            let selected = branches(&list(&emulator, &params).await, &case);
            assert_eq!(
                selected, *expected,
                "case {case:?}: expected the term to select exactly its branches, got {selected:?}"
            );
            for branch in &selected {
                let carries = branch.lifecycle_state == reported(state);
                assert_eq!(
                    carries,
                    operator == "=" || operator == "in",
                    "case {case:?}: {:?} carries the state {:?}, which this operator must not \
                     select",
                    branch.key(),
                    branch.lifecycle_state
                );
            }

            // The same selection, enumerated page by page: a client follows
            // NextToken to exhaustion and must see the same branches once.
            for max_records in PAGE_SIZES {
                let case = format!("{case} at MaxRecords={max_records}");
                let walked = walk_pages(&emulator, &case, *max_records, &params).await;
                assert_eq!(
                    walked, *expected,
                    "case {case:?}: expected paging to report the selection exactly once, got \
                     {} branch(es)",
                    walked.len()
                );
            }
        }
    }
}

/// RULE: the catalog is populated in more than one state at a time — both of the
/// states a branch can still be launched in select a non-empty set of branches,
/// and no branch is in two states, so the sets are pairwise disjoint.
#[tokio::test]
async fn the_states_partition_a_catalog_populated_in_several_of_them() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;

    let mut selected_keys: BTreeSet<String> = BTreeSet::new();
    let mut total = 0usize;
    for state in LIFECYCLE_STATES {
        let case = *state;
        let params = filter_params(0, "LifecycleState", "=", &[(*state).to_string()]);
        let selected = branches(&list(&emulator, &params).await, case);
        if LAUNCHABLE_STATES.contains(state) {
            assert!(
                !selected.is_empty(),
                "case {case:?}: expected the catalog to publish at least one branch an account \
                 can launch in this state, got none of {} branch(es)",
                catalog.len()
            );
        }
        for branch in &selected {
            assert_eq!(
                branch.lifecycle_state,
                reported(state),
                "case {case:?}: expected every selected branch to carry the filtered state, got \
                 {branch:?}"
            );
            assert!(
                selected_keys.insert(branch.key()),
                "case {case:?}: {:?} is already selected by another state, so the states are not \
                 disjoint",
                branch.key()
            );
        }
        total += selected.len();
    }

    assert_eq!(
        total,
        catalog.len(),
        "case \"partition\": expected the documented states to select every branch exactly once, \
         got {total} of {}",
        catalog.len()
    );
    assert_eq!(
        selected_keys,
        catalog.iter().map(Branch::key).collect::<BTreeSet<String>>(),
        "case \"partition\": expected the states to select the whole catalog"
    );
}

/// RULE: a multi-value term is a union over its values, so naming the launchable
/// states together selects each state's branches and nothing else — the way a
/// client asks for "everything I can still deploy on" in one call.
#[tokio::test]
async fn a_multi_value_term_selects_the_union_of_the_states_it_names() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;

    let values: Vec<String> = LAUNCHABLE_STATES
        .iter()
        .map(|state| (*state).to_string())
        .collect();
    let case = "LifecycleState in the launchable states";
    let selected = branches(
        &list(&emulator, &filter_params(0, "LifecycleState", "in", &values)).await,
        case,
    );

    let mut expected: Vec<String> = Vec::new();
    for state in LAUNCHABLE_STATES {
        let in_this_state = in_state(&catalog, state);
        assert!(
            !in_this_state.is_empty(),
            "case {case:?}: expected the catalog to publish a branch in {state:?}, got none"
        );
        expected.extend(in_this_state.iter().map(Branch::key));
    }
    expected.sort();

    assert_eq!(
        keys(&selected),
        expected,
        "case {case:?}: expected the union of the two states, got {selected:?}"
    );
}
