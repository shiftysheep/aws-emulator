// SPDX-License-Identifier: CC0-1.0

//! A source view two branches of one read's walk both reach, end to end over the
//! awsJson1_0 wire.
//!
//! RULE under test: the health a read derives for a billing view is a function of
//! the stored shape alone — every view is weighed against the health of the views
//! it draws from, each of them resolved first — so a view that aggregates another
//! view AND a source that other view also draws from reports the same health
//! whatever order the stored lists name those sources in, and whatever branch of
//! the read's walk reached the shared source first. Only a view whose own source
//! chain leads back to it has a source the derivation cannot resolve, and such a
//! shape is one every writer of a source list refuses to create.
//!
//! Sources (the model, not a recording): `smithy_query(query="shape",
//! shape="BillingViewStatus,BillingViewStatusReason")` = HEALTHY, UNHEALTHY,
//! CREATING, UPDATING and AGGREGATE_SOURCE, CYCLIC_DEPENDENCY,
//! SOURCE_VIEW_ACCESS_DENIED, SOURCE_VIEW_DEPTH_EXCEEDED, SOURCE_VIEW_NOT_FOUND,
//! SOURCE_VIEW_UNHEALTHY, SOURCE_VIEW_UPDATING,
//! VIEW_OWNER_NOT_MANAGEMENT_ACCOUNT; `smithy_query(query="shape",
//! shape="BillingViewSourceViewsList")` is `@length` 1..10, so a view may draw
//! from up to ten others and the shapes below stay well inside it.
//!
//! The rows differ along what the rule generalises over: how far below the view
//! that aggregates it the shared source is drawn from again (none, one and two
//! links), where in the aggregating view's own source list the shared source
//! sits, whether the shared source carries a condition of its own or one derived
//! from a source of its own that stopped resolving, and how many branches of the
//! walk reach it.
//!
//! The harness (`call`, `emulator_with_engine`, `PRIMARY_ARN`) is the one
//! `billing_views.rs` owns, the health readers and the definition stamp are
//! `billing_view_health_propagation.rs`'s, the recorded condition is
//! `source_view_disassociation.rs`'s, and the billing-group world is
//! `billing_group_billing_views.rs`'s.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_group_billing_views::{forget_group, group_view_arn, groups, record_group};
use crate::billing_view_health_propagation::{health_of, listed_health_of, stamp_definition_change};
use crate::billing_views::{call, emulator_with_engine, setup_client_token, PRIMARY_ARN};
use crate::source_view_disassociation::set_health_status;

/// The `BillingViewStatus` of a view that depends on nothing unsound.
const HEALTHY: &str = "HEALTHY";

/// The `BillingViewStatus` of a view that cannot serve its data.
const UNHEALTHY: &str = "UNHEALTHY";

/// The `BillingViewStatusReason` for a source view that is itself unhealthy.
const SOURCE_VIEW_UNHEALTHY: &str = "SOURCE_VIEW_UNHEALTHY";

/// The `BillingViewStatusReason` for a source view whose definition change has
/// not reached the views aggregating it yet.
const SOURCE_VIEW_UPDATING: &str = "SOURCE_VIEW_UPDATING";

/// The `BillingViewStatusReason` for a source view that resolves to no view of
/// this account.
const SOURCE_VIEW_NOT_FOUND: &str = "SOURCE_VIEW_NOT_FOUND";

/// Mint one `CUSTOM` view over `sources` through the wire and answer its ARN.
///
/// `source_view_disassociation::create_view` plants a stored view under every
/// source ARN the store holds none for, which the rows here cannot use: one of
/// their sources is the PROJECTED view of a billing group, and a stored record
/// under that ARN would answer in its place.
async fn mint(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    sources: &[String],
) -> String {
    let (status, created) = call(
        router,
        "CreateBillingView",
        &json!({
            "name": name,
            "sourceViews": sources,
            "clientToken": setup_client_token(&format!("{case}-{name}")),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the harness create of {name} over {sources:?} must answer 200, \
         got {status} {created:?}"
    );
    created["arn"].as_str().unwrap_or_default().to_string()
}

/// How the shared source view is made unsound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unsound {
    /// A condition recorded on the view itself, which it reports whatever it
    /// draws from.
    Recorded,
    /// Derived from its own definition: it draws from the view of a billing
    /// group the other service no longer holds.
    SourceGone,
}

/// One row: a stored shape in which the view the walk starts at draws from a
/// source that a view further down the same walk draws from too.
#[derive(Debug)]
struct Row {
    case: &'static str,
    /// How many views stand between the view the read names and the view that
    /// draws from the shared source: 0 puts the shared source in the root's own
    /// source's list.
    links: usize,
    /// Whether the root's stored list names the shared source BEFORE the branch
    /// that also draws from it.
    shared_first: bool,
    /// Whether a SECOND branch of the root draws from the shared source as well.
    second_branch: bool,
    unsound: Unsound,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the root's own source draws from the shared view, named first",
            links: 0,
            shared_first: true,
            second_branch: false,
            unsound: Unsound::Recorded,
        },
        Row {
            case: "the same shape with the root's sources named the other way round",
            links: 0,
            shared_first: false,
            second_branch: false,
            unsound: Unsound::Recorded,
        },
        Row {
            case: "the shared view is drawn from one link further down",
            links: 1,
            shared_first: true,
            second_branch: false,
            unsound: Unsound::SourceGone,
        },
        Row {
            case: "two links further down, the shared view named first",
            links: 2,
            shared_first: true,
            second_branch: false,
            unsound: Unsound::Recorded,
        },
        Row {
            case: "two links further down, the shared view named last",
            links: 2,
            shared_first: false,
            second_branch: false,
            unsound: Unsound::SourceGone,
        },
        Row {
            case: "two branches of the root draw from the shared view",
            links: 0,
            shared_first: true,
            second_branch: true,
            unsound: Unsound::SourceGone,
        },
        Row {
            case: "two branches, the shared view named last and reached two links down",
            links: 1,
            shared_first: false,
            second_branch: true,
            unsound: Unsound::Recorded,
        },
    ]
}

