// SPDX-License-Identifier: CC0-1.0

//! What a LAUNCHING lifecycle hook holds while an instance refresh replaces a group's
//! members.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded case:
//!
//! 1. A hook stored for the launching transition is in front of the launches of its group
//!    that have not COMPLETED. A member the group has already admitted to service — one a
//!    client has read in service — has finished launching, so a hook stored afterwards holds
//!    nothing and leaves that member serving.
//! 2. `StartInstanceRefresh` replaces a member by LAUNCHING a new instance for it, so the
//!    instance such a hook holds while a refresh runs is the refresh's own replacement and
//!    never the member being replaced: "if successful, the request's response contains a
//!    unique ID that you can use to track the progress of the instance refresh"
//!    (`smithy_query(query="operation",operation="StartInstanceRefresh")`) over instances it
//!    really replaced.
//! 3. The member being replaced stays `InService` until that replacement is in service, where
//!    the refresh states a CEILING to hold the two side by side: `MaxHealthyPercentage`
//!    "specifies the maximum percentage of the group that can be in service and healthy, or
//!    pending, to support your workload when replacing instances", and "when
//!    MaxHealthyPercentage is omitted, Auto Scaling terminates an instance and launches its
//!    replacement simultaneously"
//!    (`smithy_query(query="doc",shape="RefreshPreferences",member="MaxHealthyPercentage")`)
//!    — so every refresh here states that ceiling with the floor it requires, and under it a
//!    refresh does not take an instance out while the hook's hold means the replacement cannot
//!    serve in its place.
//! 4. `CancelInstanceRefresh` "cancels an instance refresh or rollback that is in progress"
//!    while that launch is still held: the refresh ends, both instances stay exactly where
//!    they are, and the hold is still the client's to complete.
//! 5. Completing that hold lets the refresh finish: the replacement comes into service, the
//!    member it replaces goes out, and the refresh ends `Successful` with the group serving
//!    its capacity from the replacement.
//!
//! The rows span what the rules generalise over: HOW the hook came to be on the group (stored
//! with the group, so its first launch is held, and stored by a client that had already read
//! the group's member in service, so nothing is held), how many instances the group serves,
//! and what ENDS the refresh (a cancellation while the launch is held, or the callback that
//! releases it).
//!
//! Auto Scaling and Amazon EC2 are mounted on ONE engine and driven over their own wire
//! protocols. Nothing here sleeps for a span: every wait looks again until the condition it
//! needs holds.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;

use crate::support::{
    borrowed, emulator, list_members, p, query, seed_subnets, tag_value, tag_values,
};

/// The launch source every group here launches from, created over Amazon EC2's own wire
/// because an instance is only launched from a template that can produce one.
const TEMPLATE: &str = "lt-held-replacement";

/// The transition the hooks in this suite are created for, written out here (and not taken
/// from the crate) so a wrong constant in the implementation cannot make a row pass. From the
/// model's own documentation for `PutLifecycleHookType$LifecycleTransition`.
const LAUNCHING: &str = "autoscaling:EC2_INSTANCE_LAUNCHING";

/// The result a callback carries and the hooks here default to ("Valid values: CONTINUE |
/// ABANDON").
const CONTINUE: &str = "CONTINUE";

/// The hook every group of this suite carries.
const HOOK: &str = "admit";

/// The `LifecycleState` values asserted here, spelled as the model's own
/// `com.amazonaws.autoscaling#LifecycleState` enum does
/// (`smithy_query(query="shape",shape="LifecycleState")`).
const PENDING_WAIT: &str = "Pending:Wait";
const IN_SERVICE: &str = "InService";

/// A BACKSTOP for every wait, not a schedule: nothing in the emulator sleeps for a due
/// instant, so each wait looks again until the condition it needs holds. Generous on purpose
/// — these rows run beside every other suite.
const DEADLINE: Duration = Duration::from_secs(90);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// HOW the launching hook came to be on the group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HookArrived {
    /// In `CreateAutoScalingGroup`'s `LifecycleHookSpecificationList`, so the group's own
    /// first launch is held and the row releases it before the refresh.
    WithTheGroup,
    /// By a `PutLifecycleHook` a client makes once it has READ the group's members in
    /// service, which is a launch that has completed: nothing is held by it.
    OnceTheGroupWasRead,
}

