// SPDX-License-Identifier: CC0-1.0

//! A ONE-TIME `at(...)` schedule whose target is a UNIVERSAL one is invoked, and invoked
//! EXACTLY ONCE: end to end over the wire through the real `MultiServiceRouter`, with AWS
//! Batch, Amazon SQS and IAM mounted beside EventBridge Scheduler on ONE engine — so the
//! occurrence is asserted where a client observes it, in the tags AWS Batch's own
//! `ListTagsForResource` reports for the resource the invoked call acts on.
//!
//! RULE: an `ENABLED` schedule whose `ScheduleExpression` is a one-time `at(<instant>)`
//! has a series of exactly ONE occurrence — "completes invoking the target" is what
//! `ActionAfterCompletion` is applied at
//! (`smithy_query(query="operation",operation="CreateSchedule")`) — so EventBridge
//! Scheduler makes the call its `Target` names once, at that instant, and never again for
//! the life of the schedule, whatever group the schedule lives in and whatever name inside
//! `Name`'s published bounds it carries; with `ActionAfterCompletion` `NONE` the completed
//! schedule stays resolvable, so its series being over is not its record having gone away.
//!
//! The firing itself, the reserved context attributes and the permissions the call is
//! subject to are the table in `tests/all/universal_target_batch_invocation.rs`, and what a
//! same-named sibling in another group settles is
//! `tests/all/same_named_schedules_dispatch_independently.rs`; what those two do not assert
//! is the one dimension here — that a completed one-time series stays completed, which is
//! asserted by REMOVING the effect of the occurrence through the invoked service's own
//! `UntagResource` and watching for it to come back.
//!
//! The rows span the class rather than one recorded case: they differ along the GROUP the
//! schedule lives in (the built-in one and two created ones) and along its NAME (the
//! published one-character minimum, the published 64-character maximum, and a name using
//! every character class the pattern admits).
//!
//! Nothing here waits for a fixed span: each wait watches for the CONDITION it expects
//! until a generous deadline, and the check of the occurrence that must NOT happen again
//! keeps looking for as long as one this emulator would have made needs.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::schedule_invocation::{
    at_expression_body, given_execution_role_granting, schedule_read, scheduler, seconds_from_now,
    POLL_INTERVAL, REGION,
};
use crate::universal_target_batch_invocation::{
    batch, emulator, given_group, given_scheduling_policy, listed_tags, SCHEDULE_ARN_ATTRIBUTE,
    TAG_RESOURCE, UNIVERSAL_TARGET,
};
use crate::wire_harness::{account_id, encode_label};

/// How long the wait for the occurrences watches for the condition it expects: room for
/// the invocation clock's ticks and the in-process calls on a host running every suite at
/// once, not a latency expectation.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long the check of the occurrence that must NOT happen again keeps looking, so a
/// second invocation this emulator would have made has had its chance. Nothing is asserted
/// about how long anything took.
const QUIET_WINDOW: Duration = Duration::from_secs(10);

/// How far ahead of its own create each row states its one occurrence.
const OCCURRENCE_IN: u64 = 6;

/// The built-in schedule group every account owns, which one row fires from.
const BUILT_IN_GROUP: &str = "default";

/// The published bounds of `Name`'s `@length`
/// (`smithy_query(query="shape",shape="com.amazonaws.scheduler#Name")`: min 1, max 64).
const NAME_MIN: usize = 1;
const NAME_MAX: usize = 64;

/// The `ActionAfterCompletion` that LEAVES a completed schedule in place, so the absence
/// of a second occurrence is the series being over rather than the record having gone.
const NONE_AFTER_COMPLETION: &str = "NONE";

/// The `ScheduleState` every row is written in, as that enum spells it.
const ENABLED: &str = "ENABLED";

/// One row: the group its schedule lives in, and the name it carries.
struct Row {
    case: &'static str,
    /// The group the schedule is written in, which is what its own ARN carries.
    group: &'static str,
    /// Built when the row runs, so a length bound is COMPUTED rather than typed out.
    name: fn() -> String,
}

