// SPDX-License-Identifier: CC0-1.0

//! The whole deployment state machine, observed by a client that calls Amazon SQS and NOTHING
//! else.
//!
//! The RULE under test: **every state a service deployment moves into
//! (`Deployment$rolloutState`: "When a service deployment is started, it begins in an
//! `IN_PROGRESS` state. When the service reaches a steady state, the deployment transitions to
//! a `COMPLETED` state. If the service fails to reach a steady state and circuit breaker is
//! turned on, the deployment transitions to a `FAILED` state") is published onto the account's
//! default EventBridge bus as `source` `aws.ecs` / `detail-type`
//! `ECS Deployment State Change`, whose `detail` names the transition in `eventName`, its
//! severity in `eventType` (`INFO` for progress, `ERROR` for the failure) and the rollout that
//! moved in `deploymentId`, and whose `resources` names the service the rollout belongs to —
//! and every one of those transitions is owed by the CLOCK, so the sequence reaches a rule's
//! queue with NO Amazon ECS call after the create and the update that started those rollouts.**
//!
//! Sources: the Amazon ECS Developer Guide's service deployment state change events for the
//! `eventName`/`eventType` pairs; `smithy_query(query="shape",
//! shape="com.amazonaws.ecs#DeploymentRolloutState")` -> COMPLETED, FAILED, IN_PROGRESS;
//! `DeploymentCircuitBreaker$enable` ("determines whether to use the deployment circuit
//! breaker logic for the service") and `$rollback` ("if rollback is on, when a service
//! deployment fails, the service is rolled back to the last deployment that completed
//! successfully"); `PutTargets` ("for Lambda functions, Amazon SNS topics and Amazon SQS
//! queues, EventBridge relies on resource-based policies") for the grant the queue target
//! needs.
//!
//! What this adds to the suites beside it:
//! [`crate::service_events_on_rules_scoped_before_the_service`] drives the same two rollouts
//! but polls `DescribeServices` between its drains, so Amazon ECS itself is called over and
//! over while the rollouts settle, and [`crate::owed_service_event_deliveries`] reads the queue
//! alone but arms no circuit breaker on its services. Here the breaker is armed AND the only
//! requests made while a rollout is settling are Amazon SQS receives: the replacement launches
//! the breaker counts, the failure it then records and the publication of that failure are all
//! materialised by the hand-over those reads perform. The rows span the breaker's own
//! `rollback`, which decides where the SERVICE goes after the failure and not whether the
//! failure is announced.
//!
//! Every wait is on a CONDITION, looked for again until it holds; nothing asserts on how long
//! anything took.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{ec2, ec2_element, ok, SIGNED_REGION};
use crate::service_events_on_rules_scoped_before_the_service::{
    emulator, predicted_service_arn, public_placement, register,
};
use crate::task_state_change_events::{drain, given_queue, given_rule, grant_delivery};

/// What the envelopes say about themselves, spelled out here rather than imported from the
/// crate under test, so a wrong constant in the implementation cannot make this suite pass.
/// Shared with the suite that reads the same queue with a SHORT poll
/// ([`crate::deployment_events_reach_a_long_polling_consumer`]), so the two cannot disagree
/// about what they are asserting.
pub(crate) const EVENT_SOURCE: &str = "aws.ecs";
pub(crate) const DEPLOYMENT_STATE_CHANGE: &str = "ECS Deployment State Change";
pub(crate) const IN_PROGRESS_EVENT: &str = "SERVICE_DEPLOYMENT_IN_PROGRESS";
pub(crate) const COMPLETED_EVENT: &str = "SERVICE_DEPLOYMENT_COMPLETED";
pub(crate) const FAILED_EVENT: &str = "SERVICE_DEPLOYMENT_FAILED";
pub(crate) const INFO: &str = "INFO";
pub(crate) const ERROR: &str = "ERROR";