/// What ENDS the refresh while its replacement is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// `CancelInstanceRefresh`, issued without waiting for the hold to be released.
    CancelWhileHeld,
    /// `CompleteLifecycleAction` carrying `CONTINUE`, which lets the refresh finish.
    CompleteTheHold,
}

/// One row of the table.
struct Row {
    case: &'static str,
    hook: HookArrived,
    /// How many instances the group serves when the refresh starts.
    capacity: i32,
    ending: Ending,
}

const ROWS: &[Row] = &[
    Row {
        case: "a hook stored with the group, cancelled while the replacement is held",
        hook: HookArrived::WithTheGroup,
        capacity: 1,
        ending: Ending::CancelWhileHeld,
    },
    Row {
        case: "a hook stored once the group was read, cancelled while the replacement is held",
        hook: HookArrived::OnceTheGroupWasRead,
        capacity: 1,
        ending: Ending::CancelWhileHeld,
    },
    Row {
        case: "a hook stored once the group was read, the hold released",
        hook: HookArrived::OnceTheGroupWasRead,
        capacity: 1,
        ending: Ending::CompleteTheHold,
    },
    Row {
        case: "two serving members behind a hook stored with the group, the hold released",
        hook: HookArrived::WithTheGroup,
        capacity: 2,
        ending: Ending::CompleteTheHold,
    },
];

/// One emulator with Auto Scaling and Amazon EC2 on one engine, a launch template the groups
/// launch from and one subnet to place into.
async fn fixture() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>, String) {
    let (router, engine) = emulator();
    crate::support::create_launch_template(&router, TEMPLATE).await;
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    (router, engine, subnet)
}

/// The `(instance id, LifecycleState)` pairs the group reports, read inside its own
/// `Instances` list so each state is paired with the instance it belongs to.
async fn members(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<(String, String)> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {group:?} must be readable, got {status} with {body:?}"
    );
    list_members(&body, "Instances")
        .into_iter()
        .map(|member| {
            (
                tag_value(member, "InstanceId"),
                tag_value(member, "LifecycleState"),
            )
        })
        .collect()
}

