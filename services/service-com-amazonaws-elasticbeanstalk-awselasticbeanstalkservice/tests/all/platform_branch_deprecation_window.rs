// SPDX-License-Identifier: CC0-1.0

//! What decides the SUPPORT STATE a platform branch is published in, and what
//! the deprecation window — the state between support and retirement — is.
//!
//! The rules under test:
//!
//! * `PlatformBranchSummary$LifecycleState` is "the support life cycle state of
//!   the platform branch", out of the documented value set "beta | supported |
//!   deprecated | retired": it is a property of the BRANCH — whether Elastic
//!   Beanstalk still supports the runtime and operating-system generation that
//!   branch runs — and not of where the branch ranks among the ones its platform
//!   publishes. So every release a platform still offers on a supported
//!   generation is published `Supported`, however many newer releases stand
//!   beside it, and being the OLDEST one a platform still offers a version of is
//!   not itself a state;
//! * a branch whose generation has reached end of life is published `Retired`,
//!   the state under which no environment can be launched — a state of its own,
//!   not the same as `Deprecated`;
//! * `Deprecated` is the announced-retirement window between the two: a branch
//!   whose release has reached ITS SUPPLIER's end of life while the platform
//!   still offers a version of it is published in that state, keeps the version
//!   an account launches it from, and ranks below its platform's supported
//!   branches and above its retired ones;
//! * because the life cycle runs in one direction and a platform issues its
//!   ordinals oldest-lowest ("a larger `BranchOrder` value designates a newer
//!   platform branch within the platform"), a branch earlier in the life cycle
//!   never ranks BELOW one later in it within the same platform;
//! * a branch an account can still launch publishes a platform version that
//!   reports the branch's own state, while a retired branch publishes none — so
//!   the states a branch can still be launched in select exactly the launchable
//!   half of the catalog.
//!
//! SOURCE of the rows: Elastic Beanstalk's own published platform inventory (the
//! "Elastic Beanstalk supported platforms" and "Retired platform branches"
//! documents), which is what the real `ListPlatformBranches` enumerates. The
//! rows span the forms the oldest still-offered release takes across the catalog
//! — a Linux runtime release, both editions of a Windows Server generation, a
//! JDK distribution, a servlet-container/JDK pairing, and the interpreted
//! runtimes — and the invariants are asserted over the WHOLE catalog the server
//! reports, so they hold as it grows.
//!
//! The HTTP harness and the branch reader are [`crate::lifecycle`]'s and
//! [`crate::platform_branches`]', so this suite adds no second copy of either.

use std::collections::BTreeSet;

use crate::lifecycle::Emulator;
use crate::platform_branches::{
    filter_params, full_catalog, list, of_platform, reported, Branch, LIFECYCLE_STATES,
};

/// The OLDEST release each platform still offers a version of: the platform and
/// the branch name, one row per form such a branch takes. Every one of them runs
/// a generation Elastic Beanstalk still supports, so every one of them is
/// published in the supported state even though a newer release of the same
/// platform stands above it.
const OLDEST_OFFERED_BRANCHES: &[(&str, &str)] = &[
    (".NET Core on Linux", ".NET 8 running on 64bit Amazon Linux 2023"),
    // A Windows Server generation is published in two editions, and both
    // editions carry the state of the generation they run.
    (
        ".NET on Windows Server",
        "IIS 10.0 running on 64bit Windows Server 2019",
    ),
    (
        ".NET on Windows Server",
        "IIS 10.0 running on 64bit Windows Server Core 2019",
    ),
    ("Java", "Corretto 8 running on 64bit Amazon Linux 2023"),
    ("Node.js", "Node.js 22 running on 64bit Amazon Linux 2023"),
    ("Python", "Python 3.11 running on 64bit Amazon Linux 2023"),
    ("Ruby", "Ruby 3.3 running on 64bit Amazon Linux 2023"),
    (
        "Tomcat",
        "Tomcat 9 with Corretto 8 running on 64bit Amazon Linux 2023",
    ),
];

