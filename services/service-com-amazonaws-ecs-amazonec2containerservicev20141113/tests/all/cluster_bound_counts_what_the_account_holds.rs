// SPDX-License-Identifier: CC0-1.0

//! What this emulator's own bound on stored clusters is a bound ON, driven end to end over the
//! wire in [`crate::ecs_wire`] — so every value asserted is read back through `CreateCluster`,
//! `DescribeClusters`, `ListClusters` and `DeleteCluster`.
//!
//! # The rule under test
//!
//! `DeleteCluster` "deletes the specified cluster", and the record it leaves behind is only a
//! report of that delete: `Cluster$status` `INACTIVE` is "the cluster has been deleted", and
//! "clusters with an INACTIVE status may remain discoverable in your account for a period of
//! time". `DeleteCluster`'s own `clusterCount` is read after the delete landed, so the cluster
//! it deleted is already out of the count. So:
//!
//! > **The store's cluster bound is a bound on the clusters the account HOLDS.** A client that
//! > deletes a cluster before creating the next holds one cluster at a time however many it has
//! > been through, so every one of those creates is served — the tombstone of a cluster it
//! > already deleted never stands between it and its next create — while an account that really
//! > holds that many clusters at once is refused the next one, and gets it as soon as it deletes
//! > one of them.
//!
//! Which matters because the clusters a client's own deploys create are not only the ones it
//! calls `CreateCluster` for itself: a cluster declared in a CloudFormation stack is created by
//! the same call, and a refusal there is one no client ever sees as a refusal — the stack simply
//! has no cluster, and everything the client then polls for in it waits for capacity that can
//! never arrive.
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over: HOW a client goes through clusters —
//! one name created and deleted over and over, a fresh name each time, and a fresh name against
//! a different Region's endpoint each time (the bound is one budget for the whole store, so a
//! client that spreads its clusters over Regions is going through the same budget).

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, service, string};
use crate::region_scoped_ecs_state::{ok_in, refusal_in};

/// The bound itself, read from the crate rather than written out, so the rows below follow it
/// wherever it is set.
const BOUND: usize =
    service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::MAX_CLUSTERS;

/// How many clusters past the bound each row goes through, so every row proves the bound is no
/// ceiling on a client that deletes as it goes.
const PAST_THE_BOUND: usize = 3;

/// The Region a row that names one Region signs for.
const HOME: &str = "us-west-2";

/// The Regions a row that spreads its clusters signs for in turn.
const SPREAD: [&str; 4] = ["us-west-2", "us-east-2", "eu-west-1", "ap-northeast-1"];

/// `Cluster$status` of a cluster the account holds.
const ACTIVE: &str = "ACTIVE";

/// `Cluster$status` of one it has deleted — "the cluster has been deleted".
const INACTIVE: &str = "INACTIVE";

/// One row: how it names the cluster of each turn, and which endpoint it signs that turn for.
struct Row {
    case: &'static str,
    /// Whether each turn uses a fresh name or re-uses the one before it.
    fresh_name: bool,
    /// Whether each turn is signed for the next Region of [`SPREAD`] rather than for [`HOME`].
    spread: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "one cluster name, created and deleted over and over",
        fresh_name: false,
        spread: false,
    },
    Row {
        case: "a fresh cluster name each turn, all in one Region",
        fresh_name: true,
        spread: false,
    },
    Row {
        case: "a fresh cluster name each turn, against a different Region's endpoint",
        fresh_name: true,
        spread: true,
    },
];

/// The status `region`'s endpoint reports for the cluster `name`, and `None` where it resolves
/// no record of that name at all.
async fn reported_status(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    case: &str,
) -> Option<String> {
    let body = ok_in(
        router,
        region,
        "DescribeClusters",
        json!({ "clusters": [name] }),
        case,
    )
    .await;
    list(&body, "clusters", case)
        .first()
        .map(|cluster| string(cluster, "status", case))
}