/// A name of exactly [`NAME_MAX`] characters: the published maximum, computed from the
/// prefix that tells this row's schedule from the others rather than typed out.
fn longest_name() -> String {
    let prefix = "fires-once-at-the-published-maximum-";
    format!("{prefix}{}", "w".repeat(NAME_MAX - prefix.len()))
}

const ROWS: &[Row] = &[
    Row {
        case: "the published one-character minimum, in the built-in group",
        group: BUILT_IN_GROUP,
        name: || "q".to_string(),
    },
    Row {
        case: "the published 64-character maximum, in a created group",
        group: "fires-once-group-a",
        name: longest_name,
    },
    Row {
        case: "every character class the name pattern admits, in a created group",
        group: "fires-once-group-b",
        name: || "Fir3s.once_a-1".to_string(),
    },
];

/// The ARN a schedule of `name` in `group` is identified by: the total function of the
/// partition, the service, the Region, the account, the group and the name that a schedule
/// ARN is, written out here so the expectation is computed rather than read back out of
/// the answer being checked.
fn schedule_arn(group: &str, name: &str) -> String {
    format!(
        "arn:aws:scheduler:{REGION}:{}:schedule/{group}/{name}",
        account_id()
    )
}

/// The tag key row `index` writes, so every schedule of the table has a key of its own on
/// the one resource they all tag.
fn tag_key(index: usize) -> String {
    format!("fired-once-{index}")
}

/// What one prepared row carries into the assertions on its occurrence.
struct Prepared {
    case: &'static str,
    group: &'static str,
    name: String,
    /// The key the row's call writes, and the ARN the substituted attribute must leave as
    /// its value.
    key: String,
    expected: String,
}

