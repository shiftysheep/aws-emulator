// SPDX-License-Identifier: CC0-1.0

//! A capacity increase on a group carrying launching lifecycle hooks is DECIDED inside the
//! call that asked for it, so every step of the hold is observable on the FIRST read that
//! follows the call that caused it.
//!
//! The rule under test, asserted over a SET of inputs rather than one recorded case: an
//! accepted capacity increase on a group carrying `autoscaling:EC2_INSTANCE_LAUNCHING` hooks
//! materialises the launch within that call, so the FIRST `DescribeAutoScalingGroups` after
//! it already reports one instance per unit of new capacity in the launching transition's
//! wait state; a `CompleteLifecycleAction` carrying `CONTINUE` consumes only the action of
//! the hook it names, so the first read after it reports the instance still waiting while
//! any other action of that instance is outstanding and in service once the last one is
//! resolved — the same instance, which the service that owns it reports running on the first
//! read as well; and the same callback repeated on the action it already consumed is refused
//! `ValidationError` and leaves every remaining hold and every reported state exactly where
//! it was.
//!
//! Why the FIRST read: a client waits for a wait state by polling at the interval the real
//! service's provisioning is sized for — tens of seconds — so a transition this emulator has
//! already decided but reports only on a later read costs that client one whole interval per
//! step, and a sequence chaining a hold, a per-hook release and an admission cannot converge
//! inside its own deadline. So every assertion here is made on ONE read, with no polling and
//! nothing timed: a row fails on what the group reports, never on how fast the host is.
//!
//! The rows differ along what the rule generalises over: WHICH call raised the capacity
//! (`SetDesiredCapacity` with and without `HonorCooldown`, and `UpdateAutoScalingGroup`), how
//! many hooks hold each launch, and how many instances the increase launches — the recorded
//! case being two hooks over one instance raised by `SetDesiredCapacity`.
//!
//! The sentences and the `LifecycleState` values are spelled out here rather than taken from
//! the crate, so no row can pass on the implementation's own word for them.

use smithy_server_runtime::MultiServiceRouter;

use crate::lifecycle_hook_execution::{
    create_group, ec2_state, fixture, held_actions, instance_states, put_hook, state_of, CONTINUE,
    EC2_RUNNING, IN_SERVICE, LAUNCHING, PENDING_WAIT,
};

/// The Query error code this service refuses a client request with.
const VALIDATION_ERROR: &str = "ValidationError";

/// How many times, back to back, the group is read again after a refused callback to show the
/// refusal released nothing.
///
/// Reads alone, with nothing slept for and nothing timed: a hold this service releases only on
/// a callback or on the hook's own heartbeat timeout must survive being looked at, however
/// often and however fast.
const READS_AFTER_A_REFUSAL: usize = 5;

/// Which call raises the group's capacity, the ones this service accepts a new
/// `DesiredCapacity` through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Raise {
    /// `SetDesiredCapacity`, stating `HonorCooldown` — the recorded form.
    SetDesiredCapacity { honor_cooldown: Option<bool> },
    /// `UpdateAutoScalingGroup`, which carries the new capacity as one member of the group's
    /// configuration.
    UpdateAutoScalingGroup,
}

/// One case of the rule.
#[derive(Debug)]
struct Row {
    case: &'static str,
    /// How the capacity is raised.
    raise: Raise,
    /// How many launching hooks the group carries, which is how many actions hold each launch.
    hooks: usize,
    /// The capacity the group is raised to, which is how many instances the increase launches.
    desired: i32,
}

/// The rows, differing along what the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "one hook, one instance, SetDesiredCapacity without HonorCooldown",
        raise: Raise::SetDesiredCapacity {
            honor_cooldown: None,
        },
        hooks: 1,
        desired: 1,
    },
    Row {
        case: "two hooks, one instance, SetDesiredCapacity with HonorCooldown=false",
        raise: Raise::SetDesiredCapacity {
            honor_cooldown: Some(false),
        },
        hooks: 2,
        desired: 1,
    },
    Row {
        case: "three hooks, one instance, UpdateAutoScalingGroup",
        raise: Raise::UpdateAutoScalingGroup,
        hooks: 3,
        desired: 1,
    },
    Row {
        case: "two hooks, two instances, SetDesiredCapacity with HonorCooldown=false",
        raise: Raise::SetDesiredCapacity {
            honor_cooldown: Some(false),
        },
        hooks: 2,
        desired: 2,
    },
];

