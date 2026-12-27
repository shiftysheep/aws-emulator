// SPDX-License-Identifier: CC0-1.0

//! What the ROLLBACK action taken at a `PAUSE` lifecycle hook ANNOUNCES, observed by a client
//! that reads an Amazon SQS queue behind an EventBridge rule.
//!
//! The rule under test:
//!
//! > A rollback taken at a deployment lifecycle hook is that hook's verdict that the
//! > deployment must not go on, and Amazon ECS publishes it onto the account's default event
//! > bus as a deployment event of its own — `source` `aws.ecs`, `detail-type`
//! > `ECS Deployment State Change`, `resources` naming the service, and a `detail` whose
//! > `eventName` is `HOOK_FAILED`, whose `eventType` is `ERROR` and whose `deploymentId` is
//! > the rollout that was undone — so a client gating a release on its validation hooks sees
//! > the verdict without calling Amazon ECS at all. The service itself goes back onto the task
//! > definition revision the rollout before it released, and the rolled-back rollout waits at
//! > none of the hooks of the stage it stood at any more.
//!
//! The docs the rule is read off:
//!
//! * `ContinueServiceDeployment$action`: "ROLLBACK - Rolls back the deployment to the previous
//!   service revision."
//! * `ServiceDeployment$rollback` / `Rollback$serviceRevisionArn`: "The ARN of the service
//!   revision deployed as part of the rollback", and `ServiceDeploymentStatus`'s
//!   `ROLLBACK_SUCCESSFUL`.
//! * `DeploymentLifecycleHookDetail$status`: "Valid values include AWAITING_ACTION,
//!   IN_PROGRESS, SUCCEEDED, FAILED, and TIMED_OUT."
//! * The Amazon ECS Developer Guide's service deployment state change events for the envelope
//!   a deployment event is published in, and `PutTargets` ("for Lambda functions, Amazon SNS
//!   topics and Amazon SQS queues, EventBridge relies on resource-based policies") for the
//!   grant the queue target needs.
//!
//! The rows differ along WHERE the rolled-back rollout stood: at a stage carrying one pause
//! hook and at a stage carrying two, which is what says the announcement is about the hook the
//! action was taken at rather than about the only hook there was. Every wait is on a CONDITION,
//! looked for again until it holds.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::deployment_events_for_a_queue_watcher_that_calls_no_ecs::named;
use crate::ecs_wire::{
    cluster_with_capacity, list, ok, register_definition, string, ACCOUNT, SIGNED_REGION,
};
use crate::pause_hooks_sharing_a_stage::{
    configuration, continue_deployment, describe_deployment, pause_hook, poll_deployment,
    waiting_hook_ids,
};
use crate::service_events_on_rules_scoped_before_the_service::{emulator, predicted_service_arn};
use crate::task_state_change_events::{drain, given_queue, given_rule, grant_delivery};

/// What the envelopes say about themselves, spelled out here rather than imported from the
/// crate under test, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.ecs";
const HOOK_STATE_CHANGE: &str = "ECS Hook State Change";
const HOOK_FAILED_EVENT: &str = "HOOK_FAILED";
const AWAITING_ACTION_EVENT: &str = "HOOK_AWAITING_ACTION";
const ERROR: &str = "ERROR";
const INFO: &str = "INFO";

/// The `ServiceDeploymentStatus` a rollback that has run its course leaves the rollout in.
const ROLLBACK_SUCCESSFUL: &str = "ROLLBACK_SUCCESSFUL";

/// The `ServiceDeploymentStatus` of a rollout that reached the steady state it was rolling
/// out.
const SUCCESSFUL: &str = "SUCCESSFUL";

/// The `DeploymentLifecycleHookStatus` of a hook still waiting for an action.
const AWAITING_ACTION: &str = "AWAITING_ACTION";

/// The `DeploymentLifecycleHookTargetType` of the hooks these rows configure.
const PAUSE: &str = "PAUSE";

/// The ARN a cluster of this account is named by, as a client predicts it.
fn cluster_arn(cluster: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{cluster}")
}

/// How often a poll looks again, and how long it keeps looking: generous, since every wait is
/// on a CONDITION and stops the instant it holds.
const LOOK_INTERVAL: Duration = Duration::from_millis(50);
const LOOK_BUDGET: Duration = Duration::from_secs(90);

/// One row: how many `PAUSE` hooks the stage the rolled-back rollout stands at carries, and
/// the names this row's own cluster, service, family and rule carry.
struct Row {
    case: &'static str,
    hooks: usize,
    cluster: &'static str,
    service: &'static str,
    rule: &'static str,
}

/// The rows this suite spans.
const ROWS: [Row; 2] = [
    Row {
        case: "a rollback at a stage carrying one pause hook",
        hooks: 1,
        cluster: "hookfailedone",
        service: "hookfailedonesvc",
        rule: "ecs-hook-failed-one",
    },
    Row {
        case: "a rollback at a stage carrying two pause hooks",
        hooks: 2,
        cluster: "hookfailedtwo",
        service: "hookfailedtwosvc",
        rule: "ecs-hook-failed-two",
    },
];