/// Look at the group until `wanted` of its members report `state`, and answer their ids.
async fn poll_members_in(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    state: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = members(router, case, group).await;
        let matching: Vec<String> = reported
            .iter()
            .filter(|(_, reported)| reported == state)
            .map(|(instance_id, _)| instance_id.clone())
            .collect();
        if matching.len() == wanted {
            return matching;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} member(s) of {group} reported {state:?}, last saw \
             {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The `Status` the newest refresh of the group reports.
async fn refresh_status(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the refreshes of {group:?} must be readable, got {status} with {body:?}"
    );
    tag_values(&body, "Status").first().cloned().unwrap_or_default()
}

/// Look at the refresh until it reports `wanted`.
async fn poll_refresh_status(router: &MultiServiceRouter, case: &str, group: &str, wanted: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = refresh_status(router, case, group).await;
        if reported == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the refresh of {group} to report {wanted:?}, last saw \
             {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Create the row's group, with the hook stored in the create where the row says so.
async fn create_group(router: &MultiServiceRouter, row: &Row, group: &str, subnet: &str) {
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", (row.capacity + 2).to_string()),
        p("DesiredCapacity", row.capacity.to_string()),
        p("VPCZoneIdentifier", subnet),
    ];
    if row.hook == HookArrived::WithTheGroup {
        params.extend(hook_specification());
    }
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {:?}: the group {group:?} must be created, got {status} with {body:?}",
        row.case
    );
}

/// The members a `LifecycleHookSpecificationList` of one launching hook is stated by.
fn hook_specification() -> Vec<(String, String)> {
    vec![
        p("LifecycleHookSpecificationList.member.1.LifecycleHookName", HOOK),
        p(
            "LifecycleHookSpecificationList.member.1.LifecycleTransition",
            LAUNCHING,
        ),
        p(
            "LifecycleHookSpecificationList.member.1.DefaultResult",
            CONTINUE,
        ),
        p(
            "LifecycleHookSpecificationList.member.1.HeartbeatTimeout",
            "3600",
        ),
    ]
}

/// `CompleteLifecycleAction` carrying `CONTINUE` for one instance, asserted served.
async fn complete(router: &MultiServiceRouter, case: &str, group: &str, instance_id: &str) {
    let (status, body) = query(
        router,
        "CompleteLifecycleAction",
        &[
            ("AutoScalingGroupName", group),
            ("LifecycleHookName", HOOK),
            ("InstanceId", instance_id),
            ("LifecycleActionResult", CONTINUE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the hold on {instance_id} must be the client's to complete, got {status} \
         with {body:?}"
    );
}

/// The instances of one group that carry an outstanding lifecycle action, read off the store
/// because a hold's own token is handed to a client through the hook's notification target
/// rather than through an API read.
fn held_instances(engine: &std::sync::Arc<engine::InMemoryEngine>, group: &str) -> Vec<String> {
    let state = autoscaling::state::service_state(&**engine)
        .expect("the Auto Scaling store is mounted on this engine");
    let store = state.lock();
    let Some(stored) = store.groups.get(group) else {
        return Vec::new();
    };
    stored
        .instances
        .iter()
        .filter(|instance| !instance.pending_lifecycle_actions.is_empty())
        .map(|instance| instance.instance_id.clone())
        .collect()
}

/// Bring the row's group to `capacity` members in service, behind the hook the row says it
/// carries, and answer those members' ids.
async fn serving_group(
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    row: &Row,
    group: &str,
    subnet: &str,
) -> Vec<String> {
    let case = row.case;
    let wanted = usize::try_from(row.capacity).expect("a capacity is a count");
    create_group(router, row, group, subnet).await;
    match row.hook {
        HookArrived::WithTheGroup => {
            // The hook was in front of the group's own first launches, so each is held and
            // released by hand before the refresh runs.
            let held = poll_members_in(router, case, group, PENDING_WAIT, wanted).await;
            for instance_id in &held {
                complete(router, case, group, instance_id).await;
            }
        }
        HookArrived::OnceTheGroupWasRead => {
            // RULE 1: the client reads the group's members IN SERVICE first, so the launches
            // are complete by the time it stores the hook — which then holds nothing and
            // leaves those members serving.
            let serving = poll_members_in(router, case, group, IN_SERVICE, wanted).await;
            let (status, body) = query(
                router,
                "PutLifecycleHook",
                &[
                    ("AutoScalingGroupName", group),
                    ("LifecycleHookName", HOOK),
                    ("LifecycleTransition", LAUNCHING),
                    ("DefaultResult", CONTINUE),
                    ("HeartbeatTimeout", "3600"),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the hook must be stored, got {status} with {body:?}"
            );
            let after = members(router, case, group).await;
            assert_eq!(
                after
                    .iter()
                    .filter(|(_, state)| state == IN_SERVICE)
                    .count(),
                wanted,
                "case {case:?}: a hook stored once the launches are in service leaves every \
                 member serving, got {after:?}"
            );
            let held = held_instances(engine, group);
            assert!(
                held.is_empty(),
                "case {case:?}: such a hook holds no action at all, got {held:?}"
            );
            assert_eq!(
                serving.len(),
                wanted,
                "case {case:?}: the group must serve the capacity it was created with, got \
                 {serving:?}"
            );
        }
    }
    poll_members_in(router, case, group, IN_SERVICE, wanted).await
}

/// Every row: the refresh's replacement is what the hook holds, the member it replaces keeps
/// serving while the hold stands, and the ending the row asks for leaves the group as the
/// rules say.
async fn the_held_replacement_rule_holds_for(index: usize, row: &Row) {
    let (router, engine, subnet) = fixture().await;
    let case = row.case;
    let group = format!("asg-held-replacement-{index}");
    let serving = serving_group(&router, &engine, row, &group, &subnet).await;

    // The ceiling that lets the refresh hold a replacement beside the member it replaces, with
    // the floor that member requires: without a stated ceiling the two moves are made
    // simultaneously and no member waits for its replacement to serve (rule 3).
    let (status, body) = query(
        &router,
        "StartInstanceRefresh",
        &[
            ("AutoScalingGroupName", group.as_str()),
            ("Preferences.MinHealthyPercentage", "100"),
            ("Preferences.MaxHealthyPercentage", "200"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh must be served, got {status} with {body:?}"
    );

    // RULE 2: the instance the hook holds is the refresh's own replacement — an instance the
    // group did NOT hold when the refresh started.
    let held = poll_members_in(&router, case, &group, PENDING_WAIT, 1).await;
    let replacement = held
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: one held launch must be reported"));
    assert!(
        !serving.contains(&replacement),
        "case {case:?}: the held instance must be the refresh's replacement, not a member it \
         was replacing, got {replacement} among {serving:?}"
    );

    // RULE 3: every member the refresh set out to replace is still serving while that hold
    // stands, the refresh having stated the ceiling that holds the two side by side.
    let while_held = members(&router, case, &group).await;
    for member in &serving {
        assert_eq!(
            while_held
                .iter()
                .find(|(instance_id, _)| instance_id == member)
                .map(|(_, state)| state.as_str()),
            Some(IN_SERVICE),
            "case {case:?}: {member} must keep serving until the replacement does, got \
             {while_held:?}"
        );
    }

    match row.ending {
        Ending::CancelWhileHeld => {
            let (status, body) = query(
                &router,
                "CancelInstanceRefresh",
                &[("AutoScalingGroupName", group.as_str())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CancelInstanceRefresh must be served, got {status} with {body:?}"
            );
            // RULE 4: the refresh ends, and the cancellation moves neither instance: the
            // member it was replacing is serving and the replacement is still held.
            poll_refresh_status(
                &router,
                case,
                &group,
                autoscaling::state::REFRESH_CANCELLED,
            )
            .await;
            let after = members(&router, case, &group).await;
            for member in &serving {
                assert_eq!(
                    after
                        .iter()
                        .find(|(instance_id, _)| instance_id == member)
                        .map(|(_, state)| state.as_str()),
                    Some(IN_SERVICE),
                    "case {case:?}: the cancelled refresh must keep {member} serving, got \
                     {after:?}"
                );
            }
            assert_eq!(
                after
                    .iter()
                    .find(|(instance_id, _)| *instance_id == replacement)
                    .map(|(_, state)| state.as_str()),
                Some(PENDING_WAIT),
                "case {case:?}: the replacement stays held by the hook, got {after:?}"
            );
            // And the hold is still the client's to complete.
            complete(&router, case, &group, &replacement).await;
        }
        Ending::CompleteTheHold => {
            // RULE 5: releasing the hold lets the refresh finish — the replacement serves and
            // the member it replaced is gone. A group serving several members has a
            // replacement held per member, each released as it appears.
            let mut released: Vec<String> = Vec::new();
            complete(&router, case, &group, &replacement).await;
            released.push(replacement.clone());
            let deadline = Instant::now() + DEADLINE;
            loop {
                let status = refresh_status(&router, case, &group).await;
                if status == autoscaling::state::REFRESH_SUCCESSFUL {
                    break;
                }
                for instance_id in held_instances(&engine, &group) {
                    if released.contains(&instance_id) {
                        continue;
                    }
                    complete(&router, case, &group, &instance_id).await;
                    released.push(instance_id);
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected the refresh to finish once every hold was \
                     released, last saw {status:?} with {:?}",
                    members(&router, case, &group).await
                );
                tokio::time::sleep(LOOK_AGAIN).await;
            }
            let wanted = usize::try_from(row.capacity).expect("a capacity is a count");
            let finally = poll_members_in(&router, case, &group, IN_SERVICE, wanted).await;
            for member in &serving {
                assert!(
                    !finally.contains(member),
                    "case {case:?}: the refresh must have replaced {member}, got {finally:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_hook_stored_with_the_group_holds_the_refreshs_replacement() {
    the_held_replacement_rule_holds_for(0, &ROWS[0]).await;
}

#[tokio::test]
async fn a_hook_stored_after_the_group_was_read_holds_only_the_refreshs_replacement() {
    the_held_replacement_rule_holds_for(1, &ROWS[1]).await;
}

#[tokio::test]
async fn releasing_the_held_replacement_lets_the_refresh_finish() {
    the_held_replacement_rule_holds_for(2, &ROWS[2]).await;
}

#[tokio::test]
async fn two_serving_members_are_replaced_one_held_replacement_at_a_time() {
    the_held_replacement_rule_holds_for(3, &ROWS[3]).await;
}
