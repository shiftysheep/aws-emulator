// SPDX-License-Identifier: CC0-1.0

//! The `UpdatePolicy` that has Amazon EC2 Auto Scaling REFRESH an Auto Scaling group's
//! instances, end to end over the awsQuery wire.
//!
//! RULE: **an update that changes the configuration a group launches from hands the
//! `AutoScalingInstanceRefresh` policy's `Strategy` and `Preferences` to that service's
//! `StartInstanceRefresh`, so the preferences are a REQUEST that service judges — one it
//! accepts starts a refresh the group's update is held open for, and one it refuses is a 400
//! that FAILS that update, rolls the stack back and leaves the group on the launch template
//! version it had, with no refresh run under the refused value. A member `AutoScalingRollingUpdate`
//! states as a SHARE of the group outside 0 to 100 is no share of one, and CloudFormation
//! refuses it in its own words before the owning service is asked for anything.**
//!
//! Nothing of the preferences is interpreted by CloudFormation: every member of that policy is
//! a member of that call's own request, so which values are legal is the owning service's to
//! state — the ranges its percentages and spans publish, the enumerations its behaviours
//! publish, the cap on the monitors one refresh may be watched against, the uniqueness of its
//! checkpoints.
//!
//! Why a client cares: a deployment carrying an illegal refresh preference is one AWS refuses.
//! A stack that reported `UPDATE_COMPLETE` for it would have migrated the fleet onto a new
//! launch template with the rollback a pipeline depends on — the old version kept, no refresh
//! run — never happening, so the emulator's verdict on the deployment would be the opposite of
//! the real one.
//!
//! The rows span what the rule generalises over: which member carries the illegal value
//! (percentages, spans, a delay, a bake time, two behaviours, a monitor list, a checkpoint
//! list), which SIDE of the published range it falls on (above the maximum and below the
//! minimum), what makes it illegal (a bound, a relation between two members, an enumeration, a
//! count, a repeat), and which of the two policies states it — beside the values on each
//! published bound, which are accepted and recorded.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::settled_stack_status;
use crate::stack_lifecycle::{
    autoscaling, call, create_stack, member, resource_event_reason, router, xml_text, xml_texts,
    REGION,
};

/// The AMI the groups launch from, in Amazon EC2's own id form.
const IMAGE_ID: &str = "ami-00000000000000001";

/// A published instance type, which is what Amazon EC2 launches from.
const INSTANCE_TYPE: &str = "t3.micro";

/// The logical id the group is declared under in every template here.
const GROUP: &str = "Group";

/// The logical id of the launch template the group launches from: the resource whose new
/// VERSION is what makes each update a change to the group's launch configuration.
const LAUNCH: &str = "Launch";

/// A template whose group carries `policy` as its whole `UpdatePolicy` and whose launch
/// template boots from `user_data` — the one property the updates here change, so each update
/// gives the launch template a new version and the group launches from that version.
///
/// `capacity` is the group's desired capacity: the instances a refresh started by the policy
/// has to replace.
fn group_template(policy: &Value, user_data: &str, capacity: usize) -> String {
    json!({"Resources": {
        LAUNCH: {
            "Type": "AWS::EC2::LaunchTemplate",
            "Properties": {"LaunchTemplateData": {
                "ImageId": IMAGE_ID,
                "InstanceType": INSTANCE_TYPE,
                "UserData": {"Fn::Base64": user_data},
            }},
        },
        GROUP: {
            "Type": "AWS::AutoScaling::AutoScalingGroup",
            "Properties": {
                "MinSize": "0",
                "MaxSize": "4",
                "DesiredCapacity": capacity.to_string(),
                "AvailabilityZones": ["us-east-1a"],
                "LaunchTemplate": {
                    "LaunchTemplateId": {"Ref": LAUNCH},
                    "Version": {"Fn::GetAtt": [LAUNCH, "LatestVersionNumber"]},
                },
            },
            "UpdatePolicy": policy,
        },
    }})
    .to_string()
}

/// The `AutoScalingInstanceRefresh` policy that runs a `Rolling` refresh under `preferences`.
fn refresh_policy(preferences: Value) -> Value {
    json!({"AutoScalingInstanceRefresh": {
        "Strategy": "Rolling",
        "Preferences": preferences,
    }})
}

/// The group as the owning service reports it: the launch template version it launches from.
async fn group_launch_template_version(router: &MultiServiceRouter, group: &str) -> String {
    let (code, body) = autoscaling(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        code, 200,
        "Amazon EC2 Auto Scaling must describe {group}, got {code} {body}"
    );
    xml_text(&body, "Version").unwrap_or_default()
}

