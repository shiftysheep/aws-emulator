// SPDX-License-Identifier: CC0-1.0

//! The GAME SERVER GROUP listing contract, over the wire: `ListGameServerGroups` reports the
//! groups `CreateGameServerGroup` stored and hands them out in sequential pages.
//!
//! THE RULE UNDER TEST: a reporting list answers the stored collection — every group the store
//! holds, each the SAME record the group's own `DescribeGameServerGroup` serves and none it does
//! not — in a stable order, and pages it, where a `Limit` bounds the page, the `NextToken` the
//! page hands back resumes exactly where it ended, and a token this collection did not issue is
//! refused rather than read as an offset into it. Listing changes nothing a later caller sees.
//!
//! The harness (`GameLift`, `gamelift_arn`) is the one `hosting_loop.rs` defines and drives the
//! production dispatch path with; the create request and the single-group read are
//! `game_server_groups.rs`'.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::game_server_groups::{create_request, described, INSTANCE_TYPES};
use crate::hosting_loop::{gamelift_arn, GameLift};

/// The modelled maximum length of `GameServerGroup$GameServerGroupName` (`smithy_query
/// shape=GameServerGroupName`: len 1..128), so one row stores a group at that bound.
const MAX_NAME_LENGTH: usize = 128;

/// How long a wait for a condition may run before the test gives up. Generous on purpose: what
/// is asserted is the condition, never the wall clock.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long to leave between two looks at a condition that has not held yet.
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// The groups `ListGameServerGroups` reports for `request`, which must be served.
async fn listed_groups(gamelift: &GameLift, request: Value) -> Vec<Value> {
    let listed = gamelift.ok("ListGameServerGroups", request).await;
    listed["GameServerGroups"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("ListGameServerGroups must report a list, got {listed}"))
}

/// The `GameServerGroupName`s `ListGameServerGroups` reports for `request`, in the order it
/// reports them.
async fn listed_names(gamelift: &GameLift, request: Value) -> Vec<String> {
    listed_groups(gamelift, request)
        .await
        .iter()
        .map(name_of)
        .collect()
}

/// The name a reported group carries.
fn name_of(group: &Value) -> String {
    group["GameServerGroupName"]
        .as_str()
        .unwrap_or_else(|| panic!("a reported group names itself, got {group}"))
        .to_string()
}

/// One group to store before the rows below are asserted: the name it is created under and the
/// members laid over [`create_request`].
struct Stored {
    case: &'static str,
    name: String,
    stated: Value,
}

/// The groups the reporting rows are asserted against. They differ along what the list has to
/// carry: a group that states no optional property at all, one that states every one of them
/// (its own policies, weights, subnets, scaling policy and tags), and one whose name sits at the
/// modelled maximum length.
fn stored_groups() -> Vec<Stored> {
    vec![
        Stored {
            case: "a group stating no optional property",
            name: "listing-defaults".to_string(),
            stated: json!({}),
        },
        Stored {
            case: "a group stating every optional property",
            name: "listing.every-property".to_string(),
            stated: json!({
                "BalancingStrategy": "ON_DEMAND_ONLY",
                "GameServerProtectionPolicy": "FULL_PROTECTION",
                "InstanceDefinitions": [
                    {"InstanceType": INSTANCE_TYPES[0], "WeightedCapacity": "4"},
                    {"InstanceType": INSTANCE_TYPES[1], "WeightedCapacity": "11"},
                ],
                "VpcSubnets": ["subnet-0123456789abcdef0"],
                "AutoScalingPolicy": {
                    "EstimatedInstanceWarmup": 60,
                    "TargetTrackingConfiguration": {"TargetValue": 80.0},
                },
                "Tags": [{"Key": "owner", "Value": "liveops"}],
            }),
        },
        Stored {
            case: "a name at the modelled maximum length",
            name: "n".repeat(MAX_NAME_LENGTH),
            // The launch template name is modelled len 3..128 of its own, so this row names a
            // short one rather than one derived from the group's longest-possible name.
            stated: json!({"LaunchTemplate": {"LaunchTemplateName": "listing-longest"}}),
        },
    ]
}

/// A row's whole create request: the base one with the members the row states laid over it.
fn stated_request(row: &Stored) -> Value {
    let mut request = create_request(&row.name);
    for (member, value) in row
        .stated
        .as_object()
        .expect("the stated members are an object")
    {
        request[member] = value.clone();
    }
    request
}