/// The stage the hooks of both rows are configured at.
const STAGE: &str = "POST_SCALE_UP";

/// The service, as `DescribeServices` reports it.
async fn describe_service(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    case: &str,
) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [name] }),
        case,
    )
    .await;
    list(&body, "services", case)
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service {name} back, got {body}"))
        .clone()
}

/// The `Deployment$id` of the service's PRIMARY deployment — the rollout it is making now.
async fn primary_deployment_id(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    case: &str,
) -> String {
    let service = describe_service(router, cluster, name, case).await;
    let primary = list(&service, "deployments", case)
        .into_iter()
        .find(|deployment| deployment["status"] == json!("PRIMARY"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a PRIMARY deployment of {name}, got {service}")
        });
    string(&primary, "id", case)
}

/// Poll the queue at `url` — and only the queue — until `held` holds of everything delivered,
/// and answer all of it.
async fn collect_until(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    what: &str,
    held: impl Fn(&[Value]) -> bool,
) -> Vec<Value> {
    let deadline = Instant::now() + LOOK_BUDGET;
    let mut collected: Vec<Value> = Vec::new();
    loop {
        collected.extend(drain(router, case, url).await);
        if held(&collected) {
            return collected;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}, got {collected:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// RULE: the rollback taken at a pause hook reaches the rule's queue as `HOOK_FAILED` with the
/// severity of a failure, names the rollout it undid, and leaves the service on the revision
/// the rollout before it released.
#[tokio::test]
async fn a_rollback_at_a_pause_hook_announces_hook_failed_and_keeps_the_previous_revision() {
    for row in &ROWS {
        let case = row.case;
        let router = emulator();

        // The rule and its queue are written BEFORE the service, against the ARN a client
        // predicts for it.
        let (url, queue_arn) = given_queue(&router, case, row.rule).await;
        let predicted = predicted_service_arn(row.cluster, row.service);
        given_rule(
            &router,
            case,
            row.rule,
            json!({
                "source": [EVENT_SOURCE],
                "detail-type": [HOOK_STATE_CHANGE],
                "resources": [&predicted],
                // Every event of the hook family, selected the way a client that cares about
                // its hooks and nothing else selects them: `EventPattern` content filtering on
                // the `eventName` the family shares.
                "detail": { "eventName": [{ "prefix": "HOOK_" }] },
            }),
            &queue_arn,
        )
        .await;
        grant_delivery(&router, case, &url, &queue_arn).await;

        cluster_with_capacity(&router, row.cluster, case).await;
        let first = register_definition(&router, row.service, case).await;
        let second = register_definition(&router, row.service, case).await;

        // The revision the service runs first, which is the one a rollback puts back.
        let body = ok(
            &router,
            "CreateService",
            json!({
                "cluster": row.cluster,
                "serviceName": row.service,
                "taskDefinition": &first,
                "desiredCount": 1,
                "launchType": "EC2",
            }),
            case,
        )
        .await;
        let service_arn = string(&body["service"], "serviceArn", case);
        assert_eq!(
            service_arn, predicted,
            "case {case:?}: expected the minted ARN to be the one a client predicts"
        );
        let released = string(&body["service"], "currentServiceDeployment", case);
        poll_deployment(
            &router,
            &released,
            &format!("the first rollout to reach {SUCCESSFUL}"),
            case,
            |deployment| deployment["status"] == json!(SUCCESSFUL),
        )
        .await;

        // The rollout that pauses: one hook per row at the stage, each waiting for its own
        // action.
        let hooks: Vec<Value> = (0..row.hooks).map(|_| pause_hook(&[STAGE])).collect();
        let body = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": row.cluster,
                "service": row.service,
                "taskDefinition": &second,
                "deploymentConfiguration": configuration(hooks),
            }),
            case,
        )
        .await;
        let rolled_back = string(&body["service"], "currentServiceDeployment", case);
        let deployment = poll_deployment(
            &router,
            &rolled_back,
            &format!("{} hook(s) waiting at {STAGE}", row.hooks),
            case,
            |deployment| waiting_hook_ids(deployment, case).len() >= row.hooks,
        )
        .await;
        let waiting = waiting_hook_ids(&deployment, case);
        assert_eq!(
            waiting.len(),
            row.hooks,
            "case {case:?}: expected {} hook(s) of {STAGE} waiting, got {deployment}",
            row.hooks
        );
        let undone = primary_deployment_id(&router, row.cluster, row.service, case).await;

        // Reaching the stage is the hooks' own move, and the bus carries one event per hook:
        // a client watching the queue learns WHICH hook it has to act on.
        let awaiting = collect_until(
            &router,
            case,
            &url,
            &format!("{AWAITING_ACTION_EVENT} for each of {waiting:?}"),
            |held| {
                let announced: Vec<&Value> = named(held, AWAITING_ACTION_EVENT);
                waiting.iter().all(|hook_id| {
                    announced
                        .iter()
                        .any(|envelope| envelope["detail"]["hookId"] == json!(hook_id))
                })
            },
        )
        .await;
        for envelope in named(&awaiting, AWAITING_ACTION_EVENT) {
            assert_eq!(
                envelope["detail"]["eventType"],
                json!(INFO),
                "case {case:?}: expected a waiting hook to be reported as progress, got \
                 {envelope}"
            );
            assert_eq!(
                envelope["detail"]["lifecycleStage"],
                json!(STAGE),
                "case {case:?}: expected the stage the hook holds the rollout at, got {envelope}"
            );
            assert_eq!(
                envelope["detail"]["deploymentId"],
                json!(undone),
                "case {case:?}: expected the rollout the hook belongs to, got {envelope}"
            );
        }

        // The rollback, taken at the FIRST of the hooks that stage carries.
        let answered =
            continue_deployment(&router, &rolled_back, &waiting[0], "ROLLBACK", case).await;
        assert_eq!(
            answered, rolled_back,
            "case {case:?}: expected the rolled-back rollout's own ARN"
        );

        // What the queue behind the rule received: the hook's verdict, as a deployment event
        // of its own.
        let delivered = collect_until(
            &router,
            case,
            &url,
            &format!("{HOOK_FAILED_EVENT} for the rollout {undone}"),
            |held| {
                named(held, HOOK_FAILED_EVENT)
                    .iter()
                    .any(|envelope| envelope["detail"]["deploymentId"] == json!(undone))
            },
        )
        .await;
        let envelope = named(&delivered, HOOK_FAILED_EVENT)
            .into_iter()
            .find(|envelope| envelope["detail"]["deploymentId"] == json!(undone))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a {HOOK_FAILED_EVENT} naming {undone}")
            })
            .clone();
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
        assert!(
            envelope["resources"]
                .as_array()
                .is_some_and(|held| held.contains(&json!(&service_arn))),
            "case {case:?}: expected resources to name {service_arn}, got {envelope}"
        );
        assert_eq!(
            envelope["detail"]["eventType"],
            json!(ERROR),
            "case {case:?}: expected the severity of a failure, got {envelope}"
        );
        let reason = envelope["detail"]["reason"].as_str().unwrap_or_default();
        assert!(
            reason.contains("ROLLBACK"),
            "case {case:?}: expected the reason to name the action taken at the hook, got \
             {reason:?}"
        );
        assert_eq!(
            envelope["detail"]["hookId"],
            json!(&waiting[0]),
            "case {case:?}: expected the event to name the hook acted on, got {envelope}"
        );
        assert_eq!(
            envelope["detail"]["hookType"],
            json!(PAUSE),
            "case {case:?}: expected the kind of hook that moved, got {envelope}"
        );
        assert_eq!(
            envelope["detail"]["serviceDeploymentArn"],
            json!(&rolled_back),
            "case {case:?}: expected the rollout the hook belongs to, got {envelope}"
        );
        assert_eq!(
            envelope["detail"]["clusterArn"],
            json!(cluster_arn(row.cluster)),
            "case {case:?}: expected the cluster the service runs in, got {envelope}"
        );
        assert!(
            envelope["detail"]["updatedAt"]
                .as_str()
                .is_some_and(|at| !at.is_empty()),
            "case {case:?}: expected the instant the rollout moved at, got {envelope}"
        );

        // And the rollback itself: the rollout ends as rolled back, the service runs the
        // revision the rollout before it released, and the rolled-back rollout waits at no
        // hook of the stage it stood at.
        let ended = poll_deployment(
            &router,
            &rolled_back,
            &format!("the rollout to reach {ROLLBACK_SUCCESSFUL}"),
            case,
            |deployment| deployment["status"] == json!(ROLLBACK_SUCCESSFUL),
        )
        .await;
        assert!(
            waiting_hook_ids(&ended, case).is_empty(),
            "case {case:?}: expected a rolled-back rollout to wait at no hook, got {ended}"
        );
        for hook in list(&ended, "lifecycleHookDetails", case) {
            assert_ne!(
                hook["status"],
                json!(AWAITING_ACTION),
                "case {case:?}: expected no hook of the undone rollout to keep waiting, got \
                 {hook}"
            );
        }
        let stored = describe_service(&router, row.cluster, row.service, case).await;
        assert_eq!(
            stored["taskDefinition"],
            json!(first),
            "case {case:?}: expected the service back on the revision the first rollout \
             released, got {stored}"
        );
        // Read back through the rollout itself too: the revision the rollback names is the
        // one the service is running again.
        let described = describe_deployment(&router, &rolled_back, case).await;
        assert!(
            !described["rollback"]["serviceRevisionArn"].is_null(),
            "case {case:?}: expected the rollback to name the revision it put back, got \
             {described}"
        );
    }
}
