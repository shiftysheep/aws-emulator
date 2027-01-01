// SPDX-License-Identifier: CC0-1.0

//! The GAME SERVER GROUPS `CreateGameServerGroup` creates, over the wire, read back through
//! `DescribeGameServerGroup`.
//!
//! THE RULE UNDER TEST: a create persists one game server group under the name it was asked
//! for, reports it in `NEW` with the values the service decided for every property the request
//! left out, and every later read of that group — by name or by its ARN — answers the SAME
//! record; a request that cannot describe a group (a launch source naming no template or two,
//! a capacity range running backwards, instance definitions naming one type twice, tags
//! assigning one key twice) stores nothing and is refused, and a name a group already holds is
//! a conflict rather than a second group.
//!
//! The ACTIVATION the group is in the middle of — which is what creates the Auto Scaling group
//! the game server group is linked to — is asserted here only where it FAILS: this emulator
//! mounts GameLift alone, so the service that owns Auto Scaling groups is not there to create
//! one, and `GameServerGroup$Status` documents what a group whose activation failed reaches
//! ("`ERROR` - The asynchronous processes of activating or deleting a game server group has
//! failed, resulting in an error state"). The successful path — an Auto Scaling group really
//! created, really holding the launch template the group named, and its ARN reported once the
//! group is `ACTIVE` — needs three services and is asserted by the suite beside this one,
//! `game_server_group_auto_scaling_group.rs`, which mounts them on one engine.
//!
//! The harness (`GameLift`, `error_code`, `error_message`, …) is the one `hosting_loop.rs`
//! defines and drives the production dispatch path with.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::hosting_loop::{error_code, error_message, gamelift_arn, GameLift};

/// Two instance types the model admits for a game server group (`smithy_query
/// shape=GameServerGroupInstanceType`), which is the fewest a group may define.
pub(crate) const INSTANCE_TYPES: [&str; 2] = ["c5.large", "m5.large"];

/// An IAM role ARN of the form the modelled `IamRoleArn` requires
/// (`^arn:.*:role\/[\w+=,.@-]+$`).
pub(crate) fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{}:role/{role}", engine::emulator_account_id())
}

/// How long a wait for a condition may run before the test gives up. Generous on purpose:
/// what is asserted is the condition, never the wall clock.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long to leave between two looks at a condition that has not held yet.
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// A create request naming the two members every group needs beyond its name: the role and the
/// launch template its instances come up from, plus the capacity range and the instance
/// definitions.
pub(crate) fn create_request(name: &str) -> Value {
    json!({
        "GameServerGroupName": name,
        "RoleArn": role_arn("gamelift-fleetiq"),
        "MinSize": 1,
        "MaxSize": 4,
        "LaunchTemplate": {"LaunchTemplateName": format!("{name}-template")},
        "InstanceDefinitions": INSTANCE_TYPES
            .iter()
            .map(|instance_type| json!({"InstanceType": instance_type}))
            .collect::<Vec<Value>>(),
    })
}

/// The group a read of `selector` reports, which must be served.
pub(crate) async fn described(gamelift: &GameLift, case: &str, selector: &str) -> Value {
    let body = gamelift
        .ok(
            "DescribeGameServerGroup",
            json!({"GameServerGroupName": selector}),
        )
        .await;
    assert!(
        body["GameServerGroup"].is_object(),
        "case {case:?}: DescribeGameServerGroup({selector}) must report the group, got {body}"
    );
    body["GameServerGroup"].clone()
}

/// One row of the round-trip table: what the request states beyond [`create_request`], and the
/// properties the stored group must then carry.
struct Row {
    case: &'static str,
    name: &'static str,
    /// Members laid over the base request.
    stated: fn() -> Value,
    /// `BalancingStrategy` the group must report.
    balancing_strategy: &'static str,
    /// `GameServerProtectionPolicy` the group must report.
    protection_policy: &'static str,
    /// The capacity weight each instance definition must report, in order.
    weights: &'static [&'static str],
}

