// SPDX-License-Identifier: CC0-1.0

//! What SUSPENDING, RESUMING and UPDATING a FleetIQ game server group leaves behind — read back
//! through `DescribeGameServerGroup`, and through the service that OWNS the Auto Scaling group
//! the game server group is linked to.
//!
//! THE RULES UNDER TEST.
//!
//! * `SuspendGameServerGroup` lists the activity it names among the group's suspended
//!   activities ("[i]f successful, a `GameServerGroup` object is returned showing that the
//!   activity is listed in `SuspendedActions`") and every later read of the group reports it
//!   until `ResumeGameServerGroup` strikes it ("showing that the resumed activity is no longer
//!   listed in `SuspendedActions`"). The list a group HAS is reported whether or not it is
//!   empty — "[i]f this property is empty, all activities are occurring", which the member can
//!   only say if an empty list reaches the caller, and the recorded answers of this service
//!   carry `SuspendedActions` as a present but EMPTY array for a group that currently suspends
//!   nothing, past the modelled `@length(1..1)` on the list shape. A group NEITHER operation has
//!   been called on has no such list at all, and reports no member.
//! * `UpdateGameServerGroup` applies every member the request SUPPLIES and leaves every member
//!   it omits as it was, so each later read reports the updated values; the instance definitions
//!   and the balancing strategy also reach the Auto Scaling group that launches the instances,
//!   `InstanceDefinitions` being "[a]n updated list of Amazon EC2 instance types to use in the
//!   Auto Scaling group".
//!
//! WHY IT MOUNTS THREE SERVICES. The update has to be visible in the service that owns Auto
//! Scaling groups, so this suite drives the same three-service router
//! `game_server_group_auto_scaling_group.rs` beside it stands up — GameLift, the service that
//! owns Auto Scaling groups and the service that owns launch templates, on ONE engine — rather
//! than `hosting_loop.rs`'s GameLift-only harness.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::aws_query_wire::{block_of, members_of, opt_element};
use crate::game_server_group_auto_scaling_group::{
    autoscaling, ec2, gamelift_ok, router, settled_group,
};
use crate::game_server_groups::role_arn;

/// What the launch template every group here launches: an AMI and an instance type, which is
/// what makes it a template an Auto Scaling group can be configured with at all.
const IMAGE_ID: &str = "ami-00000000000000001";
const TEMPLATE_INSTANCE_TYPE: &str = "t3.micro";

/// The two instance types every group is CREATED with, and the two an update may move it to —
/// all four values the model admits (`smithy_query shape=GameServerGroupInstanceType`).
const CREATED_TYPES: [&str; 2] = ["c5.large", "m5.large"];
const UPDATED_TYPES: [&str; 2] = ["c5.xlarge", "m5.xlarge"];

/// The capacity bounds every group is created with. An update changes neither: "[m]any Auto
/// Scaling group properties are updated on the Auto Scaling group directly, including [...]
/// maximum/minimum/desired instance counts."
const MIN_SIZE: i64 = 1;
const MAX_SIZE: i64 = 5;

/// The properties a group carries straight after its create, which an update that does not
/// state them must leave alone: `BalancingStrategy` "`SPOT_PREFERRED` - (default value)",
/// `GameServerProtectionPolicy` "is set to `NO_PROTECTION` by default", and a weight of "1" on
/// each definition ("[i]f no weight value is specified for an instance type, it is set to the
/// default value `1`").
const CREATED_STRATEGY: &str = "SPOT_PREFERRED";
const CREATED_PROTECTION: &str = "NO_PROTECTION";
const CREATED_WEIGHT: &str = "1";
const CREATED_ROLE: &str = "gamelift-fleetiq";

/// The one activity the model admits for a game server group (`smithy_query
/// shape=GameServerGroupAction`).
const REPLACE_INSTANCE_TYPES: &str = "REPLACE_INSTANCE_TYPES";

/// A game server group of `name`, created with [`CREATED_TYPES`] over a launch template Amazon
/// EC2 really holds, once its activation has settled in `ACTIVE` — the status from which the
/// group reports the Auto Scaling group it is linked to.
async fn active_group(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let template_name = format!("{name}-template");
    ec2(
        router,
        case,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", template_name.as_str()),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", TEMPLATE_INSTANCE_TYPE),
        ],
    )
    .await;
    gamelift_ok(
        router,
        case,
        "CreateGameServerGroup",
        &json!({
            "GameServerGroupName": name,
            "RoleArn": role_arn(CREATED_ROLE),
            "MinSize": MIN_SIZE,
            "MaxSize": MAX_SIZE,
            "LaunchTemplate": {"LaunchTemplateName": template_name},
            "InstanceDefinitions": CREATED_TYPES
                .iter()
                .map(|instance_type| json!({"InstanceType": instance_type}))
                .collect::<Vec<Value>>(),
        }),
    )
    .await;
    let settled = settled_group(router, case, name).await;
    assert_eq!(
        settled["Status"].as_str(),
        Some("ACTIVE"),
        "case {case:?}: expected the group to reach ACTIVE, got {settled}"
    );
    settled
}