/// Every instance refresh the owning service holds for `group`, as the `<Status>` of each and
/// the whole answer the read came back with.
async fn refreshes(router: &MultiServiceRouter, group: &str) -> (Vec<String>, String) {
    let (code, body) = autoscaling(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        code, 200,
        "Amazon EC2 Auto Scaling must answer the refreshes of {group}, got {code} {body}"
    );
    (xml_texts(&body, "Status"), body)
}

/// The group's physical id, which is the name Amazon EC2 Auto Scaling addresses it by.
async fn group_name(router: &MultiServiceRouter, stack: &str) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", GROUP),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "DescribeStackResource must answer for {GROUP}, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// Deploy a stack carrying `policy`, and answer the router it was deployed on and the group's
/// own name — the fixture every row below starts from.
async fn deployed(case: &str, stack: &str, policy: &Value, capacity: usize) -> (MultiServiceRouter, String) {
    let router = router();
    let template = group_template(policy, "#!/bin/bash\necho first\n", capacity);
    let (code, body) = create_stack(&router, stack, &template, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
    );
    let status = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        status, "CREATE_COMPLETE",
        "case {case:?}: expected the create to complete, got {status:?}"
    );
    let group = group_name(&router, stack).await;
    assert!(
        !group.is_empty(),
        "case {case:?}: the stack must report the group's name"
    );
    (router, group)
}

/// Submit the same template with a changed launch template and `policy`, and answer the status
/// the update settled in.
async fn updated(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    policy: &Value,
    capacity: usize,
) -> String {
    let template = group_template(policy, "#!/bin/bash\necho second\n", capacity);
    let (code, body) = call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", &template)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {code} {body}"
    );
    settled_stack_status(case, router, REGION, stack).await
}

/// One row of the refused table: the preferences the update declares, and the sentence
/// fragments the group's failure must carry.
struct Refused {
    case: &'static str,
    stack: &'static str,
    /// The whole `UpdatePolicy` the update declares.
    policy: Value,
    /// Fragments of the `ResourceStatusReason` the group's `UPDATE_FAILED` event must carry:
    /// the member the refusal is about and the rule it states.
    states: &'static [&'static str],
    /// How the refused value would be reported on a refresh that ran under it, which no
    /// refresh of the group may carry.
    never_runs: &'static [&'static str],
}

/// Every row: the update is refused, the stack rolls back, the group keeps the launch template
/// version it had, and no refresh ever ran under the refused value — the one the PUT-BACK of
/// the group starts runs under the policy of the revision being put back.
async fn each_refused_row(rows: Vec<Refused>) {
    for row in rows {
        let case = row.case;
        // The control policy every row starts from: the bounds the owning service publishes,
        // stated at values it accepts.
        let control = refresh_policy(json!({"MinHealthyPercentage": 100, "MaxHealthyPercentage": 200}));
        let (router, group) = deployed(case, row.stack, &control, 0).await;
        let version_before = group_launch_template_version(&router, &group).await;

        let status = updated(case, &router, row.stack, &row.policy, 0).await;
        assert_eq!(
            status, "UPDATE_ROLLBACK_COMPLETE",
            "case {case:?}: expected the refused preference to roll the stack back, got \
             {status:?}"
        );

        // The group's own failure carries the refusal, which is what a client reads to find
        // out WHICH preference was refused and what the rule is.
        let reason = resource_event_reason(&router, row.stack, GROUP, "UPDATE_FAILED").await;
        for fragment in row.states {
            assert!(
                reason.contains(fragment),
                "case {case:?}: expected the group's failure to state {fragment:?}, got \
                 {reason:?}"
            );
        }

        // ...and the group is on the version it was on before the update: the launch template
        // the refused update declared is not the one it launches from.
        let version_after = group_launch_template_version(&router, &group).await;
        assert_eq!(
            version_after, version_before,
            "case {case:?}: expected the rolled-back group to keep launch template version \
             {version_before:?}, got {version_after:?}"
        );

        // Nothing was refreshed under the refused value. What the group may hold is the one
        // refresh its PUT-BACK started, which runs under the policy of the revision being put
        // back — the control above, never the preferences the owning service refused.
        let (statuses, body) = refreshes(&router, &group).await;
        assert!(
            statuses.len() <= 1,
            "case {case:?}: expected at most the put-back's own refresh, got {statuses:?}: \
             {body}"
        );
        for fragment in row.never_runs {
            assert!(
                !body.contains(fragment),
                "case {case:?}: no refresh may have run under {fragment:?}, got {body}"
            );
        }
        if !statuses.is_empty() {
            assert!(
                body.contains("<MinHealthyPercentage>100</MinHealthyPercentage>"),
                "case {case:?}: the put-back's refresh runs under the policy of the revision \
                 put back, got {body}"
            );
        }
    }
}