/// Branches past support, for the contrast the rule turns on: a retired branch
/// of a platform that also publishes the oldest-offered branch above, so the two
/// states are told apart within one platform rather than across the catalog.
const RETIRED_BRANCHES: &[(&str, &str)] = &[
    (".NET Core on Linux", ".NET 6 running on 64bit Amazon Linux 2023"),
    ("Node.js", "Node.js 20 running on 64bit Amazon Linux 2023"),
    ("PHP", "PHP 8.1 running on 64bit Amazon Linux 2023"),
];

/// The branches standing in the announced-retirement window: the release they
/// run has reached its supplier's end of life, and the platform still offers a
/// version of it. A platform that retires one release a year stands its two
/// oldest releases one window apart, which is why the PHP release below the row
/// here is among [`RETIRED_BRANCHES`].
const DEPRECATED_BRANCHES: &[(&str, &str)] = &[("PHP", "PHP 8.2 running on 64bit Amazon Linux 2023")];

/// How far through its life cycle a documented state leaves a branch: released
/// for preview (0), supported (1), deprecated (2), retired (3) — the order
/// `LifecycleState`'s own value set is documented in.
fn stage(reported_state: &str) -> Option<usize> {
    ["Beta", "Supported", "Deprecated", "Retired"]
        .iter()
        .position(|state| *state == reported_state)
}

/// The states a branch an account can still LAUNCH is published in: the branch
/// is supported, or its retirement is announced and has not fallen due yet.
fn launchable_states() -> [String; 2] {
    [reported("supported"), reported("deprecated")]
}

/// The branch `branch_name` as the platform's own filter reports it.
fn find<'a>(reported_branches: &'a [Branch], branch_name: &str) -> Option<&'a Branch> {
    reported_branches
        .iter()
        .find(|branch| branch.branch_name == branch_name)
}

/// The branch names the VERSION catalog publishes a platform version of, for a
/// request restricted to `branch_name` when one is given and the whole catalog
/// otherwise.
async fn published_versions(
    emulator: &Emulator,
    case: &str,
    branch_name: Option<&str>,
) -> (Vec<String>, Vec<String>) {
    let params: Vec<(&str, &str)> = match branch_name {
        Some(branch_name) => vec![
            ("Filters.member.1.Type", "PlatformBranchName"),
            ("Filters.member.1.Operator", "="),
            ("Filters.member.1.Values.member.1", branch_name),
        ],
        None => Vec::new(),
    };
    let listed = emulator.call("ListPlatformVersions", &params).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected 200 from ListPlatformVersions, got {} and body {}",
        listed.status, listed.body
    );
    let names = listed
        .values_at("PlatformSummaryList/member/PlatformBranchName")
        .into_iter()
        .map(str::to_string)
        .collect();
    let states = listed
        .values_at("PlatformSummaryList/member/PlatformBranchLifecycleState")
        .into_iter()
        .map(str::to_string)
        .collect();
    (names, states)
}

/// RULE: the oldest release a platform still offers a version of carries the
/// state of the generation it runs — supported, since that generation is
/// supported — and not a state derived from its rank behind the newer releases
/// of the same platform.
#[tokio::test]
async fn the_oldest_release_a_platform_still_offers_is_published_supported() {
    let emulator = Emulator::new();

    for (platform_name, branch_name) in OLDEST_OFFERED_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let reported_branches = of_platform(&emulator, platform_name).await;
        let names: Vec<&str> = reported_branches
            .iter()
            .map(|branch| branch.branch_name.as_str())
            .collect();
        let branch = find(&reported_branches, branch_name).unwrap_or_else(|| {
            panic!("case {case:?}: expected the platform to publish this branch, got {names:?}")
        });
        assert_eq!(
            branch.lifecycle_state,
            reported("supported"),
            "case {case:?}: expected the supported state, got {:?}",
            branch.lifecycle_state
        );
        // The row sits at the boundary of what the platform still offers: the
        // generation behind it has reached end of life, so the platform
        // publishes a retired branch below this one. That is what makes the
        // state asserted above a statement about the branch rather than about a
        // branch with newer ones above it.
        let retired_below = reported_branches.iter().any(|other| {
            other.lifecycle_state == reported("retired") && other.branch_order < branch.branch_order
        });
        assert!(
            retired_below,
            "case {case:?}: expected a retired branch of the platform below ordinal {}, got \
             {reported_branches:?}",
            branch.branch_order
        );
    }
}