/// A reference the public gallery this emulator serves publishes a release of, and one into the
/// same repository naming a tag it publishes none under — so the revision the update releases
/// is one whose launches Amazon ECS can never make.
pub(crate) const RELEASED_IMAGE: &str = "busybox:latest";
pub(crate) const UNRELEASED_IMAGE: &str = "busybox:no-such-release";

/// How often a poll looks again, and how long it keeps looking: generous, since every wait is
/// on a CONDITION and stops the instant it holds.
const LOOK_INTERVAL: Duration = Duration::from_millis(50);
const LOOK_BUDGET: Duration = Duration::from_secs(90);

/// One row: whether the breaker that fails the rollout was configured to roll the service back,
/// and the names the row's own cluster, service, rule and network carry.
struct Row {
    case: &'static str,
    rollback: bool,
    cluster: &'static str,
    service: &'static str,
    rule: &'static str,
    block: &'static str,
    group: &'static str,
}

/// The rows this suite spans: the breaker's `rollback`, armed and not.
const ROWS: [Row; 2] = [
    Row {
        case: "a rollout the breaker fails with the rollback armed",
        rollback: true,
        cluster: "queuewatchrollback",
        service: "queuewatchrollbacksvc",
        rule: "ecs-queue-watch-rollback",
        block: "10.80.0.0",
        group: "ecs-queue-watch-rollback",
    },
    Row {
        case: "a rollout the breaker fails where it stands",
        rollback: false,
        cluster: "queuewatchstopped",
        service: "queuewatchstoppedsvc",
        rule: "ecs-queue-watch-stopped",
        block: "10.81.0.0",
        group: "ecs-queue-watch-stopped",
    },
];

/// One FARGATE service of desired count 1 on `task_definition`, watched by the deployment
/// circuit breaker; answers the `serviceArn` it reports.
async fn create_service(
    router: &MultiServiceRouter,
    row: &Row,
    task_definition: &str,
    subnet: &str,
    group: &str,
) -> String {
    let body = ok(
        router,
        "CreateService",
        json!({
            "cluster": row.cluster,
            "serviceName": row.service,
            "taskDefinition": task_definition,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "deploymentConfiguration": {
                "deploymentCircuitBreaker": { "enable": true, "rollback": row.rollback },
                "minimumHealthyPercent": 100,
                "maximumPercent": 200,
            },
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [subnet],
                    "securityGroups": [group],
                    "assignPublicIp": "ENABLED",
                }
            },
        }),
        row.case,
    )
    .await;
    body["service"]["serviceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: no serviceArn in {body}", row.case))
        .to_string()
}

/// The envelopes of `held` whose `detail.eventName` is `event_name`.
pub(crate) fn named<'held>(held: &'held [Value], event_name: &str) -> Vec<&'held Value> {
    held.iter()
        .filter(|envelope| envelope["detail"]["eventName"] == json!(event_name))
        .collect()
}

/// The `detail.deploymentId` an envelope names.
pub(crate) fn deployment_id(case: &str, envelope: &Value) -> String {
    envelope["detail"]["deploymentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no detail.deploymentId in {envelope}"))
        .to_string()
}