/// A request that states nothing beyond the base one.
fn nothing_further() -> Value {
    json!({})
}

/// A request that states every optional property: both policies, a weight on one definition,
/// the subnets the instances are placed in, a scaling policy and tags.
fn every_property() -> Value {
    json!({
        "BalancingStrategy": "ON_DEMAND_ONLY",
        "GameServerProtectionPolicy": "FULL_PROTECTION",
        "InstanceDefinitions": [
            {"InstanceType": INSTANCE_TYPES[0], "WeightedCapacity": "2"},
            {"InstanceType": INSTANCE_TYPES[1], "WeightedCapacity": "17"},
        ],
        "VpcSubnets": ["subnet-0123456789abcdef0"],
        "AutoScalingPolicy": {
            "EstimatedInstanceWarmup": 60,
            "TargetTrackingConfiguration": {"TargetValue": 75.0},
        },
        "Tags": [{"Key": "owner", "Value": "liveops"}],
    })
}

/// A request that states only the Spot strategy that is also the default, and a weight on just
/// one of its definitions.
fn spot_only_with_one_weight() -> Value {
    json!({
        "BalancingStrategy": "SPOT_ONLY",
        "InstanceDefinitions": [
            {"InstanceType": INSTANCE_TYPES[0], "WeightedCapacity": "3"},
            {"InstanceType": INSTANCE_TYPES[1]},
        ],
    })
}

const ROWS: &[Row] = &[
    Row {
        case: "a group stating no optional property at all",
        name: "fleetiq-defaults",
        stated: nothing_further,
        // `BalancingStrategy`: "SPOT_PREFERRED - (default value)".
        balancing_strategy: "SPOT_PREFERRED",
        // `GameServerProtectionPolicy`: "set to NO_PROTECTION by default".
        protection_policy: "NO_PROTECTION",
        // "If no weight value is specified for an instance type, it is set to the default
        // value 1".
        weights: &["1", "1"],
    },
    Row {
        case: "a group stating every optional property, including its own weights",
        name: "fleetiq.every-property",
        stated: every_property,
        balancing_strategy: "ON_DEMAND_ONLY",
        protection_policy: "FULL_PROTECTION",
        weights: &["2", "17"],
    },
    Row {
        case: "a group buying Spot capacity only, weighting one of its two types",
        name: "fleetiq-spot-only",
        stated: spot_only_with_one_weight,
        balancing_strategy: "SPOT_ONLY",
        protection_policy: "NO_PROTECTION",
        weights: &["3", "1"],
    },
];