/// The listed groups once every activation the creates owe has settled, so nothing further is
/// due on any of them and two reads can only agree. Waits for the CONDITION, never for a span.
async fn settled_list(gamelift: &GameLift, expected: usize) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let groups = listed_groups(gamelift, json!({})).await;
        let settled = groups.len() == expected
            && groups
                .iter()
                // "NEW - Amazon GameLift Servers FleetIQ has validated the
                // CreateGameServerGroup() request": the status a group leaves once the
                // activation its create started comes due.
                .all(|group| group["Status"].as_str() != Some("NEW"));
        if settled {
            return groups;
        }
        assert!(
            Instant::now() < deadline,
            "the stored groups never settled: expected {expected} settled groups, got {groups:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The list reports every stored group, as that group's own describe serves it, and nothing a
/// create did not store.
#[tokio::test]
async fn the_list_reports_every_stored_group_as_its_describe_serves_it() {
    let gamelift = GameLift::new();

    // A fresh store holds no groups, so the list is an empty collection rather than a refusal
    // or a missing member, and there is no page after it.
    let empty = gamelift.ok("ListGameServerGroups", json!({})).await;
    assert_eq!(
        empty["GameServerGroups"].as_array(),
        Some(&Vec::<Value>::new()),
        "a store holding no game server groups must report an empty collection, got {empty}"
    );
    assert!(
        empty["NextToken"].is_null(),
        "a list that reported the whole collection must hand out no token, got {empty}"
    );

    let stored = stored_groups();
    for row in &stored {
        gamelift
            .ok("CreateGameServerGroup", stated_request(row))
            .await;
    }

    let listed = settled_list(&gamelift, stored.len()).await;
    let mut reported: Vec<String> = listed.iter().map(name_of).collect();
    reported.sort();
    let mut expected: Vec<String> = stored.iter().map(|row| row.name.clone()).collect();
    expected.sort();
    assert_eq!(
        reported, expected,
        "the list must report exactly the stored groups, got {reported:?}"
    );

    // Each reported record is the STORED one: what the group's own describe serves, under
    // either form of `GameServerGroupNameOrArn`, member for member.
    for row in &stored {
        let case = row.case;
        let group = listed
            .iter()
            .find(|group| name_of(group) == row.name)
            .unwrap_or_else(|| panic!("case {case:?}: the list must report {}", row.name));
        let arn = gamelift_arn(&format!("gameservergroup/{}", row.name));
        for selector in [row.name.as_str(), arn.as_str()] {
            let read = described(&gamelift, case, selector).await;
            assert_eq!(
                &read, group,
                "case {case:?}: DescribeGameServerGroup({selector}) and the list must serve the \
                 one stored record, got {read} against {group}"
            );
        }
    }

    // Listing the groups changed nothing: the same list, run again, reports exactly the same
    // collection in the same order.
    let again = listed_groups(&gamelift, json!({})).await;
    assert_eq!(
        again, listed,
        "listing the groups must not change what a later list reports, got {again:?}"
    );

    // The store holds the account's groups under their names and a describe serves one
    // whatever Region it is asked in, so a list served in another Region reports the same
    // collection rather than hiding groups the describe still reports.
    let elsewhere = gamelift
        .ok_in("eu-west-1", "ListGameServerGroups", json!({}))
        .await;
    assert_eq!(
        elsewhere["GameServerGroups"].as_array(),
        Some(&listed),
        "a list served in another Region must report the groups a describe still serves, got \
         {elsewhere}"
    );
}

/// The list pages the collection it reports: a `Limit` bounds the page, the `NextToken` it hands
/// back resumes exactly where that page ended, and a token this collection did not issue is
/// refused.
#[tokio::test]
async fn the_list_pages_the_collection_and_refuses_a_foreign_token() {
    let gamelift = GameLift::new();
    // Seven groups, so a page size divides the collection evenly for some rows and leaves a
    // partial last page for others.
    let count = 7;
    for index in 0..count {
        gamelift
            .ok(
                "CreateGameServerGroup",
                create_request(&format!("paged-{index}")),
            )
            .await;
    }

    // The order the unpaged list reports is the order a paged walk must reproduce.
    let whole = listed_names(&gamelift, json!({})).await;
    assert_eq!(
        whole.len(),
        count,
        "the unpaged list must report every stored group, got {whole:?}"
    );
    // The rows differ along the page size: one record at a time, sizes that divide the
    // collection and sizes that do not, the collection's own size, and a size past it.
    for page_size in [1_usize, 2, 3, 7, 50] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({"Limit": page_size});
            if let Some(token) = &token {
                request["NextToken"] = json!(token);
            }
            let response = gamelift.ok("ListGameServerGroups", request).await;
            let page = response["GameServerGroups"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert!(
                page.len() <= page_size,
                "case page size {page_size}: a page must hold at most Limit groups, got {}",
                page.len()
            );
            walked.extend(page.iter().map(name_of));
            match response["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, whole,
            "case page size {page_size}: the paged walk must report every group once, in the \
             order the unpaged list reports, got {walked:?}"
        );
    }

    // A token minted for another collection is not an offset into this one, and neither is a
    // value this service never issued.
    gamelift
        .ok("CreateLocation", json!({"LocationName": "custom-groups"}))
        .await;
    let other = gamelift.ok("ListLocations", json!({"Limit": 1})).await;
    let mut tokens = vec!["not-a-token-this-service-issued".to_string()];
    tokens.extend(other["NextToken"].as_str().map(str::to_string));
    for token in tokens {
        let (status, code) = gamelift
            .err("ListGameServerGroups", json!({"NextToken": token}))
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case token {token:?}: a token this collection did not issue must be refused, got \
             {status} {code}"
        );
    }

    // `Limit` is modelled `PositiveInteger` with range min 1 (`smithy_query
    // operation=ListGameServerGroups`), so the bound is the model's: the minimum itself is
    // served above and anything below it is refused by the boundary walk.
    for limit in [0, -1] {
        let (status, code) = gamelift
            .err("ListGameServerGroups", json!({"Limit": limit}))
            .await;
        assert_eq!(
            status, 400,
            "case Limit {limit}: a Limit below the modelled minimum must be refused with 400, got \
             {status} {code}"
        );
    }

    // The refused calls stored nothing and reported nothing: the collection is still the groups
    // the creates made.
    assert_eq!(
        listed_names(&gamelift, json!({})).await,
        whole,
        "the refused calls must leave the collection as it was"
    );
}