/// Poll the queue at `url` — and ONLY the queue, so not one Amazon ECS request is made while a
/// rollout settles — until `held` holds of everything delivered, and answer all of it.
///
/// `pub(crate)` because every suite that watches this service's events through a queue waits
/// the same way, and one copy of the wait keeps them waiting on a CONDITION alike.
pub(crate) async fn collect_until(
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

/// Assert the envelope's own identity: the source and detail type it was published under, the
/// one resource it is about, and the severity its transition carries.
pub(crate) fn assert_envelope(case: &str, envelope: &Value, service_arn: &str, event_type: &str) {
    assert_eq!(
        envelope["source"],
        json!(EVENT_SOURCE),
        "case {case:?}: expected source {EVENT_SOURCE}, got {envelope}"
    );
    assert_eq!(
        envelope["detail-type"],
        json!(DEPLOYMENT_STATE_CHANGE),
        "case {case:?}: expected detail-type {DEPLOYMENT_STATE_CHANGE}, got {envelope}"
    );
    assert_eq!(
        envelope["resources"],
        json!([service_arn]),
        "case {case:?}: expected resources to name only {service_arn}, got {envelope}"
    );
    assert_eq!(
        envelope["detail"]["eventType"],
        json!(event_type),
        "case {case:?}: expected eventType {event_type}, got {envelope}"
    );
}

/// RULE (the same one, over the network an account already has): a rollout placed in a subnet
/// the account did not have to build — a DEFAULT subnet of the Region's default VPC, which "we
/// create ... an internet gateway and connect it to your default VPC" and "a main route table
/// for your default VPC with a route that sends all traffic destined for the internet to the
/// internet gateway" (Amazon VPC User Guide, "Default VPCs") make a PUBLIC subnet — reaches its
/// steady state and completes, so a client that places a service the way the console's defaults
/// do observes the completion rather than a rollout that never converges.
#[tokio::test]
async fn a_rollout_in_a_default_subnet_completes_for_a_queue_watcher() {
    let case = "a service placed in the account's own default subnet";
    let cluster = "defaultsubnetdeploy";
    let service = "defaultsubnetdeploysvc";
    let rule = "ecs-default-subnet-deploy";
    let router = emulator();

    let (url, queue_arn) = given_queue(&router, case, rule).await;
    let predicted = predicted_service_arn(cluster, service);
    given_rule(
        &router,
        case,
        rule,
        json!({
            "source": [EVENT_SOURCE],
            "detail-type": [DEPLOYMENT_STATE_CHANGE],
            "resources": [&predicted],
        }),
        &queue_arn,
    )
    .await;
    grant_delivery(&router, case, &url, &queue_arn).await;

    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": cluster }),
        case,
    )
    .await;
    // The network is the one the account HOLDS: nothing here creates a VPC, a subnet, a
    // gateway, a route or an association — the default subnet of this Region's own zone is
    // read through Amazon EC2's own API and placed into.
    let subnets = ec2(
        &router,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "availability-zone"),
            ("Filter.1.Value.1", &format!("{SIGNED_REGION}a")),
            ("Filter.2.Name", "default-for-az"),
            ("Filter.2.Value.1", "true"),
        ],
        case,
    )
    .await;
    let subnet = ec2_element(&subnets, "subnetId", case);
    let released = register(&router, service, RELEASED_IMAGE, case).await;

    let body = ok(
        &router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": service,
            "taskDefinition": &released,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "deploymentConfiguration": {
                "deploymentCircuitBreaker": { "enable": true, "rollback": false },
            },
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [&subnet],
                    "assignPublicIp": "ENABLED",
                }
            },
        }),
        case,
    )
    .await;
    let service_arn = body["service"]["serviceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no serviceArn in {body}"))
        .to_string();

    let delivered = collect_until(
        &router,
        case,
        &url,
        &format!("{IN_PROGRESS_EVENT} then {COMPLETED_EVENT} for a default-subnet rollout"),
        |held| !named(held, COMPLETED_EVENT).is_empty(),
    )
    .await;
    for envelope in named(&delivered, COMPLETED_EVENT) {
        assert_envelope(case, envelope, &service_arn, INFO);
    }
    // The breaker was armed, so a rollout that could not launch its tasks would have been
    // FAILED instead: a completion is what says the placement's own path served the pull.
    assert!(
        named(&delivered, FAILED_EVENT).is_empty(),
        "case {case:?}: expected no failure for a rollout in a public default subnet, got \
         {delivered:?}"
    );
}