/// A create stores one group and every read of it answers that record.
#[tokio::test]
async fn a_created_game_server_group_round_trips_through_its_describe() {
    for row in ROWS {
        let case = row.case;
        let gamelift = GameLift::new();
        let created = gamelift
            .ok("CreateGameServerGroup", stated_request(row))
            .await;
        let group = created["GameServerGroup"].clone();

        let expected_arn = gamelift_arn(&format!("gameservergroup/{}", row.name));
        assert_eq!(
            group["GameServerGroupName"].as_str(),
            Some(row.name),
            "case {case:?}: expected the group to be named {}, got {group}",
            row.name
        );
        assert_eq!(
            group["GameServerGroupArn"].as_str(),
            Some(expected_arn.as_str()),
            "case {case:?}: expected the ARN {expected_arn}, got {group}"
        );
        assert_eq!(
            group["RoleArn"].as_str(),
            Some(role_arn("gamelift-fleetiq").as_str()),
            "case {case:?}: expected the role the request named, got {group}"
        );
        // "NEW - Amazon GameLift Servers FleetIQ has validated the CreateGameServerGroup()
        // request."
        assert_eq!(
            group["Status"].as_str(),
            Some("NEW"),
            "case {case:?}: expected the created group in NEW, got {group}"
        );
        // "The Amazon EC2 Auto Scaling group ARN is initially null, since the group has not
        // yet been created."
        assert!(
            group["AutoScalingGroupArn"].is_null(),
            "case {case:?}: expected no AutoScalingGroupArn on the created group, got {group}"
        );
        assert_eq!(
            group["BalancingStrategy"].as_str(),
            Some(row.balancing_strategy),
            "case {case:?}: expected the balancing strategy {}, got {group}",
            row.balancing_strategy
        );
        assert_eq!(
            group["GameServerProtectionPolicy"].as_str(),
            Some(row.protection_policy),
            "case {case:?}: expected the protection policy {}, got {group}",
            row.protection_policy
        );
        let definitions = group["InstanceDefinitions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected InstanceDefinitions, got {group}"));
        let reported: Vec<(String, String)> = definitions
            .iter()
            .map(|definition| {
                (
                    definition["InstanceType"].as_str().unwrap_or("").to_string(),
                    definition["WeightedCapacity"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                )
            })
            .collect();
        let expected: Vec<(String, String)> = INSTANCE_TYPES
            .iter()
            .zip(row.weights)
            .map(|(instance_type, weight)| ((*instance_type).to_string(), (*weight).to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the instance definitions {expected:?}, got {reported:?}"
        );
        // "A list of activities that are currently suspended for this game server group. If
        // this property is empty, all activities are occurring."
        assert!(
            group["SuspendedActions"].is_null(),
            "case {case:?}: expected a new group to suspend no activity, got {group}"
        );
        assert!(
            group["CreationTime"].is_number() && group["LastUpdatedTime"].is_number(),
            "case {case:?}: expected both timestamps on the created group, got {group}"
        );

        // Read back by NAME and by ARN: "provide a group name or ARN value" selects the same
        // group, and what it reports is the record the create stored.
        for selector in [row.name, expected_arn.as_str()] {
            let read = described(&gamelift, case, selector).await;
            for member in [
                "GameServerGroupName",
                "GameServerGroupArn",
                "RoleArn",
                "BalancingStrategy",
                "GameServerProtectionPolicy",
                "InstanceDefinitions",
                "CreationTime",
            ] {
                assert_eq!(
                    read[member], group[member],
                    "case {case:?}: DescribeGameServerGroup({selector}) must report the stored \
                     {member}, got {read} after {group}"
                );
            }
        }

        // The tags a create carried are the group's own, reachable at the ARN it reported.
        let listed = gamelift
            .ok("ListTagsForResource", json!({"ResourceARN": &expected_arn}))
            .await;
        let expected_tags = (row.stated)()["Tags"].clone();
        if expected_tags.is_array() {
            assert_eq!(
                listed["Tags"], expected_tags,
                "case {case:?}: expected the group's own tags at {expected_arn}, got {listed}"
            );
        } else {
            assert_eq!(
                listed["Tags"].as_array().map(Vec::len).unwrap_or_default(),
                0,
                "case {case:?}: expected no tags on an untagged group, got {listed}"
            );
        }
    }
}

/// A row's whole create request: the base one with the members the row states laid over it.
fn stated_request(row: &Row) -> Value {
    let mut request = create_request(row.name);
    for (member, value) in (row.stated)()
        .as_object()
        .expect("the stated members are an object")
    {
        request[member] = value.clone();
    }
    request
}

/// The group named `name` once the activation its create owes has settled, so nothing further
/// is due on it. Waits for the CONDITION, never for a span.
async fn settled_group(gamelift: &GameLift, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let group = described(gamelift, case, name).await;
        if group["Status"].as_str() != Some("NEW") {
            return group;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group's activation never settled out of NEW, got {group}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// A read REPORTS the stored group: the only state it settles is the status change the clock
/// had already made due, so once a group's activation has settled every read of it answers the
/// SAME group — by either form of `GameServerGroupNameOrArn`, and however often it is read.
#[tokio::test]
async fn reading_a_game_server_group_changes_nothing_a_later_read_reports() {
    for row in ROWS {
        let case = row.case;
        let gamelift = GameLift::new();
        gamelift
            .ok("CreateGameServerGroup", stated_request(row))
            .await;

        let settled = settled_group(&gamelift, case, row.name).await;
        let arn = gamelift_arn(&format!("gameservergroup/{}", row.name));
        // "To get attributes for a game server group, provide a group name or ARN value": the
        // two forms select the one group, and reading it leaves the next caller the same group
        // — including the status the activation settled into and the instant it settled at.
        for selector in [row.name, arn.as_str(), row.name] {
            let read = described(&gamelift, case, selector).await;
            assert_eq!(
                read, settled,
                "case {case:?}: DescribeGameServerGroup({selector}) must report the same group a \
                 later read reports, got {read} after {settled}"
            );
        }
    }
}

/// One refusal row: the request, and the error code and message text it must be refused with.
struct Refusal {
    case: &'static str,
    /// Members laid over the base request for the group named `refused`.
    stated: fn() -> Value,
    code: &'static str,
    /// A fragment the refusal's message must carry, which is what tells the caller what to fix.
    message: &'static str,
}

/// A launch source naming no template at all.
fn launch_template_naming_nothing() -> Value {
    json!({"LaunchTemplate": {"Version": "3"}})
}

/// A launch source naming a template twice over.
fn launch_template_naming_both() -> Value {
    json!({"LaunchTemplate": {
        "LaunchTemplateId": "lt-0123456789abcdef0",
        "LaunchTemplateName": "refused-template",
    }})
}

/// A capacity range whose minimum is above its maximum.
fn capacity_range_backwards() -> Value {
    json!({"MinSize": 5, "MaxSize": 2})
}

/// Definitions naming one instance type twice.
fn one_instance_type_twice() -> Value {
    json!({"InstanceDefinitions": [
        {"InstanceType": INSTANCE_TYPES[0]},
        {"InstanceType": INSTANCE_TYPES[0]},
    ]})
}

/// Tags assigning one key two values.
fn one_tag_key_twice() -> Value {
    json!({"Tags": [
        {"Key": "owner", "Value": "liveops"},
        {"Key": "owner", "Value": "platform"},
    ]})
}

const REFUSALS: &[Refusal] = &[
    Refusal {
        case: "a launch template naming neither an id nor a name",
        stated: launch_template_naming_nothing,
        code: "InvalidRequestException",
        message: "LaunchTemplate must specify either LaunchTemplateId or LaunchTemplateName.",
    },
    Refusal {
        case: "a launch template naming both an id and a name",
        stated: launch_template_naming_both,
        code: "InvalidRequestException",
        message: "LaunchTemplate must specify either LaunchTemplateId or LaunchTemplateName.",
    },
    Refusal {
        case: "a capacity range whose minimum is above its maximum",
        stated: capacity_range_backwards,
        code: "InvalidRequestException",
        message: "MinSize (5) must be less than or equal to MaxSize (2).",
    },
    Refusal {
        case: "instance definitions naming one type twice",
        stated: one_instance_type_twice,
        code: "InvalidRequestException",
        message: "InstanceDefinitions names the instance type c5.large more than once",
    },
    Refusal {
        case: "tags assigning one key two values",
        stated: one_tag_key_twice,
        code: "InvalidRequestException",
        message: "Tags assigns the key owner more than once",
    },
];

/// A request that cannot describe a group is refused, and stores nothing.
#[tokio::test]
async fn a_request_that_cannot_describe_a_group_stores_nothing() {
    let gamelift = GameLift::new();
    for refusal in REFUSALS {
        let case = refusal.case;
        let mut request = create_request("refused");
        for (member, value) in (refusal.stated)()
            .as_object()
            .expect("the stated members are an object")
        {
            request[member] = value.clone();
        }
        let (status, body) = gamelift.call("CreateGameServerGroup", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            refusal.code,
            "case {case:?}: expected the error code {}, got body {body}",
            refusal.code
        );
        let message = error_message(&body);
        assert!(
            message.contains(refusal.message),
            "case {case:?}: expected a message carrying {:?}, got {message:?}",
            refusal.message
        );
        // Nothing was stored for the refused name: the group's own describe answers that it
        // was never created.
        let (status, read) = gamelift
            .call(
                "DescribeGameServerGroup",
                &json!({"GameServerGroupName": "refused"}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a refused create must leave no group behind, got {status} with body \
             {read}"
        );
        assert_eq!(
            error_code(&read),
            "NotFoundException",
            "case {case:?}: expected NotFoundException for the refused name, got {read}"
        );
    }
}

/// An update whose instance definitions cannot describe a group is refused the way the create
/// that states the same list is, and the group keeps the definitions it holds.
#[tokio::test]
async fn an_update_that_cannot_describe_a_group_changes_nothing() {
    let case = "an update naming one instance type twice";
    let gamelift = GameLift::new();
    let name = "fleetiq-update-refused";
    let created = gamelift
        .ok("CreateGameServerGroup", create_request(name))
        .await;
    let held = created["GameServerGroup"]["InstanceDefinitions"].clone();

    // "The instance definitions must specify at least two different instance types": a list
    // naming one type twice does not define two, whichever operation states it.
    let (status, body) = gamelift
        .call(
            "UpdateGameServerGroup",
            &json!({
                "GameServerGroupName": name,
                "InstanceDefinitions": [
                    {"InstanceType": INSTANCE_TYPES[0]},
                    {"InstanceType": INSTANCE_TYPES[0], "WeightedCapacity": "2"},
                ],
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidRequestException",
        "case {case:?}: expected InvalidRequestException, got {body}"
    );
    let message = error_message(&body);
    let expected = format!(
        "InstanceDefinitions names the instance type {} more than once",
        INSTANCE_TYPES[0]
    );
    assert!(
        message.contains(&expected),
        "case {case:?}: expected a message carrying {expected:?}, got {message:?}"
    );

    // The refused update wrote nothing: the group still defines what the create stored.
    let read = described(&gamelift, case, name).await;
    assert_eq!(
        read["InstanceDefinitions"], held,
        "case {case:?}: a refused update must leave the stored definitions as they were ({held}), \
         got {read}"
    );
}

/// A name a group already holds is a conflict, and the stored group is left as it was.
#[tokio::test]
async fn a_name_a_group_already_holds_is_a_conflict() {
    let gamelift = GameLift::new();
    let name = "fleetiq-conflict";
    let created = gamelift
        .ok("CreateGameServerGroup", create_request(name))
        .await;

    // A second create under the same name, differing in the capacity it asks for, so a group
    // that HAD been replaced would be visible as the new bounds in the Auto Scaling group.
    let mut again = create_request(name);
    again["MaxSize"] = json!(9);
    let (status, body) = gamelift.call("CreateGameServerGroup", &again).await;
    assert_eq!(
        status, 400,
        "a second create under a held name must be refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "ConflictException",
        "expected ConflictException for a held name, got {body}"
    );
    let message = error_message(&body);
    assert!(
        message.contains(&format!("A game server group named {name} already exists")),
        "expected the refusal to name the group, got {message:?}"
    );

    let read = described(&gamelift, "a held name", name).await;
    assert_eq!(
        read["CreationTime"], created["GameServerGroup"]["CreationTime"],
        "the stored group must be the one the first create made, got {read}"
    );
}

/// A `GameServerGroupNameOrArn` no group is stored under is reported as not found, whichever
/// form it takes and whichever operation was addressed at it — and the refusal names the
/// group's own ARN rather than the form the request used.
#[tokio::test]
async fn an_unknown_game_server_group_is_reported_as_not_found() {
    let gamelift = GameLift::new();
    // The rows differ along the form the selector takes and how far it is from a stored
    // group: a bare name, this service's own ARN for that name, an ARN of another Region, and
    // an ARN of another partition — every one of them naming the same group.
    let selectors: [String; 4] = [
        "no-such-group".to_string(),
        gamelift_arn("gameservergroup/no-such-group"),
        format!(
            "arn:aws:gamelift:eu-west-1:{}:gameservergroup/no-such-group",
            engine::emulator_account_id()
        ),
        "arn:aws-us-gov:gamelift:us-gov-west-1:111122223333:gameservergroup/no-such-group"
            .to_string(),
    ];
    // The rows differ along the operation addressed at the missing group: every one of them
    // takes a `GameServerGroupNameOrArn` and models the same `NotFoundException`. The one
    // activity the model admits for the two that name one is `REPLACE_INSTANCE_TYPES`
    // (`smithy_query shape=GameServerGroupAction`).
    let operations: Vec<(&str, Value)> = vec![
        ("DescribeGameServerGroup", json!({})),
        (
            "SuspendGameServerGroup",
            json!({"SuspendActions": ["REPLACE_INSTANCE_TYPES"]}),
        ),
        (
            "ResumeGameServerGroup",
            json!({"ResumeActions": ["REPLACE_INSTANCE_TYPES"]}),
        ),
        (
            "UpdateGameServerGroup",
            json!({"BalancingStrategy": "ON_DEMAND_ONLY"}),
        ),
    ];
    for selector in &selectors {
        for (operation, further) in &operations {
            let case = format!("{operation} addressed at {selector}");
            let mut request = further.clone();
            request["GameServerGroupName"] = json!(selector);
            let (status, body) = gamelift.call(operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "NotFoundException",
                "case {case:?}: expected NotFoundException, got {body}"
            );
            let message = error_message(&body);
            // Whichever form the selector took, the refusal names the group's OWN ARN in the
            // Region the request was served in.
            assert_eq!(
                message,
                format!(
                    "Game server group {} does not exists on account",
                    gamelift_arn("gameservergroup/no-such-group")
                ),
                "case {case:?}: expected the refusal to name the group's ARN, got {message:?}"
            );
        }
    }
}

/// A group whose Auto Scaling group could not be created settles in `ERROR` and says why —
/// and never reports an Auto Scaling group ARN, there being none.
///
/// This emulator mounts GameLift without the service that owns Auto Scaling groups, so the
/// activation has nothing to create the group in; `GameServerGroup$Status` documents the
/// status that leaves the group in, and `$StatusReason` is "[a]dditional information about the
/// current game server group status[, which] might provide additional insight on groups that
/// are in ERROR status".
#[tokio::test]
async fn a_group_whose_auto_scaling_group_cannot_be_created_settles_in_error() {
    let gamelift = GameLift::new();
    let name = "fleetiq-no-auto-scaling";
    gamelift
        .ok("CreateGameServerGroup", create_request(name))
        .await;

    // Wait for the CONDITION — the activation having settled — rather than for a span.
    let deadline = Instant::now() + DEADLINE;
    let mut group = described(&gamelift, "no Auto Scaling service", name).await;
    while group["Status"].as_str() == Some("NEW") && Instant::now() < deadline {
        tokio::time::sleep(LOOK_INTERVAL).await;
        group = described(&gamelift, "no Auto Scaling service", name).await;
    }
    assert_eq!(
        group["Status"].as_str(),
        Some("ERROR"),
        "expected the group to settle in ERROR without Auto Scaling to create its group, got \
         {group}"
    );
    let reason = group["StatusReason"].as_str().unwrap_or_default();
    assert!(
        reason.contains(name),
        "expected the status reason to name the group whose Auto Scaling group failed, got \
         {reason:?}"
    );
    assert!(
        group["AutoScalingGroupArn"].is_null(),
        "expected no AutoScalingGroupArn on a group that has none, got {group}"
    );
    // The group itself still EXISTS: the activation failed, the create did not.
    assert_eq!(
        group["GameServerGroupArn"].as_str(),
        Some(gamelift_arn(&format!("gameservergroup/{name}")).as_str()),
        "expected the group to keep its own ARN, got {group}"
    );
}