/// RULE: a client that deletes a cluster before creating the next is never refused, however
/// many clusters it goes through — the bound counts the clusters the account HOLDS, and the
/// tombstone of a deleted one is not one of them.
#[tokio::test]
async fn going_through_clusters_one_at_a_time_is_never_refused() {
    for row in ROWS {
        let case = row.case;
        // Each row goes through its clusters on a store of its own, so what it is refused (or
        // not) can only be about the clusters it created itself.
        let router = service();
        let turns = BOUND + PAST_THE_BOUND;
        for turn in 0..turns {
            let name = match row.fresh_name {
                true => format!("held-{turn}"),
                false => "held-reused".to_string(),
            };
            let region = match row.spread {
                true => SPREAD[turn % SPREAD.len()],
                false => HOME,
            };
            let created = ok_in(
                &router,
                region,
                "CreateCluster",
                json!({ "clusterName": name }),
                case,
            )
            .await;
            assert_eq!(
                string(&created["cluster"], "status", case),
                ACTIVE,
                "case {case:?}: turn {turn} of {turns} must create an active cluster, got \
                 {created}"
            );
            // And the account holds exactly the one cluster it has not deleted yet.
            assert_eq!(
                created["clusterCount"].as_i64(),
                Some(1),
                "case {case:?}: turn {turn} must leave the account holding one cluster, got \
                 {created}"
            );
            let deleted = ok_in(
                &router,
                region,
                "DeleteCluster",
                json!({ "cluster": name }),
                case,
            )
            .await;
            assert_eq!(
                (
                    string(&deleted["cluster"], "status", case),
                    deleted["clusterCount"].as_i64(),
                ),
                (INACTIVE.to_string(), Some(0)),
                "case {case:?}: turn {turn} must leave a tombstone and no held cluster, got \
                 {deleted}"
            );
            // The tombstone of the cluster just deleted is still discoverable, which is the
            // record the bound must not be counting.
            assert_eq!(
                reported_status(&router, region, &name, case).await,
                Some(INACTIVE.to_string()),
                "case {case:?}: turn {turn} must leave its tombstone discoverable"
            );
        }
        // Nothing of all that is a cluster the account holds.
        let listed = ok_in(
            &router,
            HOME,
            "ListClusters",
            json!({ "maxResults": 100 }),
            case,
        )
        .await;
        assert!(
            list(&listed, "clusterArns", case).is_empty(),
            "case {case:?}: every cluster was deleted, so the account lists none, got {listed}"
        );
    }
}

/// The same bound read from the other side: an account that really HOLDS that many clusters is
/// refused the next one, in the refusal that names the bound — and gets it the moment it deletes
/// one of them, which is what that refusal tells it to do.
#[tokio::test]
async fn an_account_holding_the_bound_is_refused_until_it_deletes_one() {
    let case = "an account holding the whole bound";
    let router = service();
    for index in 0..BOUND {
        let region = SPREAD[index % SPREAD.len()];
        ok_in(
            &router,
            region,
            "CreateCluster",
            json!({ "clusterName": format!("filler{index}") }),
            case,
        )
        .await;
    }
    let (code, message) = refusal_in(
        &router,
        HOME,
        "CreateCluster",
        json!({ "clusterName": "onemore" }),
        case,
    )
    .await;
    assert_eq!(
        code, "ClientException",
        "case {case:?}: the bound must refuse the create, got {code} with {message:?}"
    );
    assert!(
        message.contains(&BOUND.to_string()),
        "case {case:?}: the refusal must name the bound {BOUND}, got {message:?}"
    );
    assert_eq!(
        reported_status(&router, HOME, "onemore", case).await,
        None,
        "case {case:?}: the refused create must have stored nothing"
    );

    // "delete one before creating another" is what the refusal says, so it is what works.
    ok_in(
        &router,
        SPREAD[0],
        "DeleteCluster",
        json!({ "cluster": "filler0" }),
        case,
    )
    .await;
    let created = ok_in(
        &router,
        HOME,
        "CreateCluster",
        json!({ "clusterName": "onemore" }),
        case,
    )
    .await;
    assert_eq!(
        string(&created["cluster"], "status", case),
        ACTIVE,
        "case {case:?}: the create after the delete must be served, got {created}"
    );
}