/// RULE: the start, the completion and the circuit-breaker FAILURE of a service's rollouts all
/// reach a rule scoped to that service's ARN, written before the service exists, with the only
/// requests made while each rollout settles being reads of the rule's own queue.
#[tokio::test]
async fn every_deployment_transition_reaches_a_queue_watcher_that_calls_no_ecs() {
    for row in &ROWS {
        let case = row.case;
        let router = emulator();

        // The rule and its target queue are written BEFORE the service, against the ARN a
        // client predicts for it.
        let (url, queue_arn) = given_queue(&router, case, row.rule).await;
        let predicted = predicted_service_arn(row.cluster, row.service);
        given_rule(
            &router,
            case,
            row.rule,
            json!({
                "source": [EVENT_SOURCE],
                "detail-type": [DEPLOYMENT_STATE_CHANGE],
                "resources": [&predicted],
            }),
            &queue_arn,
        )
        .await;
        grant_delivery(&router, case, &url, &queue_arn).await;

        ok(
            &router,
            "CreateCluster",
            json!({ "clusterName": row.cluster }),
            case,
        )
        .await;
        let (subnet, group) = public_placement(&router, case, row.block, row.group).await;
        let family = row.service;
        let released = register(&router, family, RELEASED_IMAGE, case).await;
        let unreleased = register(&router, family, UNRELEASED_IMAGE, case).await;

        let service_arn = create_service(&router, row, &released, &subnet, &group).await;
        assert_eq!(
            service_arn, predicted,
            "case {case:?}: expected the minted ARN to be the one a client predicts"
        );

        // The healthy rollout, observed through the queue alone: it starts and it completes.
        let healthy = collect_until(
            &router,
            case,
            &url,
            &format!("{IN_PROGRESS_EVENT} then {COMPLETED_EVENT} on the rule's queue"),
            |held| !named(held, IN_PROGRESS_EVENT).is_empty() && !named(held, COMPLETED_EVENT).is_empty(),
        )
        .await;
        let completed = named(&healthy, COMPLETED_EVENT);
        let first_rollout = deployment_id(case, completed[0]);
        for event_name in [IN_PROGRESS_EVENT, COMPLETED_EVENT] {
            for envelope in named(&healthy, event_name) {
                assert_envelope(case, envelope, &service_arn, INFO);
            }
        }
        assert_eq!(
            deployment_id(case, named(&healthy, IN_PROGRESS_EVENT)[0]),
            first_rollout,
            "case {case:?}: expected both progress transitions to name one rollout, got {healthy:?}"
        );

        // The rollout onto the revision whose tag names no release. This UpdateService is the
        // LAST Amazon ECS call of the row: the breaker's own count, the failure it records and
        // the publication of that failure are left to the reads of the queue below.
        ok(
            &router,
            "UpdateService",
            json!({
                "cluster": row.cluster,
                "service": row.service,
                "taskDefinition": &unreleased,
            }),
            case,
        )
        .await;
        let failures = collect_until(
            &router,
            case,
            &url,
            &format!("{FAILED_EVENT} for a rollout other than {first_rollout}"),
            |held| {
                named(held, FAILED_EVENT)
                    .iter()
                    .any(|envelope| deployment_id(case, envelope) != first_rollout)
            },
        )
        .await;
        let failed = named(&failures, FAILED_EVENT);
        let envelope = failed
            .iter()
            .find(|envelope| deployment_id(case, envelope) != first_rollout)
            .unwrap_or_else(|| panic!("case {case:?}: expected a failed rollout in {failures:?}"));
        assert_envelope(case, envelope, &service_arn, ERROR);
        let failed_rollout = deployment_id(case, envelope);
        assert_ne!(
            failed_rollout, first_rollout,
            "case {case:?}: expected the failure to name the rollout the breaker killed, got \
             {envelope}"
        );
        let reason = envelope["detail"]["reason"].as_str().unwrap_or_default();
        assert!(
            reason.to_lowercase().contains("circuit breaker"),
            "case {case:?}: expected the failure's reason to name the circuit breaker, got \
             {reason:?}"
        );
    }
}