/// Every row: the one-time occurrence makes the AWS SDK call its universal target names —
/// observed as the tag it leaves on the resource `Target.Input` names, valued with the
/// firing schedule's own group-qualified ARN — and once that effect is UNDONE through the
/// invoked service's own API it does not come back, because the series was of exactly one
/// occurrence; the completed schedule itself is still resolvable all the while.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_one_time_universal_occurrence_is_invoked_once_and_never_again() {
    let emulator = emulator();
    let table = "the one-time universal occurrence table";
    // ONE resource every occurrence of the table tags, so each schedule's own tag is read
    // side by side with the others on the resource they all act on.
    let policy_arn = given_scheduling_policy(&emulator, table, "fires-once-policy").await;
    let role = given_execution_role_granting(
        &emulator,
        table,
        "fires-once-role",
        &[(TAG_RESOURCE, policy_arn.as_str())],
    )
    .await;

    let mut prepared = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        prepared.push(written(&emulator, index, row, &role, &policy_arn).await);
    }

    // Every row's occurrence has written its own tag, valued with its own ARN. The wait
    // watches for that condition rather than for a span.
    let expected: BTreeMap<String, String> = prepared
        .iter()
        .map(|state| (state.key.clone(), state.expected.clone()))
        .collect();
    let deadline = Instant::now() + PATIENCE;
    loop {
        let tags = listed_tags(&emulator, table, &policy_arn).await;
        let missing: BTreeMap<&String, &String> = expected
            .iter()
            .filter(|(key, value)| tags.get(*key) != Some(*value))
            .collect();
        if missing.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {table:?}: expected every one-time schedule to invoke its universal \
             target with its own ARN; still missing {missing:?}, got {tags:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // The effect of each occurrence is undone through the invoked service's OWN API, so a
    // second occurrence of any row would be visible as its key coming back.
    for state in &prepared {
        untag(&emulator, state, &policy_arn).await;
    }

    // ...and it does not come back, however long the check keeps looking, while each
    // completed schedule is still resolvable in its own group and still `ENABLED`: the
    // series is over, not the record gone.
    let deadline = Instant::now() + QUIET_WINDOW;
    while Instant::now() < deadline {
        let tags = listed_tags(&emulator, table, &policy_arn).await;
        for state in &prepared {
            let case = state.case;
            assert!(
                !tags.contains_key(&state.key),
                "case {case:?}: expected the one-time series to invoke the target once, so \
                 no {:?} tag after it was removed, got {tags:?}",
                state.key
            );
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    for state in &prepared {
        let case = state.case;
        let (status, read) = schedule_read(&emulator, state.group, &state.name).await;
        assert_eq!(
            (status, read["Arn"].as_str(), read["State"].as_str()),
            (
                200,
                Some(schedule_arn(state.group, &state.name).as_str()),
                Some(ENABLED),
            ),
            "case {case:?}: expected the completed schedule to stay resolvable, got {status} \
             {read}"
        );
    }
}

/// Write one row's schedule, pointed at the universal tag write, and hold its create's own
/// answer to the ARN the group and the name make: what the row then expects its occurrence
/// to have done.
async fn written(
    emulator: &MultiServiceRouter,
    index: usize,
    row: &'static Row,
    role: &str,
    policy_arn: &str,
) -> Prepared {
    let case = row.case;
    let name = (row.name)();
    assert!(
        (NAME_MIN..=NAME_MAX).contains(&name.len()),
        "case {case:?}: the row's own name is inside the published bounds, got {} characters",
        name.len()
    );
    if row.group != BUILT_IN_GROUP {
        given_group(emulator, case, row.group).await;
    }

    let key = tag_key(index);
    // The instant is pinned immediately before the write that states it, so it is still
    // ahead of the clock however loaded the host is.
    let at = seconds_from_now(OCCURRENCE_IN);
    let input = json!({ "ResourceArn": policy_arn, "Tags": { &key: SCHEDULE_ARN_ATTRIBUTE } })
        .to_string();
    let (status, created) = scheduler(
        emulator,
        "POST",
        &format!("/schedules/{name}"),
        Some(json!({
            "GroupName": row.group,
            "ScheduleExpression": format!("at({})", at_expression_body(at)),
            "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" },
            "State": ENABLED,
            "ActionAfterCompletion": NONE_AFTER_COMPLETION,
            "Target": {
                "Arn": UNIVERSAL_TARGET,
                "RoleArn": role,
                "Input": input,
            },
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSchedule answered {status} {created}"
    );
    let arn = schedule_arn(row.group, &name);
    assert_eq!(
        created["ScheduleArn"].as_str(),
        Some(arn.as_str()),
        "case {case:?}: expected the create to answer {arn:?}, got {created}"
    );
    Prepared {
        case,
        group: row.group,
        name,
        key,
        expected: arn,
    }
}

/// Remove the tag the row's occurrence wrote, through AWS Batch's own `UntagResource`
/// (`DELETE /v1/tags/{resourceArn}?tagKeys=...`), and hold the invoked service to having
/// removed it: the key is gone when the watch for a second occurrence begins.
async fn untag(emulator: &MultiServiceRouter, state: &Prepared, policy_arn: &str) {
    let case = state.case;
    let (status, removed) = batch(
        emulator,
        "DELETE",
        &format!(
            "/v1/tags/{}?tagKeys={}",
            encode_label(policy_arn),
            encode_label(&state.key)
        ),
        None,
    )
    .await;
    // This suite is about the SCHEDULE's series, so the removal is held only to having
    // been accepted — which status AWS Batch's own tag frontend reports a body-less
    // mutation with is that service's own statement, asserted in its own crate.
    assert!(
        (200..300).contains(&status),
        "case {case:?}: UntagResource answered {status} {removed}"
    );
    let tags = listed_tags(emulator, case, policy_arn).await;
    assert!(
        !tags.contains_key(&state.key),
        "case {case:?}: expected the removal of {:?} to be held by the invoked service, got \
         {tags:?}",
        state.key
    );
}