/// The hook names of a row, one per hold.
fn hook_names(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("hook-{n}")).collect()
}

/// The sentence a callback naming an instance that is STILL held, under a hook holding none of
/// it, is refused with: fixed text around the request's own two members.
fn under_hook_sentence(instance_id: &str, hook_name: &str) -> String {
    format!(
        "No active Lifecycle Action found with instance ID {instance_id} and HookName {hook_name}"
    )
}

/// The sentence a callback naming an instance its group holds no action for at all is refused
/// with: the same fixed text with the instance alone.
fn by_instance_sentence(instance_id: &str) -> String {
    format!("No active Lifecycle Action found with instance ID {instance_id}")
}

/// Raise the group's capacity the way the row states, and answer the `(status, body)` of the
/// call that raised it.
async fn raise_capacity(
    router: &MultiServiceRouter,
    group: &str,
    raise: Raise,
    desired: i32,
) -> (u16, String) {
    let capacity = desired.to_string();
    match raise {
        Raise::SetDesiredCapacity { honor_cooldown } => {
            let mut params = vec![
                ("AutoScalingGroupName", group),
                ("DesiredCapacity", capacity.as_str()),
            ];
            let honor = honor_cooldown.map(|flag| flag.to_string());
            if let Some(honor) = honor.as_deref() {
                params.push(("HonorCooldown", honor));
            }
            crate::support::query(router, "SetDesiredCapacity", &params).await
        }
        Raise::UpdateAutoScalingGroup => {
            crate::support::query(
                router,
                "UpdateAutoScalingGroup",
                &[
                    ("AutoScalingGroupName", group),
                    ("DesiredCapacity", capacity.as_str()),
                ],
            )
            .await
        }
    }
}

/// Post one `CompleteLifecycleAction` addressed at `instance_id` under `hook`, and answer its
/// `(status, body)`.
async fn callback(
    router: &MultiServiceRouter,
    group: &str,
    hook: &str,
    instance_id: &str,
) -> (u16, String) {
    crate::support::query(
        router,
        "CompleteLifecycleAction",
        &[
            ("AutoScalingGroupName", group),
            ("LifecycleHookName", hook),
            ("LifecycleActionResult", CONTINUE),
            ("InstanceId", instance_id),
        ],
    )
    .await
}