/// The group a read of `name` reports.
async fn described(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    gamelift_ok(
        router,
        case,
        "DescribeGameServerGroup",
        &json!({"GameServerGroupName": name}),
    )
    .await["GameServerGroup"]
        .clone()
}

/// The activities a reported group lists as suspended, or `None` where it carries no list at
/// all — the two the member tells apart ("[i]f this property is empty, all activities are
/// occurring").
fn suspended_activities(group: &Value) -> Option<Vec<String>> {
    match &group["SuspendedActions"] {
        Value::Null => None,
        Value::Array(listed) => Some(
            listed
                .iter()
                .map(|action| action.as_str().unwrap_or_default().to_string())
                .collect(),
        ),
        other => panic!("SuspendedActions must be a list where it is reported, got {other}"),
    }
}

/// The (instance type, capacity weight) pairs a reported group defines, in order.
fn instance_weights(group: &Value) -> Vec<(String, String)> {
    group["InstanceDefinitions"]
        .as_array()
        .map(|listed| {
            listed
                .iter()
                .map(|definition| {
                    (
                        definition["InstanceType"].as_str().unwrap_or_default().to_string(),
                        definition["WeightedCapacity"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: suspending an activity lists it among the group's suspended activities until that
/// activity is resumed, and both operations answer the group as they left it.
#[tokio::test]
async fn a_suspended_activity_is_reported_until_it_is_resumed() {
    let router = router();
    let name = "fleetiq-suspension";
    let group = active_group(&router, "a group to suspend", name).await;
    assert_eq!(
        suspended_activities(&group),
        None,
        "case {name:?}: a group neither suspended nor resumed carries no list of suspended \
         activities, got {group}"
    );

    // The steps differ along the call made and what it leaves listed: a suspension, the same
    // suspension again (an activity is listed once, however often it is asked for), the
    // resumption that strikes it (leaving the group with an EMPTY list, which is what shows the
    // activity is no longer in it), and that resumption again.
    struct Step {
        case: &'static str,
        operation: &'static str,
        /// The member that names the activity to act on, this operation's own.
        member: &'static str,
        /// The activities the group must list once the call has been served.
        listed: &'static [&'static str],
    }
    let steps = [
        Step {
            case: "suspending instance type replacement",
            operation: "SuspendGameServerGroup",
            member: "SuspendActions",
            listed: &[REPLACE_INSTANCE_TYPES],
        },
        Step {
            case: "suspending the same activity again",
            operation: "SuspendGameServerGroup",
            member: "SuspendActions",
            listed: &[REPLACE_INSTANCE_TYPES],
        },
        Step {
            case: "resuming it",
            operation: "ResumeGameServerGroup",
            member: "ResumeActions",
            listed: &[],
        },
        Step {
            case: "resuming it again",
            operation: "ResumeGameServerGroup",
            member: "ResumeActions",
            listed: &[],
        },
    ];
    for step in &steps {
        let (case, operation, member) = (step.case, step.operation, step.member);
        let expected = Some(
            step.listed
                .iter()
                .map(|action| (*action).to_string())
                .collect::<Vec<String>>(),
        );
        let answered = gamelift_ok(
            &router,
            case,
            operation,
            &json!({
                "GameServerGroupName": name,
                member: [REPLACE_INSTANCE_TYPES],
            }),
        )
        .await;
        let reported = suspended_activities(&answered["GameServerGroup"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {operation} to answer the suspended activities \
             {expected:?}, got {reported:?}"
        );
        // Every later read of the group reports what the call left on it.
        let read = described(&router, case, name).await;
        let reported = suspended_activities(&read);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the read of the group to report the suspended activities \
             {expected:?}, got {reported:?}"
        );
        assert_eq!(
            read["Status"].as_str(),
            Some("ACTIVE"),
            "case {case:?}: suspending or resuming an activity does not change the group's \
             status, got {read}"
        );
    }
}

/// The generated id segment of an Auto Scaling group ARN
/// (`arn:<partition>:autoscaling:<region>:<account>:autoScalingGroup:<id>:autoScalingGroupName/<name>`),
/// and the name segment after it.
fn auto_scaling_group_id_and_name(arn: &str) -> (&str, &str) {
    let (id, name) = arn
        .split_once(":autoScalingGroup:")
        .and_then(|(_, tail)| tail.split_once(":autoScalingGroupName/"))
        .unwrap_or_else(|| panic!("an Auto Scaling group ARN names a group, got {arn:?}"));
    (id, name)
}

/// Whether `id` is written the way a generated AWS resource id is: 32 lowercase hexadecimal
/// digits in the groups of 8-4-4-4-12.
fn is_uuid_shaped(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.iter().map(|group| group.len()).collect::<Vec<_>>() == vec![8, 4, 4, 4, 12]
        && groups
            .iter()
            .all(|group| group.chars().all(|digit| digit.is_ascii_hexdigit()))
        && id.chars().all(|digit| !digit.is_ascii_uppercase())
}

/// RULE: the Auto Scaling group ARN a game server group reports is the one the service that OWNS
/// Auto Scaling groups minted for THAT group — "[a] generated unique ID for the Amazon EC2 Auto
/// Scaling group that is associated with this game server group" — so two game server groups
/// report two different ids, each naming its own group, and each read of one group reports the
/// same id.
#[tokio::test]
async fn each_game_server_group_reports_its_own_generated_auto_scaling_group_id() {
    let router = router();
    let case = "two game server groups on one emulator";
    let mut minted: Vec<String> = Vec::new();
    // The rows differ along the group the id belongs to: two groups of this one account, named
    // the two ways the modelled name admits (with a hyphen and with a dot).
    for name in ["fleetiq-linked-one", "fleetiq.linked-two"] {
        let group = active_group(&router, case, name).await;
        let reported = group["AutoScalingGroupArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: an ACTIVE group reports its Auto Scaling group ARN, got {group}")
            })
            .to_string();

        // The same id on every read of the group: it identifies the group's Auto Scaling group,
        // so it cannot be minted again per read.
        let read_again = described(&router, case, name).await;
        assert_eq!(
            read_again["AutoScalingGroupArn"].as_str(),
            Some(reported.as_str()),
            "case {case:?}: every read of {name} reports the same Auto Scaling group ARN, got \
             {read_again}"
        );

        let (id, named) = auto_scaling_group_id_and_name(&reported);
        assert_eq!(
            named, name,
            "case {case:?}: the ARN must name {name}'s own Auto Scaling group, got {reported:?}"
        );
        assert!(
            is_uuid_shaped(id),
            "case {case:?}: expected a generated id of the 8-4-4-4-12 hexadecimal form, got \
             {id:?} in {reported:?}"
        );
        minted.push(id.to_string());
    }
    assert_ne!(
        minted[0], minted[1],
        "case {case:?}: two game server groups must report two different generated ids, got \
         {minted:?}"
    );
}

/// RULE: a group NEITHER operation has been called on reports no list of suspended activities at
/// all, and a resumption gives it one — empty, since it suspends nothing — even where there was
/// nothing to strike.
#[tokio::test]
async fn a_resumption_leaves_a_never_suspended_group_an_empty_list() {
    let case = "a group resumed without ever having been suspended";
    let router = router();
    let name = "fleetiq-resumed-only";
    let group = active_group(&router, case, name).await;
    assert_eq!(
        suspended_activities(&group),
        None,
        "case {case:?}: before the call the group carries no list, got {group}"
    );

    let answered = gamelift_ok(
        &router,
        case,
        "ResumeGameServerGroup",
        &json!({
            "GameServerGroupName": name,
            "ResumeActions": [REPLACE_INSTANCE_TYPES],
        }),
    )
    .await;
    assert_eq!(
        suspended_activities(&answered["GameServerGroup"]),
        Some(Vec::new()),
        "case {case:?}: the resumption answers the group with an empty list, got {answered}"
    );
    let read = described(&router, case, name).await;
    assert_eq!(
        suspended_activities(&read),
        Some(Vec::new()),
        "case {case:?}: every later read reports that empty list, got {read}"
    );
}

/// One row: what the update states, and what the group (and the Auto Scaling group it is linked
/// to) must then carry.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The members the update supplies beyond the group it names.
    update: fn() -> Value,
    /// `BalancingStrategy` the group must then report.
    strategy: &'static str,
    /// `GameServerProtectionPolicy` the group must then report.
    protection: &'static str,
    /// The (instance type, capacity weight) pairs the group must then define, in order.
    weights: &'static [(&'static str, &'static str)],
    /// The IAM role the group must then report.
    role: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an update stating nothing beyond the group it names",
        name: "fleetiq-update-nothing",
        update: || json!({}),
        strategy: CREATED_STRATEGY,
        protection: CREATED_PROTECTION,
        weights: &[
            (CREATED_TYPES[0], CREATED_WEIGHT),
            (CREATED_TYPES[1], CREATED_WEIGHT),
        ],
        role: CREATED_ROLE,
    },
    Row {
        case: "an update stating only the balancing strategy",
        name: "fleetiq-update-strategy",
        update: || json!({"BalancingStrategy": "ON_DEMAND_ONLY"}),
        strategy: "ON_DEMAND_ONLY",
        protection: CREATED_PROTECTION,
        weights: &[
            (CREATED_TYPES[0], CREATED_WEIGHT),
            (CREATED_TYPES[1], CREATED_WEIGHT),
        ],
        role: CREATED_ROLE,
    },
    Row {
        case: "an update stating only the protection policy",
        name: "fleetiq-update-protection",
        update: || json!({"GameServerProtectionPolicy": "FULL_PROTECTION"}),
        strategy: CREATED_STRATEGY,
        protection: "FULL_PROTECTION",
        weights: &[
            (CREATED_TYPES[0], CREATED_WEIGHT),
            (CREATED_TYPES[1], CREATED_WEIGHT),
        ],
        role: CREATED_ROLE,
    },
    Row {
        case: "an update replacing the instance definitions, one of them weighted and one not",
        name: "fleetiq-update-definitions",
        update: || {
            json!({"InstanceDefinitions": [
                {"InstanceType": UPDATED_TYPES[0], "WeightedCapacity": "2"},
                {"InstanceType": UPDATED_TYPES[1]},
            ]})
        },
        strategy: CREATED_STRATEGY,
        protection: CREATED_PROTECTION,
        // "If no weight value is specified for an instance type, it is set to the default value
        // 1" — the same decision the create makes, made again for the replacing list.
        weights: &[(UPDATED_TYPES[0], "2"), (UPDATED_TYPES[1], CREATED_WEIGHT)],
        role: CREATED_ROLE,
    },
    Row {
        case: "an update stating only the role",
        name: "fleetiq-update-role",
        update: || json!({"RoleArn": role_arn("fleetiq-rebound")}),
        strategy: CREATED_STRATEGY,
        protection: CREATED_PROTECTION,
        weights: &[
            (CREATED_TYPES[0], CREATED_WEIGHT),
            (CREATED_TYPES[1], CREATED_WEIGHT),
        ],
        role: "fleetiq-rebound",
    },
    Row {
        case: "an update stating every member the operation takes",
        name: "fleetiq-update-everything",
        update: || {
            json!({
                "BalancingStrategy": "SPOT_ONLY",
                "GameServerProtectionPolicy": "FULL_PROTECTION",
                "RoleArn": role_arn("fleetiq-rebound"),
                "InstanceDefinitions": [
                    {"InstanceType": UPDATED_TYPES[0], "WeightedCapacity": "3"},
                    {"InstanceType": UPDATED_TYPES[1], "WeightedCapacity": "17"},
                ],
            })
        },
        strategy: "SPOT_ONLY",
        protection: "FULL_PROTECTION",
        weights: &[(UPDATED_TYPES[0], "3"), (UPDATED_TYPES[1], "17")],
        role: "fleetiq-rebound",
    },
];

/// RULE: `UpdateGameServerGroup` applies every member the request supplies and leaves every one
/// it omits as it was; the update's own answer and every later read report the same group, and
/// the instance definitions and balancing strategy it changed are what the linked Auto Scaling
/// group launches by.
#[tokio::test]
async fn an_update_applies_the_members_it_supplies_and_keeps_the_rest() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let created = active_group(&router, case, row.name).await;

        let mut request = (row.update)();
        request["GameServerGroupName"] = json!(row.name);
        let answered =
            gamelift_ok(&router, case, "UpdateGameServerGroup", &request).await["GameServerGroup"]
                .clone();
        let read = described(&router, case, row.name).await;

        for (reported_by, group) in [("the update", &answered), ("the read after it", &read)] {
            assert_eq!(
                group["BalancingStrategy"].as_str(),
                Some(row.strategy),
                "case {case:?}: expected {reported_by} to report the balancing strategy \
                 {:?}, got {group}",
                row.strategy
            );
            assert_eq!(
                group["GameServerProtectionPolicy"].as_str(),
                Some(row.protection),
                "case {case:?}: expected {reported_by} to report the protection policy {:?}, \
                 got {group}",
                row.protection
            );
            let defined = instance_weights(group);
            let expected: Vec<(String, String)> = row
                .weights
                .iter()
                .map(|(instance_type, weight)| {
                    ((*instance_type).to_string(), (*weight).to_string())
                })
                .collect();
            assert_eq!(
                defined, expected,
                "case {case:?}: expected {reported_by} to define {expected:?}, got {defined:?}"
            );
            assert_eq!(
                group["RoleArn"].as_str(),
                Some(role_arn(row.role).as_str()),
                "case {case:?}: expected {reported_by} to report the role {:?}, got {group}",
                row.role
            );
            // What the update does NOT touch: the group's identity, the status its activation
            // settled in and the Auto Scaling group it is linked to.
            for member in [
                "GameServerGroupName",
                "GameServerGroupArn",
                "Status",
                "AutoScalingGroupArn",
                "CreationTime",
            ] {
                assert_eq!(
                    group[member], created[member],
                    "case {case:?}: expected {reported_by} to leave {member} as the created \
                     group had it ({}), got {}",
                    created[member], group[member]
                );
            }
        }

        // "A timestamp that indicates when this game server group was last updated": the update
        // is the group's latest change, so the timestamp it reports is not behind the one the
        // settled create left, and both answers of this update report the same one. The bound is
        // not a strict inequality because two changes within one millisecond render as one
        // timestamp on the wire; that the update stamps the instant it was served is asserted on
        // the record itself in `state::game_server_groups`' own tests.
        let (updated_at, created_at) = (
            read["LastUpdatedTime"].as_f64().unwrap_or_default(),
            created["LastUpdatedTime"].as_f64().unwrap_or_default(),
        );
        assert!(
            updated_at >= created_at,
            "case {case:?}: expected the group's LastUpdatedTime to be at or after {created_at}, \
             got {updated_at}"
        );
        assert_eq!(
            answered["LastUpdatedTime"], read["LastUpdatedTime"],
            "case {case:?}: the update and the read after it must report one LastUpdatedTime, \
             got {} and {}",
            answered["LastUpdatedTime"], read["LastUpdatedTime"]
        );

        // What the service that OWNS Auto Scaling groups really launches by, for the group the
        // update left behind: the instance types and weights the group defines, and the
        // capacity mix its balancing strategy buys.
        let described_group = autoscaling(
            &router,
            case,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", row.name)],
        )
        .await;
        let policy = block_of(&described_group, "MixedInstancesPolicy").unwrap_or_else(|| {
            panic!("case {case:?}: expected a MixedInstancesPolicy on the group, got {described_group}")
        });
        let overrides = block_of(policy, "Overrides").unwrap_or_else(|| {
            panic!("case {case:?}: expected the policy's instance-type overrides, got {policy}")
        });
        let launched: Vec<(String, String)> = members_of(overrides)
            .into_iter()
            .map(|member| {
                (
                    opt_element(member, "InstanceType").unwrap_or_default(),
                    opt_element(member, "WeightedCapacity").unwrap_or_default(),
                )
            })
            .collect();
        let expected: Vec<(String, String)> = row
            .weights
            .iter()
            .map(|(instance_type, weight)| ((*instance_type).to_string(), (*weight).to_string()))
            .collect();
        assert_eq!(
            launched, expected,
            "case {case:?}: expected the Auto Scaling group to launch {expected:?}, got \
             {launched:?}"
        );
        let distribution = block_of(policy, "InstancesDistribution").unwrap_or_else(|| {
            panic!("case {case:?}: expected the policy's instances distribution, got {policy}")
        });
        // "ON_DEMAND_ONLY - Only On-Demand Instances are used in the game server group", so
        // every unit above the base is On-Demand; the two Spot strategies buy none of it as
        // On-Demand.
        let expected_percentage = match row.strategy {
            "ON_DEMAND_ONLY" => "100",
            _ => "0",
        };
        assert_eq!(
            opt_element(distribution, "OnDemandPercentageAboveBaseCapacity").as_deref(),
            Some(expected_percentage),
            "case {case:?}: expected the balancing strategy's own distribution, got \
             {distribution}"
        );
    }
}
