// SPDX-License-Identifier: CC0-1.0

//! What a client learns about a deployment's LIFECYCLE HOOKS from a rule that selects on the
//! event's own `detail`, observed through an Amazon SQS queue behind that rule.
//!
//! The rule under test:
//!
//! > Every move of a deployment lifecycle hook is published as an `aws.ecs` /
//! > `ECS Hook State Change` event whose `detail` names, beside the hook itself, every
//! > resource a reader needs in order to act on it: the hook (`hookId`), what kind of hook it
//! > is (`hookType`), the stage it holds the rollout at (`lifecycleStage`), the rollout
//! > (`serviceDeploymentArn`) and the SERVICE that rollout belongs to (`serviceArn`). So a
//! > rule scoped to one service's hooks by `detail.serviceArn` alone receives one event per
//! > outstanding `hookId` when the hooks start awaiting an action, and one more for exactly
//! > the `hookId` a `ContinueServiceDeployment` resolves.
//!
//! The docs the rule is read off:
//!
//! * `DeploymentLifecycleHook$targetType`: "`PAUSE` - Pauses the deployment at the specified
//!   lifecycle stage until you call `ContinueServiceDeployment` to continue or roll back."
//! * `DeploymentLifecycleHookDetail$hookId`: "Use this value when calling
//!   `ContinueServiceDeployment`", and `$status`: "Valid values include AWAITING_ACTION,
//!   IN_PROGRESS, SUCCEEDED, FAILED, and TIMED_OUT."
//! * `PutTargets` ("for Lambda functions, Amazon SNS topics and Amazon SQS queues,
//!   EventBridge relies on resource-based policies") for the grant the queue target needs.
//!
//! The rows differ along WHERE the hooks sit in the rollout and HOW MANY of them share the
//! stage — the stages are members of `ServiceDeploymentLifecycleStage`
//! (`smithy_query(query="shape",shape="ServiceDeploymentLifecycleStage")`) that
//! `DeploymentLifecycleHook$lifecycleStages` admits a `PAUSE` hook at. Every wait is on a
//! CONDITION, looked for again until it holds.

use serde_json::{json, Value};

use crate::deployment_events_for_a_queue_watcher_that_calls_no_ecs::{collect_until, named};
use crate::ecs_wire::{cluster_with_capacity, ok, register_definition, string};
use crate::pause_hooks_sharing_a_stage::{
    configuration, continue_deployment, pause_hook, poll_deployment, waiting_hook_ids,
};
use crate::service_events_on_rules_scoped_before_the_service::{emulator, predicted_service_arn};
use crate::task_state_change_events::{given_queue, given_rule, grant_delivery};

/// What the envelopes say about themselves, spelled out here rather than imported from the
/// crate under test, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.ecs";
const HOOK_STATE_CHANGE: &str = "ECS Hook State Change";
const AWAITING_ACTION_EVENT: &str = "HOOK_AWAITING_ACTION";
const SUCCEEDED_EVENT: &str = "HOOK_SUCCEEDED";

/// The `DeploymentLifecycleHookTargetType` these rows configure, and the action a caller takes
/// on such a hook.
const PAUSE: &str = "PAUSE";
const CONTINUE: &str = "CONTINUE";

/// One row: the stage the row's `PAUSE` hooks are configured at, how many of them share it,
/// and the names this row's own cluster, service and rule carry.
struct Row {
    case: &'static str,
    stage: &'static str,
    hooks: usize,
    cluster: &'static str,
    service: &'static str,
    rule: &'static str,
}

/// The rows this suite spans: one hook at a stage before the green revision has started, and
/// two hooks sharing a stage after the production traffic shift is complete.
const ROWS: [Row; 2] = [
    Row {
        case: "one pause hook before the green revision starts",
        stage: "PRE_SCALE_UP",
        hooks: 1,
        cluster: "hookdetailone",
        service: "hookdetailonesvc",
        rule: "ecs-hook-detail-one",
    },
    Row {
        case: "two pause hooks sharing the stage after the production shift",
        stage: "POST_PRODUCTION_TRAFFIC_SHIFT",
        hooks: 2,
        cluster: "hookdetailtwo",
        service: "hookdetailtwosvc",
        rule: "ecs-hook-detail-two",
    },
];