/// A value OUTSIDE the range the member publishes is refused — on either side of it.
#[tokio::test]
async fn a_preference_outside_a_published_range_fails_the_group_update() {
    each_refused_row(vec![
        Refused {
            case: "a checkpoint delay above the published maximum",
            stack: "refresh-policy-checkpoint-delay",
            policy: refresh_policy(json!({"CheckpointDelay": 172_801})),
            states: &["preferences.checkpointDelay", "172801"],
            never_runs: &["<CheckpointDelay>172801</CheckpointDelay>"],
        },
        Refused {
            case: "a bake time below the published minimum",
            stack: "refresh-policy-bake-time",
            policy: refresh_policy(json!({"BakeTime": -1})),
            states: &["preferences.bakeTime", "-1"],
            never_runs: &["<BakeTime>-1</BakeTime>"],
        },
        Refused {
            case: "a minimum healthy percentage above the published maximum",
            stack: "refresh-policy-min-healthy",
            policy: refresh_policy(json!({"MinHealthyPercentage": 101})),
            states: &["preferences.minHealthyPercentage", "101"],
            never_runs: &["<MinHealthyPercentage>101</MinHealthyPercentage>"],
        },
        Refused {
            case: "a maximum healthy percentage above the published maximum",
            stack: "refresh-policy-max-healthy",
            policy: refresh_policy(json!({
                "MinHealthyPercentage": 100,
                "MaxHealthyPercentage": 201,
            })),
            states: &["preferences.maxHealthyPercentage", "201"],
            never_runs: &["<MaxHealthyPercentage>201</MaxHealthyPercentage>"],
        },
        Refused {
            case: "two thresholds further apart than the service allows",
            stack: "refresh-policy-healthy-span",
            policy: refresh_policy(json!({
                "MinHealthyPercentage": 99,
                "MaxHealthyPercentage": 200,
            })),
            states: &[
                "The difference between MaxHealthyPercentage and MinHealthyPercentage must be \
                 less than or equal to 100.",
            ],
            never_runs: &["<MinHealthyPercentage>99</MinHealthyPercentage>"],
        },
    ])
    .await;
}

/// ...and so is a value outside an ENUMERATION, a list longer than the cap the member
/// publishes, a list that repeats a value, and the share CloudFormation itself bounds.
#[tokio::test]
async fn a_preference_outside_an_enumeration_a_cap_or_a_share_fails_the_group_update() {
    // The monitors one refresh may be watched against are capped at ten ("you can specify up to
    // 10 alarms"), so eleven of them is a specification the service refuses whatever the names
    // resolve to.
    let eleven_alarms: Vec<String> = (1..=11).map(|index| format!("watch-{index}")).collect();
    each_refused_row(vec![
        Refused {
            case: "a scale-in behaviour outside the enumeration the member publishes",
            stack: "refresh-policy-scale-in-protected",
            policy: refresh_policy(json!({"ScaleInProtectedInstances": "Refreshed"})),
            states: &[
                "preferences.scaleInProtectedInstances",
                "Refresh",
                "Ignore",
                "Wait",
            ],
            never_runs: &["<ScaleInProtectedInstances>Refreshed</ScaleInProtectedInstances>"],
        },
        Refused {
            case: "a standby behaviour outside the enumeration the member publishes",
            stack: "refresh-policy-standby",
            policy: refresh_policy(json!({"StandbyInstances": "Terminated"})),
            states: &["preferences.standbyInstances", "Terminate", "Ignore", "Wait"],
            never_runs: &["<StandbyInstances>Terminated</StandbyInstances>"],
        },
        Refused {
            case: "more monitors than one refresh may be watched against",
            stack: "refresh-policy-eleven-alarms",
            policy: refresh_policy(json!({"AlarmSpecification": {"Alarms": eleven_alarms}})),
            states: &["maximum allowed number of alarms (10)"],
            never_runs: &[">watch-11<"],
        },
        Refused {
            case: "a checkpoint list that repeats a percentage",
            stack: "refresh-policy-repeated-checkpoint",
            policy: refresh_policy(json!({
                "CheckpointPercentages": [50, 50],
                "CheckpointDelay": 0,
            })),
            states: &["Checkpoint percentages must be sorted in ascending order"],
            never_runs: &["<CheckpointPercentages>"],
        },
        Refused {
            case: "a batched replacement whose share of the group is no share of one",
            stack: "refresh-policy-min-active-share",
            policy: json!({"AutoScalingRollingUpdate": {"MinActiveInstancesPercent": 101}}),
            states: &["MinActiveInstancesPercent must be an integer in the range [0, 100]"],
            never_runs: &[],
        },
    ])
    .await;
}