/// The rule, for one row.
async fn the_first_read_rule_holds_for(index: usize, row: &Row) {
    let case = row.case;
    let (router, engine, subnet) = fixture().await;
    let group = format!("asg-first-read-{index}");
    // An empty group: nothing is launched until the capacity is raised below, so the hooks
    // are in front of every instance the row produces.
    create_group(&router, case, &group, &subnet, 0, &[]).await;

    let hooks = hook_names(row.hooks);
    for hook in &hooks {
        put_hook(&router, case, &group, hook, LAUNCHING, CONTINUE).await;
    }

    let (status, body) = raise_capacity(&router, &group, row.raise, row.desired).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the capacity increase must be accepted, got {status} with {body:?}"
    );

    // THE FIRST read after the call that raised the capacity: one instance per unit of new
    // capacity, each already held in the launching transition's wait state. Nothing is polled
    // for and nothing slept: a launch decided inside the call is observable to the request
    // that follows it.
    let launched = instance_states(&router, case, &group).await;
    let expected_states: Vec<(String, String)> = launched
        .iter()
        .map(|(id, _)| (id.clone(), PENDING_WAIT.to_string()))
        .collect();
    assert_eq!(
        launched.len(),
        usize::try_from(row.desired).expect("a desired capacity that fits in a usize"),
        "case {case:?}: the first read after the capacity increase must report {} instance(s), \
         got {launched:?}",
        row.desired
    );
    assert_eq!(
        launched, expected_states,
        "case {case:?}: the first read after the capacity increase must report every launched \
         instance {PENDING_WAIT:?}, got {launched:?}"
    );
    let instance_ids: Vec<String> = launched.into_iter().map(|(id, _)| id).collect();

    // Every hook of the group holds one action of every launched instance.
    let held = held_actions(&engine, &group);
    assert_eq!(
        held.len(),
        instance_ids.len() * row.hooks,
        "case {case:?}: every hook must hold one action of every launched instance, got {held:?}"
    );

    for instance_id in &instance_ids {
        for (resolved, hook) in hooks.iter().enumerate() {
            let outstanding = row.hooks - resolved - 1;
            let (status, body) = callback(&router, &group, hook, instance_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the callback of {hook:?} on {instance_id} must be accepted, got \
                 {status} with {body:?}"
            );

            // THE FIRST read after that callback: still waiting while another action of this
            // instance is outstanding, in service once the last one is resolved.
            let expected = if outstanding == 0 {
                IN_SERVICE
            } else {
                PENDING_WAIT
            };
            let seen = state_of(&router, case, &group, instance_id).await;
            assert_eq!(
                seen.as_deref(),
                Some(expected),
                "case {case:?}: the first read after the callback of {hook:?}, with {outstanding} \
                 action(s) of {instance_id} outstanding, must report it {expected:?}, got {seen:?}"
            );

            // The identical call, on the action it already consumed: refused naming what the
            // caller has to correct, and changing nothing.
            let outstanding_before = held_actions(&engine, &group);
            let (status, body) = callback(&router, &group, hook, instance_id).await;
            assert_eq!(
                status, 400,
                "case {case:?}: the repeated callback of {hook:?} on {instance_id} must be \
                 refused, got {status} with {body:?}"
            );
            let (code, message) = crate::lifecycle_hook_execution::refusal_of(&body);
            let sentence = if outstanding == 0 {
                by_instance_sentence(instance_id)
            } else {
                under_hook_sentence(instance_id, hook)
            };
            assert_eq!(
                (code.as_str(), message.as_str()),
                (VALIDATION_ERROR, sentence.as_str()),
                "case {case:?}: the repeated callback of {hook:?} on {instance_id} must be \
                 refused {VALIDATION_ERROR} {sentence:?}, got {code:?} {message:?}"
            );

            // And the refusal released nothing: not at the instant of it, and not over the
            // reads that follow it.
            for read in 0..READS_AFTER_A_REFUSAL {
                let seen = state_of(&router, case, &group, instance_id).await;
                assert_eq!(
                    seen.as_deref(),
                    Some(expected),
                    "case {case:?}: read {read} after the refused callback of {hook:?} must still \
                     report {instance_id} {expected:?}, got {seen:?}"
                );
                assert_eq!(
                    held_actions(&engine, &group),
                    outstanding_before,
                    "case {case:?}: read {read} after the refused callback of {hook:?} must leave \
                     every outstanding action alone"
                );
            }
        }

        // The admission is of THAT instance, which the service that owns it reports running —
        // on the first read there too.
        let ec2 = ec2_state(&router, case, instance_id).await;
        assert_eq!(
            ec2, EC2_RUNNING,
            "case {case:?}: Amazon EC2 must report the admitted instance {instance_id} \
             {EC2_RUNNING:?} on the first read, got {ec2:?}"
        );
    }

    // The group holds the instances it held all along, every one of them in service, and no
    // replacement for any of them.
    let settled = instance_states(&router, case, &group).await;
    let expected_settled: Vec<(String, String)> = instance_ids
        .iter()
        .map(|id| (id.clone(), IN_SERVICE.to_string()))
        .collect();
    assert_eq!(
        settled, expected_settled,
        "case {case:?}: the group must hold the instances it held all along, in service and with \
         no replacement, got {settled:?}"
    );
    assert!(
        held_actions(&engine, &group).is_empty(),
        "case {case:?}: every action of the launch must be resolved, got {:?}",
        held_actions(&engine, &group)
    );
}

/// One hook over one instance, raised by `SetDesiredCapacity` stating no `HonorCooldown`.
#[tokio::test]
async fn one_hook_holds_the_launch_on_the_first_read() {
    the_first_read_rule_holds_for(0, &ROWS[0]).await;
}

/// The recorded shape: two hooks over one instance, raised by `SetDesiredCapacity` with
/// `HonorCooldown=false`.
#[tokio::test]
async fn two_hooks_release_one_action_each_on_the_first_read() {
    the_first_read_rule_holds_for(1, &ROWS[1]).await;
}

/// The same rule where the capacity is raised through `UpdateAutoScalingGroup` instead.
#[tokio::test]
async fn an_updated_capacity_is_held_on_the_first_read() {
    the_first_read_rule_holds_for(2, &ROWS[2]).await;
}

/// Two instances at once: each is held under its own actions and admitted by its own last
/// callback.
#[tokio::test]
async fn every_instance_of_the_increase_is_held_on_the_first_read() {
    the_first_read_rule_holds_for(3, &ROWS[3]).await;
}
