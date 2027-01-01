// SPDX-License-Identifier: CC0-1.0

//! Which scalable target a scheduled action's ARN names.
//!
//! RULE: the id segment of a `ScheduledActionARN` — the one between `scheduledAction:` and the
//! `resource/...` part — is the SCALABLE TARGET's own identifier, the hexadecimal digits that
//! target's `ScalableTargetARN` ends with, written `8-4-4-4-12`. The segment sits before the
//! resource the action belongs to and names it rather than the action, which the
//! `scheduledActionName` segment at the end does. Everything else follows from that: every
//! action of one target carries the same segment, two dimensions of one resource (two targets)
//! carry different ones, and nothing that happens to the ACTIONS changes it — an upsert, a
//! sibling's delete, or a re-put under a deleted name.
//!
//! The rows span what the rule generalises over: several target identities (two dimensions of
//! one resource, and a second namespace), several actions per target, and the three ways an
//! action's own life can change around a stable target.

use serde_json::{json, Value};

use crate::emulator::{scalable_target_id, Emulator, ACCOUNT, REGION};

/// The dimensions the rows register. The first two are two capacity properties of ONE DynamoDB
/// table — so they are two targets of one resource — and the third is another namespace
/// altogether.
const DIMENSIONS: &[&str] = &[
    "dynamodb:table:ReadCapacityUnits",
    "dynamodb:table:WriteCapacityUnits",
    "ecs:service:DesiredCount",
];

/// The actions each target is given, so a row is about more than one action on one target.
const ACTION_NAMES: &[&str] = &["nightly-scale-out", "weekend-scale-in"];

/// Put a scheduled action on `target` and assert the call succeeded.
async fn put(emulator: &Emulator, target: &Value, name: &str, schedule: &str) {
    let mut request = target.clone();
    request["ScheduledActionName"] = json!(name);
    request["Schedule"] = json!(schedule);
    request["ScalableTargetAction"] = json!({"MinCapacity": 1, "MaxCapacity": 5});
    let (status, body) = emulator.call("PutScheduledAction", request).await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected PutScheduledAction to answer 200, got {status} {body:?}"
    );
}

/// The `ScheduledActionARN` of every action of `target`, by action name.
async fn arns(emulator: &Emulator, target: &Value) -> Vec<(String, String)> {
    let request = json!({
        "ServiceNamespace": target["ServiceNamespace"],
        "ResourceId": target["ResourceId"],
        "ScalableDimension": target["ScalableDimension"],
    });
    let (status, body) = emulator.call("DescribeScheduledActions", request).await;
    assert_eq!(
        status, 200,
        "case {target:?}: expected DescribeScheduledActions to answer 200, got {status} {body:?}"
    );
    body["ScheduledActions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {target:?}: expected a ScheduledActions list, got {body:?}"))
        .iter()
        .map(|action| {
            (
                action["ScheduledActionName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                action["ScheduledActionARN"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The ARN a scheduled action of `target` whose target carries `target_id` must hold.
fn expected_arn(target: &Value, target_id: &str, name: &str) -> String {
    format!(
        "arn:aws:autoscaling:{REGION}:{ACCOUNT}:scheduledAction:{target_id}:resource/{}/{}:\
         scheduledActionName/{name}",
        target["ServiceNamespace"].as_str().unwrap_or_default(),
        target["ResourceId"].as_str().unwrap_or_default(),
    )
}

#[tokio::test]
async fn a_scheduled_action_arn_names_its_scalable_target_by_that_targets_own_id() {
    let emulator = Emulator::empty();
    let mut segments: Vec<(String, String)> = Vec::new();

    for dimension in DIMENSIONS {
        let target = emulator.given_target(dimension, 1, 20).await;
        let target_id = scalable_target_id(&emulator.target_arn(&target).await);
        for name in ACTION_NAMES {
            put(&emulator, &target, name, "rate(1 hour)").await;
        }

        for (name, arn) in arns(&emulator, &target).await {
            let expected = expected_arn(&target, &target_id, &name);
            assert_eq!(
                arn, expected,
                "case \"{dimension} / {name}\": expected {expected:?}, got {arn:?}"
            );
        }
        segments.push(((*dimension).to_string(), target_id));
    }

    // Two targets are two resources, so no two of them share the segment — the two dimensions
    // of ONE DynamoDB table included.
    for (left, right) in segments.iter().zip(segments.iter().skip(1)) {
        assert_ne!(
            left.1, right.1,
            "case \"{} beside {}\": expected two targets to carry different ids",
            left.0, right.0
        );
    }
}

#[tokio::test]
async fn the_id_segment_survives_an_upsert_a_siblings_delete_and_a_re_put() {
    let emulator = Emulator::empty();
    let target = emulator
        .given_target("dynamodb:table:WriteCapacityUnits", 1, 20)
        .await;
    let target_id = scalable_target_id(&emulator.target_arn(&target).await);
    let [first, second] = [ACTION_NAMES[0], ACTION_NAMES[1]];
    put(&emulator, &target, first, "rate(1 hour)").await;
    put(&emulator, &target, second, "rate(2 hours)").await;

    let expected_first = expected_arn(&target, &target_id, first);
    let expected_second = expected_arn(&target, &target_id, second);
    let stated = |listed: &[(String, String)], name: &str| {
        listed
            .iter()
            .find(|(action, _)| action == name)
            .map(|(_, arn)| arn.clone())
    };

    // (case, what happens to the actions, the ARNs each action must hold afterwards)
    let listed = arns(&emulator, &target).await;
    assert_eq!(
        (stated(&listed, first), stated(&listed, second)),
        (
            Some(expected_first.clone()),
            Some(expected_second.clone())
        ),
        "case \"both actions put\": expected both ARNs to name the target's own id, got {listed:?}"
    );

    // An upsert changes the schedule and nothing about the identity.
    put(&emulator, &target, first, "rate(3 hours)").await;
    let listed = arns(&emulator, &target).await;
    assert_eq!(
        stated(&listed, first),
        Some(expected_first.clone()),
        "case \"an upsert\": expected the ARN to be unchanged, got {listed:?}"
    );

    // A sibling's delete leaves the surviving action's ARN alone.
    let mut removal = target.clone();
    removal["ScheduledActionName"] = json!(second);
    let (status, body) = emulator.call("DeleteScheduledAction", removal).await;
    assert_eq!(
        status, 200,
        "case \"a sibling's delete\": expected 200, got {status} {body:?}"
    );
    let listed = arns(&emulator, &target).await;
    assert_eq!(
        listed.len(),
        1,
        "case \"a sibling's delete\": expected one action left, got {listed:?}"
    );
    assert_eq!(
        stated(&listed, first),
        Some(expected_first),
        "case \"a sibling's delete\": expected the surviving ARN to be unchanged, got {listed:?}"
    );

    // And the deleted name is reusable: the action put under it again carries the same ARN it
    // did before, because the target it belongs to is the same resource.
    put(&emulator, &target, second, "rate(4 hours)").await;
    let listed = arns(&emulator, &target).await;
    assert_eq!(
        stated(&listed, second),
        Some(expected_second),
        "case \"a re-put under a deleted name\": expected the same ARN as before, got {listed:?}"
    );
}