/// One row of the accepted table: the preferences the update declares, and what the refresh
/// recorded for the group must report.
struct Accepted {
    case: &'static str,
    stack: &'static str,
    policy: Value,
    /// The group's desired capacity, which is what a refresh started for it has to replace.
    capacity: usize,
    /// `<Member>text</Member>` pairs the recorded refresh must carry, which is the preferences
    /// it really runs under.
    records: &'static [(&'static str, &'static str)],
    /// Whether the update is held open until the owning service reports the refresh over: a
    /// refresh paced by CHECKPOINTS is a staged rollout the operator drives, which the
    /// deployment starts and does not wait out.
    settles: bool,
}

/// Every row: the update is applied, a refresh is recorded for the group under exactly the
/// preferences the policy declared, and the group is on the new launch template version.
#[tokio::test]
async fn the_preferences_the_service_accepts_start_the_refresh_the_policy_declares() {
    let rows = vec![
        Accepted {
            case: "every published bound, stated at the bound itself",
            stack: "refresh-policy-at-the-bounds",
            policy: refresh_policy(json!({
                "MinHealthyPercentage": 100,
                "MaxHealthyPercentage": 200,
                "BakeTime": 0,
                "InstanceWarmup": 0,
            })),
            capacity: 1,
            records: &[
                ("MinHealthyPercentage", "100"),
                ("MaxHealthyPercentage", "200"),
                ("BakeTime", "0"),
            ],
            settles: true,
        },
        Accepted {
            case: "both behaviours, each inside the enumeration its member publishes",
            stack: "refresh-policy-behaviours",
            policy: refresh_policy(json!({
                "ScaleInProtectedInstances": "Refresh",
                "StandbyInstances": "Terminate",
                "InstanceWarmup": 0,
            })),
            capacity: 1,
            records: &[
                ("ScaleInProtectedInstances", "Refresh"),
                ("StandbyInstances", "Terminate"),
            ],
            settles: true,
        },
        Accepted {
            case: "a checkpoint delay at the published maximum, over distinct checkpoints",
            stack: "refresh-policy-checkpoints",
            policy: refresh_policy(json!({
                "CheckpointPercentages": [50, 100],
                "CheckpointDelay": 172_800,
            })),
            capacity: 1,
            records: &[("CheckpointDelay", "172800")],
            settles: false,
        },
        Accepted {
            case: "a batched replacement whose share of the group is the top of the range",
            stack: "refresh-policy-min-active-at-the-bound",
            policy: json!({"AutoScalingRollingUpdate": {"MinActiveInstancesPercent": 100}}),
            capacity: 0,
            records: &[],
            settles: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, group) = deployed(case, row.stack, &row.policy, row.capacity).await;
        let status = updated(case, &router, row.stack, &row.policy, row.capacity).await;
        assert_eq!(
            status, "UPDATE_COMPLETE",
            "case {case:?}: expected the accepted preferences to deploy, got {status:?}"
        );

        let (statuses, body) = refreshes(&router, &group).await;
        if row.records.is_empty() {
            // The policy asks for no refresh at all, so none was started: the batched
            // replacement is CloudFormation's own work.
            assert!(
                statuses.is_empty(),
                "case {case:?}: expected no instance refresh, got {statuses:?}: {body}"
            );
        } else {
            assert_eq!(
                statuses.len(),
                1,
                "case {case:?}: expected exactly one instance refresh, got {statuses:?}: {body}"
            );
            if row.settles {
                assert_eq!(
                    statuses.first().map(String::as_str),
                    Some("Successful"),
                    "case {case:?}: an update held open for its refresh reports the group \
                     updated once that refresh is over, got {statuses:?}: {body}"
                );
            }
        }
        for (recorded, value) in row.records {
            let carried = format!("<{recorded}>{value}</{recorded}>");
            assert!(
                body.contains(&carried),
                "case {case:?}: expected the refresh to run under {recorded}={value}, got {body}"
            );
        }

        // ...and the group runs the launch template version the update declared, which is the
        // one the refresh moved it onto.
        let version = group_launch_template_version(&router, &group).await;
        assert_eq!(
            version, "2",
            "case {case:?}: expected the updated group on launch template version 2, got \
             {version:?}"
        );
    }
}