/// The DISTINCT `detail.hookId`s the envelopes of `held` named `event_name` carry, sorted.
fn announced_hook_ids(held: &[Value], event_name: &str) -> Vec<String> {
    let mut ids: Vec<String> = named(held, event_name)
        .iter()
        .filter_map(|envelope| envelope["detail"]["hookId"].as_str().map(str::to_string))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// What EVERY hook event of a row says about itself: the envelope it travels in, and the
/// resources its `detail` names.
fn assert_hook_envelope(
    case: &str,
    envelope: &Value,
    service_arn: &str,
    deployment_arn: &str,
    stage: &str,
) {
    assert_eq!(
        envelope["source"],
        json!(EVENT_SOURCE),
        "case {case:?}: expected source {EVENT_SOURCE}, got {envelope}"
    );
    assert_eq!(
        envelope["detail-type"],
        json!(HOOK_STATE_CHANGE),
        "case {case:?}: expected detail-type {HOOK_STATE_CHANGE}, got {envelope}"
    );
    assert_eq!(
        envelope["detail"]["serviceArn"],
        json!(service_arn),
        "case {case:?}: expected the service the hook's rollout belongs to, got {envelope}"
    );
    assert_eq!(
        envelope["detail"]["serviceDeploymentArn"],
        json!(deployment_arn),
        "case {case:?}: expected the rollout the hook belongs to, got {envelope}"
    );
    assert_eq!(
        envelope["detail"]["hookType"],
        json!(PAUSE),
        "case {case:?}: expected the kind of hook that moved, got {envelope}"
    );
    assert_eq!(
        envelope["detail"]["lifecycleStage"],
        json!(stage),
        "case {case:?}: expected the stage the hook holds the rollout at, got {envelope}"
    );
    assert!(
        envelope["detail"]["hookId"]
            .as_str()
            .is_some_and(|hook_id| !hook_id.is_empty()),
        "case {case:?}: expected the event to name the hook it is about, got {envelope}"
    );
}

/// RULE: a rule scoped to one service's hooks by `detail.serviceArn` alone receives one
/// `HOOK_AWAITING_ACTION` per outstanding `hookId` of that service's rollout, and one
/// `HOOK_SUCCEEDED` for exactly the `hookId` each `CONTINUE` resolves.
#[tokio::test]
async fn hook_state_changes_name_the_service_the_rollout_belongs_to() {
    for row in &ROWS {
        let case = row.case;
        let router = emulator();

        // The rule and its queue are written BEFORE the service, against the ARN a client
        // predicts for it. The pattern selects on the DETAIL alone — nothing of the envelope's
        // `resources` — so an event reaches the queue only if its own detail names the service.
        let (url, queue_arn) = given_queue(&router, case, row.rule).await;
        let predicted = predicted_service_arn(row.cluster, row.service);
        given_rule(
            &router,
            case,
            row.rule,
            json!({
                "source": [EVENT_SOURCE],
                "detail-type": [HOOK_STATE_CHANGE],
                "detail": { "serviceArn": [&predicted] },
            }),
            &queue_arn,
        )
        .await;
        grant_delivery(&router, case, &url, &queue_arn).await;

        cluster_with_capacity(&router, row.cluster, case).await;
        let definition = register_definition(&router, row.service, case).await;
        let hooks: Vec<Value> = (0..row.hooks).map(|_| pause_hook(&[row.stage])).collect();
        let body = ok(
            &router,
            "CreateService",
            json!({
                "cluster": row.cluster,
                "serviceName": row.service,
                "taskDefinition": &definition,
                "desiredCount": 1,
                "launchType": "EC2",
                "deploymentConfiguration": configuration(hooks),
            }),
            case,
        )
        .await;
        let service_arn = string(&body["service"], "serviceArn", case);
        assert_eq!(
            service_arn, predicted,
            "case {case:?}: expected the minted ARN to be the one a client predicts"
        );
        let deployment_arn = string(&body["service"], "currentServiceDeployment", case);

        // Where the rollout stands, as the API reports it: the hookIds the events are judged
        // against come from the deployment's own record.
        let deployment = poll_deployment(
            &router,
            &deployment_arn,
            &format!("{} hook(s) waiting at {}", row.hooks, row.stage),
            case,
            |deployment| waiting_hook_ids(deployment, case).len() >= row.hooks,
        )
        .await;
        let waiting = waiting_hook_ids(&deployment, case);
        assert_eq!(
            waiting.len(),
            row.hooks,
            "case {case:?}: expected exactly {} hook(s) waiting at {}, got {deployment}",
            row.hooks,
            row.stage
        );
        let mut issued = waiting.clone();
        issued.sort();

        // One announcement per outstanding hookId reaches the rule's queue, and exactly those.
        // What a `ReceiveMessage` answered is taken off the queue, so every envelope read stays
        // in one accumulator per row rather than being looked for again.
        let mut received: Vec<Value> = collect_until(
            &router,
            case,
            &url,
            &format!("{AWAITING_ACTION_EVENT} for each of {waiting:?}"),
            |held| announced_hook_ids(held, AWAITING_ACTION_EVENT) == issued,
        )
        .await;
        for envelope in named(&received, AWAITING_ACTION_EVENT) {
            assert_hook_envelope(case, envelope, &service_arn, &deployment_arn, row.stage);
        }
        assert_eq!(
            announced_hook_ids(&received, AWAITING_ACTION_EVENT),
            issued,
            "case {case:?}: expected the announced hooks to be the issued ones and no more, \
             got {received:?}"
        );
        assert!(
            announced_hook_ids(&received, SUCCEEDED_EVENT).is_empty(),
            "case {case:?}: expected no hook to be reported resolved before it was acted on, \
             got {received:?}"
        );

        // Each waiting hook takes its own CONTINUE, and that resolves the hook it names and no
        // other: the announcements accumulate one hookId per continue taken.
        let mut resolved: Vec<String> = Vec::new();
        for hook_id in &waiting {
            let answered =
                continue_deployment(&router, &deployment_arn, hook_id, CONTINUE, case).await;
            assert_eq!(
                answered, deployment_arn,
                "case {case:?}: expected the continued rollout's own ARN"
            );
            resolved.push(hook_id.clone());
            resolved.sort();
            received.extend(
                collect_until(
                    &router,
                    case,
                    &url,
                    &format!("{SUCCEEDED_EVENT} for {hook_id}"),
                    |held| {
                        announced_hook_ids(held, SUCCEEDED_EVENT)
                            .contains(&hook_id.to_string())
                    },
                )
                .await,
            );
            assert_eq!(
                announced_hook_ids(&received, SUCCEEDED_EVENT),
                resolved,
                "case {case:?}: expected exactly the hooks continued so far to be reported \
                 resolved, got {received:?}"
            );
        }
        for envelope in named(&received, SUCCEEDED_EVENT) {
            assert_hook_envelope(case, envelope, &service_arn, &deployment_arn, row.stage);
        }
        assert_eq!(
            announced_hook_ids(&received, SUCCEEDED_EVENT),
            issued,
            "case {case:?}: expected every issued hook to be reported resolved once it was \
             continued, got {received:?}"
        );
    }
}