/// RULE: a branch whose release has reached its supplier's end of life while the
/// platform still offers a version of it stands in the announced-retirement
/// window: it is published `Deprecated`, it still publishes a platform version
/// (so an account can still launch it), and within its platform it ranks below
/// every supported branch and above every retired one.
#[tokio::test]
async fn a_branch_in_the_announced_retirement_window_is_published_deprecated() {
    let emulator = Emulator::new();

    for (platform_name, branch_name) in DEPRECATED_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let reported_branches = of_platform(&emulator, platform_name).await;
        let branch = find(&reported_branches, branch_name).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the platform to publish this branch, got \
                 {reported_branches:?}"
            )
        });
        assert_eq!(
            branch.lifecycle_state,
            reported("deprecated"),
            "case {case:?}: expected the deprecated state, got {:?}",
            branch.lifecycle_state
        );
        for other in &reported_branches {
            if other.lifecycle_state == reported("supported") {
                assert!(
                    other.branch_order > branch.branch_order,
                    "case {case:?}: expected every supported branch of the platform above \
                     ordinal {}, got {other:?}",
                    branch.branch_order
                );
            }
            if other.lifecycle_state == reported("retired") {
                assert!(
                    other.branch_order < branch.branch_order,
                    "case {case:?}: expected every retired branch of the platform below \
                     ordinal {}, got {other:?}",
                    branch.branch_order
                );
            }
        }

        // Still launchable: the version catalog publishes a version of it, and
        // that version reports the branch's own state.
        let (names, states) = published_versions(&emulator, &case, Some(branch_name)).await;
        assert!(
            names.iter().all(|reported| reported == branch_name) && !names.is_empty(),
            "case {case:?}: expected the version catalog to publish a version of this branch, \
             got {names:?}"
        );
        assert!(
            states.iter().all(|state| *state == reported("deprecated")) && !states.is_empty(),
            "case {case:?}: expected every version to report the branch's own state, got \
             {states:?}"
        );
    }
}

/// RULE: a branch past support is retired, which is a state of its own — the
/// two are not one.
#[tokio::test]
async fn a_branch_past_support_is_published_retired_rather_than_deprecated() {
    let emulator = Emulator::new();

    for (platform_name, branch_name) in RETIRED_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let reported_branches = of_platform(&emulator, platform_name).await;
        let branch = find(&reported_branches, branch_name).unwrap_or_else(|| {
            panic!("case {case:?}: expected the platform to publish this branch, got {reported_branches:?}")
        });
        assert_eq!(
            branch.lifecycle_state,
            reported("retired"),
            "case {case:?}: expected the retired state, got {:?}",
            branch.lifecycle_state
        );
    }
}

/// RULE: the life cycle runs in one direction and a platform's ordinals run
/// oldest-lowest, so within one platform a branch earlier in the life cycle
/// never ranks below one later in it. Asserted over every pair of branches the
/// server reports, so it holds for the whole catalog rather than for the rows
/// above alone.
#[tokio::test]
async fn a_branch_earlier_in_the_life_cycle_never_ranks_below_a_later_one() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;
    assert!(
        !catalog.is_empty(),
        "expected the catalog to publish at least one branch, got none"
    );

    for branch in &catalog {
        let case = branch.key();
        let Some(branch_stage) = stage(&branch.lifecycle_state) else {
            panic!(
                "case {case:?}: expected a documented life-cycle state, got {:?}",
                branch.lifecycle_state
            )
        };
        for other in &catalog {
            if other.platform_name != branch.platform_name {
                continue;
            }
            let Some(other_stage) = stage(&other.lifecycle_state) else {
                continue;
            };
            if branch_stage >= other_stage {
                continue;
            }
            assert!(
                branch.branch_order >= other.branch_order,
                "case {case:?}: a branch published {:?} must not rank below {:?}, which is \
                 published {:?}, got {} against {}",
                branch.lifecycle_state,
                other.branch_name,
                other.lifecycle_state,
                branch.branch_order,
                other.branch_order
            );
        }
    }
}