#[tokio::test]
async fn a_shared_source_is_resolved_before_every_view_that_draws_from_it() {
    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let (router, engine) = emulator_with_engine();
        let held = groups();
        let group = held[index % held.len()].clone();
        record_group(&engine, &group);

        // The shared source view: one the root draws from directly and a view
        // further down the same shape draws from too.
        let shared_sources = match row.unsound {
            Unsound::Recorded => vec![PRIMARY_ARN.to_string()],
            Unsound::SourceGone => vec![group_view_arn(group.id)],
        };
        let shared = mint(&router, case, &format!("shared-{index}"), &shared_sources).await;
        // A second source of the aggregating view, whose definition change has
        // not propagated yet: it is what the view carries BESIDE the shared
        // source's condition, so the reason list says which of the two reached
        // the root.
        let settling = mint(
            &router,
            case,
            &format!("settling-{index}"),
            &[PRIMARY_ARN.to_string()],
        )
        .await;

        // The branch: the view that draws from the shared source and the
        // settling one, plus however many links stand between it and the root.
        let mut branch = mint(
            &router,
            case,
            &format!("drawing-{index}"),
            &[shared.clone(), settling.clone()],
        )
        .await;
        let mut chain = vec![branch.clone()];
        for link in 0..row.links {
            branch = mint(
                &router,
                case,
                &format!("link-{index}-{link}"),
                std::slice::from_ref(&branch),
            )
            .await;
            chain.push(branch.clone());
        }

        // A second branch that draws from the shared source and nothing else,
        // for the rows about more than one branch reaching it.
        let second = if row.second_branch {
            Some(
                mint(
                    &router,
                    case,
                    &format!("second-{index}"),
                    std::slice::from_ref(&shared),
                )
                .await,
            )
        } else {
            None
        };

        let mut root_sources = if row.shared_first {
            vec![shared.clone(), branch.clone()]
        } else {
            vec![branch.clone(), shared.clone()]
        };
        if let Some(second) = &second {
            root_sources.push(second.clone());
        }
        let root = mint(&router, case, &format!("root-{index}"), &root_sources).await;

        // Everything stands sound until the two conditions are put in place, and
        // the whole shape says so.
        for arn in [&shared, &settling, &branch, &root] {
            let got = health_of(&router, case, arn).await;
            assert_eq!(
                got,
                (HEALTHY.to_string(), Vec::new()),
                "case {case:?}: expected {arn} to be healthy before the conditions, got {got:?}"
            );
        }

        // The conditions: the shared source goes out of HEALTHY, and the other
        // source of the aggregating view has a definition change on the way.
        match row.unsound {
            Unsound::Recorded => set_health_status(&engine, &shared, UNHEALTHY),
            Unsound::SourceGone => forget_group(&engine, &group),
        }
        // Stamped to this reading of the clock, so every read below falls inside
        // the propagation span whatever the host's pace.
        stamp_definition_change(&engine, &settling, Duration::ZERO);

        // The shared source reports its own condition.
        let expected_shared = match row.unsound {
            Unsound::Recorded => (UNHEALTHY.to_string(), Vec::new()),
            Unsound::SourceGone => (
                UNHEALTHY.to_string(),
                vec![SOURCE_VIEW_NOT_FOUND.to_string()],
            ),
        };
        let got = health_of(&router, case, &shared).await;
        assert_eq!(
            got, expected_shared,
            "case {case:?}: expected the shared source to report {expected_shared:?}, got {got:?}"
        );

        // The view drawing from BOTH of them carries both reasons, in the order
        // the modelled enum declares them.
        let expected_drawing = (
            UNHEALTHY.to_string(),
            vec![
                SOURCE_VIEW_UNHEALTHY.to_string(),
                SOURCE_VIEW_UPDATING.to_string(),
            ],
        );
        let got = health_of(&router, case, &chain[0]).await;
        assert_eq!(
            got, expected_drawing,
            "case {case:?}: expected the view drawing from the shared source to report \
             {expected_drawing:?}, got {got:?}"
        );

        // Every view between it and the root carries what its one source
        // reported: UNHEALTHY, for a source that is itself unhealthy.
        let expected_link = (
            UNHEALTHY.to_string(),
            vec![SOURCE_VIEW_UNHEALTHY.to_string()],
        );
        for (link, arn) in chain.iter().enumerate().skip(1) {
            let got = health_of(&router, case, arn).await;
            assert_eq!(
                got, expected_link,
                "case {case:?}: expected link {link} to report {expected_link:?}, got {got:?}"
            );
        }
        if let Some(second) = &second {
            let got = health_of(&router, case, second).await;
            assert_eq!(
                got, expected_link,
                "case {case:?}: expected the second branch to report {expected_link:?}, \
                 got {got:?}"
            );
        }

        // And the root: every view it draws from is UNHEALTHY and none of their
        // definitions is on the move, so the one reason it reports is the
        // unhealthy source — whatever order its sources are named in and however
        // many branches of the walk reached the shared source. A derivation that
        // finalised a branch before the shared source was resolved would weigh
        // that branch as merely settling and report SOURCE_VIEW_UPDATING here
        // beside it.
        let expected_root = (
            UNHEALTHY.to_string(),
            vec![SOURCE_VIEW_UNHEALTHY.to_string()],
        );
        let got = health_of(&router, case, &root).await;
        assert_eq!(
            got, expected_root,
            "case {case:?}: expected the root to report {expected_root:?}, got {got:?}"
        );
        let listed = listed_health_of(&router, case, &root).await;
        assert_eq!(
            listed, expected_root,
            "case {case:?}: expected the list to report the root as {expected_root:?}, \
             got {listed:?}"
        );
    }
}

#[tokio::test]
async fn the_shared_source_settles_the_same_way_whichever_branch_reaches_it() {
    // The same shape with the one condition a settling source carries: the view
    // drawing from the shared source is UPDATING, and that is what the root
    // weighs it by — the status a branch reports is the branch's own, not
    // whatever the walk happened to have resolved when it reached it.
    let (router, engine) = emulator_with_engine();
    let case = "a settling shared source";
    let shared = mint(&router, case, "settle-shared", &[PRIMARY_ARN.to_string()]).await;
    let drawing = mint(&router, case, "settle-drawing", std::slice::from_ref(&shared)).await;
    let root = mint(
        &router,
        case,
        "settle-root",
        &[shared.clone(), drawing.clone()],
    )
    .await;

    stamp_definition_change(&engine, &shared, Duration::ZERO);
    let expected = (
        "UPDATING".to_string(),
        vec![SOURCE_VIEW_UPDATING.to_string()],
    );
    for (what, arn) in [("the drawing view", &drawing), ("the root", &root)] {
        let got = health_of(&router, case, arn).await;
        assert_eq!(
            got, expected,
            "case {case:?}: expected {what} to report {expected:?}, got {got:?}"
        );
    }
    // The shared source itself is sound: its own definition change is one the
    // views aggregating it wait for, not a condition of its own.
    let got = health_of(&router, case, &shared).await;
    assert_eq!(
        got,
        (HEALTHY.to_string(), Vec::new()),
        "case {case:?}: expected the shared source to stay healthy, got {got:?}"
    );
}

/// Plant one `CUSTOM` view of this account drawing from `sources`, around the
/// writers: a view whose own source chain leads back to it is a shape every
/// writer of a source list refuses, so the only way a store holds one is a
/// record written straight into it.
fn plant_drawing(engine: &Arc<engine::InMemoryEngine>, arn: &str, sources: &[String]) {
    crate::billing_views::plant_view(engine, arn, |view| {
        view.billing_view_type = "CUSTOM".to_string();
        view.name = arn.rsplit('/').next().unwrap_or("cyclic").to_string();
        view.description = None;
        view.source_views = sources.to_vec();
        view.tags.clear();
    });
}

#[tokio::test]
async fn a_stored_cycle_is_answered_rather_than_walked_for_ever() {
    // The one source the derivation cannot resolve is a view the chain leads back
    // to, which contributes nothing rather than looping: the rows are a two-view
    // cycle and a three-view one, both planted around the writers that refuse
    // them, and each view of them still answers its read.
    let (router, engine) = emulator_with_engine();

    let two: Vec<String> = (0..2)
        .map(|index| format!("arn:aws:billing::000000000000:billingview/cycle-two-{index}"))
        .collect();
    let three: Vec<String> = (0..3)
        .map(|index| format!("arn:aws:billing::000000000000:billingview/cycle-three-{index}"))
        .collect();

    for (case, ring) in [("a two-view cycle", &two), ("a three-view cycle", &three)] {
        for (index, arn) in ring.iter().enumerate() {
            let next = ring[(index + 1) % ring.len()].clone();
            plant_drawing(&engine, arn, std::slice::from_ref(&next));
        }
        for arn in ring.iter() {
            let got = health_of(&router, case, arn).await;
            assert_eq!(
                got,
                (HEALTHY.to_string(), Vec::new()),
                "case {case:?}: expected {arn} to be answered with the health of a view \
                 depending on nothing unsound, got {got:?}"
            );
        }
    }
}