/// RULE: a branch an account can still launch publishes a platform version that
/// reports the branch's own state, while a retired branch publishes none.
#[tokio::test]
async fn a_launchable_branch_publishes_a_version_and_a_retired_one_does_not() {
    let emulator = Emulator::new();

    for (platform_name, branch_name) in OLDEST_OFFERED_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let (names, states) = published_versions(&emulator, &case, Some(branch_name)).await;
        assert!(
            !names.is_empty(),
            "case {case:?}: expected the version catalog to publish a version of a launchable \
             branch, got none"
        );
        assert!(
            names.iter().all(|reported| reported == branch_name),
            "case {case:?}: expected every reported version to belong to this branch, got \
             {names:?}"
        );
        assert!(
            states.iter().all(|state| *state == reported("supported")) && !states.is_empty(),
            "case {case:?}: expected every version to report the branch's own state, got \
             {states:?}"
        );
    }

    for (platform_name, branch_name) in RETIRED_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let (names, _) = published_versions(&emulator, &case, Some(branch_name)).await;
        assert!(
            names.is_empty(),
            "case {case:?}: a retired branch has no version an account can deploy on, got \
             {names:?}"
        );
    }
}

/// RULE: the states a branch can still be launched in — supported, and the
/// announced-retirement window behind it — together select exactly the
/// launchable half of the catalog, the branches the version catalog publishes a
/// version of.
#[tokio::test]
async fn the_launchable_states_together_select_the_launchable_catalog() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;

    let params = filter_params(
        0,
        "LifecycleState",
        "in",
        &["supported".to_string(), "deprecated".to_string()],
    );
    let answer = list(&emulator, &params).await;
    let selected = crate::platform_branches::branches(&answer, "supported or deprecated");
    // The filter is the SERVER's: it selects exactly the branches whose own
    // state is one of the two.
    let launchable = launchable_states();
    let expected: Vec<Branch> = catalog
        .iter()
        .filter(|branch| launchable.contains(&branch.lifecycle_state))
        .cloned()
        .collect();
    assert_eq!(
        selected, expected,
        "case \"filter\": expected the two states to select exactly their branches, got \
         {selected:?}"
    );
    assert!(
        selected
            .iter()
            .any(|branch| branch.lifecycle_state == reported("supported")),
        "case \"filter\": expected the catalog to publish a launchable branch, got {selected:?}"
    );

    // ... and that half is the launchable one: a branch that runs an
    // environment tier at all publishes a version exactly when it is in it. A
    // branch that is not a runtime an application is deployed on (the custom
    // platform builder, which supports no tier) runs nothing either way.
    let (published, _) = published_versions(&emulator, "launchable", None).await;
    let published: BTreeSet<String> = published.into_iter().collect();
    for branch in &catalog {
        if branch.supported_tiers.is_empty() {
            continue;
        }
        let case = branch.key();
        let launchable = selected
            .iter()
            .any(|chosen| chosen.branch_name == branch.branch_name);
        assert_eq!(
            published.contains(&branch.branch_name),
            launchable,
            "case {case:?}: a branch published {:?} must {} a platform version, got the \
             published set {published:?}",
            branch.lifecycle_state,
            if launchable { "offer" } else { "offer no" }
        );
    }
}

/// The four documented states partition the catalog: each term selects exactly
/// the branches recorded in its state, and every branch is selected once. A
/// state the catalog publishes no branch in answers an empty page — a state like
/// any other, not a gap in the value set.
#[tokio::test]
async fn every_documented_state_selects_exactly_its_own_branches() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;

    let mut selected_total = 0usize;
    for state in LIFECYCLE_STATES {
        let case = *state;
        let params = filter_params(0, "LifecycleState", "=", &[(*state).to_string()]);
        let answer = list(&emulator, &params).await;
        let selected = crate::platform_branches::branches(&answer, case);
        let expected: Vec<Branch> = catalog
            .iter()
            .filter(|branch| branch.lifecycle_state == reported(state))
            .cloned()
            .collect();
        assert_eq!(
            selected, expected,
            "case {case:?}: expected the state to select exactly its branches, got {selected:?}"
        );
        selected_total += selected.len();
    }
    assert_eq!(
        selected_total,
        catalog.len(),
        "case \"partition\": expected the documented states to select every branch exactly once, \
         got {selected_total} of {}",
        catalog.len()
    );
}
