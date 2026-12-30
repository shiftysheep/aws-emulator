// SPDX-License-Identifier: CC0-1.0

//! WHERE a CodeCommit repository state-change event is admitted: the WIRING a consumer of
//! those events writes — the rule pattern it matches them with and the grant its target queue
//! carries — through the WHOLE mounted service set, the one `core/router/src/lib.rs`
//! assembles for the binary.
//!
//! The RULE under test: **an accepted CodeCommit write that leaves a branch reference
//! pointing somewhere new publishes one event onto the account's default EventBridge bus,
//! which reaches a rule's Amazon SQS target exactly when that consumer's own two documents
//! admit it — the rule's `EventPattern`, which matches the event however many sources it
//! lists beside this service's own, and the QUEUE's resource policy, which decides the send
//! EventBridge makes as its own service principal and is evaluated with the INVOKING RULE as
//! the request's `aws:SourceArn` and that rule's account as its `aws:SourceAccount`. So a
//! grant whose condition COVERS the rule making the delivery admits that rule's events —
//! wherever the wildcards of an ARN pattern sit, its partition included, since each of an
//! ARN's six components is matched on its own — and a grant scoped to any other rule or
//! account admits none of them.**
//!
//! Source for the rule: CodeCommit's EventBridge events are documented behaviour that no
//! Smithy model expresses, and the two condition keys are the ones a cross-service invocation
//! publishes — which is why a queue written against AWS's confused-deputy guidance carries
//! exactly this conditioned grant, and why an SQS target (one EventBridge reaches through a
//! resource policy rather than through a role) is the target whose own document decides it.
//! Every value asserted here is one this run's own calls reported: the rule's ARN from
//! `PutRule`, the queue's from `GetQueueAttributes`, the repository's from `CreateRepository`
//! and the commit id from `PutFile`'s own answer.
//!
//! Why the withheld rows need no wait: every case gives the rule TWO targets — the queue
//! whose policy is under test and a control queue granting the send unconditionally — and one
//! publication's deliveries to all of its queue targets are made before it is answered. The
//! control queue holding the envelope is therefore what says the scoped queue's delivery has
//! already been decided, so its emptiness is a WITHHELD send rather than a slow one. Nothing
//! here waits for a span or reads the clock.
//!
//! The sibling suites own the other faces of the same chain over tables of their own:
//! [`crate::codecommit_reference_write_publishes_a_repository_state_change`] owns WHICH
//! envelope each write face publishes,
//! [`crate::codecommit_stale_parent_commit_leaves_the_queue_as_it_was`] the sequence a
//! consumer observes around a write refused for a stale parent, and
//! [`crate::codecommit_repository_state_change_on_a_started_emulator`] the same chain over the
//! binary a client starts. Each of them wires its queue with an UNSCOPED grant and its rule
//! with this service's source alone, so what only this suite reaches is the two documents
//! themselves.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::router;
// The wire every CodeCommit event suite of this directory shares
// ([`crate::codecommit_event_wire`]): one definition of the signed call, of each service it
// addresses, and of the two queue reads.
use crate::codecommit_event_wire::{codecommit, drain_waiting, events, sqs};

const EVENT_SOURCE: &str = "aws.codecommit";
const REPOSITORY_STATE_CHANGE: &str = "CodeCommit Repository State Change";
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const BRANCH: &str = "main";
const SEED_FILE: &str = "seed.txt";

/// A source of a consumer's own, which it lists on the rule beside this service's so one rule
/// carries both the service's events and the consumer's own probe.
const PROBE_SOURCE: &str = "com.example.review-gates";

/// An account that is not this emulator's, which a grant scoped to it admits nothing of.
const ANOTHER_ACCOUNT: &str = "210987654321";

/// How many times a leg looks again for an envelope, and the long poll each of those looks
/// makes. Driven off what has ARRIVED rather than off a fixed sleep, so a slow machine delays
/// a leg instead of breaking it and a fast one spends none of the window.
const POLLS: usize = 30;
const WAIT_TIME_SECONDS: u32 = 1;

/// A queue of this run: the url a client polls and the ARN its own policy is written over.
struct Queue {
    url: String,
    arn: String,
}

/// Create the queue `name` and read the ARN `GetQueueAttributes` reports for it.
async fn given_queue(router: &MultiServiceRouter, case: &str, name: &str) -> Queue {
    let created = sqs(router, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    Queue { url, arn }
}

/// Put `policy` on the queue at `url`.
async fn given_policy(router: &MultiServiceRouter, case: &str, url: &str, policy: &Value) {
    sqs(
        router,
        case,
        "SetQueueAttributes",
        &json!({ "QueueUrl": url, "Attributes": { "Policy": policy.to_string() } }),
    )
    .await;
}

/// The grant a queue taking EventBridge deliveries carries, with `condition` as written — and
/// with no `Condition` member at all when it is `None`, which is the unscoped grant.
fn grant(queue_arn: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Principal": { "Service": EVENTS_PRINCIPAL },
        "Action": "sqs:SendMessage",
        "Resource": queue_arn,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] })
}

/// Look again at the queue at `url` until an envelope has arrived, or [`POLLS`] looks have
/// passed. The wait is on the ENVELOPE, not on a span.
async fn delivered(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let mut arrived: Vec<Value> = Vec::new();
    for _ in 0..POLLS {
        if !arrived.is_empty() {
            break;
        }
        arrived.extend(drain_waiting(router, case, url, WAIT_TIME_SECONDS).await);
    }
    arrived
}

/// A repository of this run and the ARN `CreateRepository` reported for it.
async fn given_repository(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = codecommit(
        router,
        case,
        "CreateRepository",
        &json!({ "repositoryName": name }),
    )
    .await;
    created["repositoryMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no repositoryMetadata.Arn in {created}"))
        .to_string()
}

/// Create the rule `name` on the default bus with `pattern`, answering the ARN `PutRule`
/// reported for it.
async fn given_rule(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    pattern: &Value,
) -> String {
    let rule = events(
        router,
        case,
        "PutRule",
        &json!({ "Name": name, "State": "ENABLED", "EventPattern": pattern.to_string() }),
    )
    .await;
    rule["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RuleArn in {rule}"))
        .to_string()
}

/// Give the rule `name` the queue targets `targets` names, which must all be accepted.
async fn given_targets(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    targets: &[(&str, &str)],
) {
    let entries: Vec<Value> = targets
        .iter()
        .map(|(id, arn)| json!({ "Id": id, "Arn": arn }))
        .collect();
    let answered = events(
        router,
        case,
        "PutTargets",
        &json!({ "Rule": name, "Targets": entries }),
    )
    .await;
    assert_eq!(
        answered["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutTargets reported a failed entry: {answered}"
    );
}

/// The accepted `PutFile` that creates `BRANCH` in `repository`, answering the commit id its
/// own answer reported.
async fn given_commit(router: &MultiServiceRouter, case: &str, repository: &str) -> String {
    let written = codecommit(
        router,
        case,
        "PutFile",
        &json!({
            "repositoryName": repository,
            "branchName": BRANCH,
            "filePath": SEED_FILE,
            "fileContent": ::aws_smithy_types::base64::encode(b"seed\n"),
            "commitMessage": "seed",
        }),
    )
    .await;
    written["commitId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no commitId in {written}"))
        .to_string()
}

/// The account segment of `arn`, which is the value `aws:SourceAccount` carries for a delivery
/// the rule that ARN names makes.
fn account_of(arn: &str) -> String {
    arn.split(':').nth(4).unwrap_or_default().to_string()
}

/// The segment of `arn` at `position`, counted as an ARN's six colon-delimited components are.
fn segment_of(arn: &str, position: usize) -> String {
    arn.split(':').nth(position).unwrap_or_default().to_string()
}

/// `arn:*:<service>:<region>:<account>:rule/*` — EVERY rule of `account` in the Region the rule
/// `rule_arn` names, in every partition.
///
/// The shape a consumer writing AWS's confused-deputy guidance by hand carries: its wildcards sit
/// in the PARTITION and in the resource rather than in the resource alone, which an ARN condition
/// admits wherever they sit — "each of the six colon-delimited components of the ARN is checked
/// separately and each can include a multi-character match wildcard (*)". Everything but the
/// wildcards is read off the rule's own ARN, so no spelling here is written by hand.
fn every_rule_of(rule_arn: &str, account: &str) -> String {
    let service = segment_of(rule_arn, 2);
    let region = segment_of(rule_arn, 3);
    format!("arn:*:{service}:{region}:{account}:rule/*")
}

/// One row: the grant shape the queue's policy carries, and whether it admits the delivery.
struct Case {
    /// What the row is called in every assertion of it.
    name: &'static str,
    /// The `Condition` the grant carries, built from the invoking rule's ARN and its account.
    condition: fn(&str, &str) -> Option<Value>,
    /// Whether the delivery that rule makes must reach that queue.
    admitted: bool,
}

/// RULE: the target queue's own policy decides the delivery, read with the invoking rule as
/// `aws:SourceArn` and that rule's account as `aws:SourceAccount`, so a grant scoped to the
/// rule making the delivery admits it and one scoped elsewhere admits nothing.
#[tokio::test]
async fn a_scoped_queue_policy_admits_the_deliveries_of_the_rule_it_names() {
    // The rows differ along the SHAPE of the grant's condition: none at all, each of the two
    // keys a target invocation publishes under the operator a client writes it with, both keys
    // at once, the pattern whose wildcards cover the PARTITION as well as the rule name, and
    // the same keys naming a rule and an account that are not the ones delivering.
    let cases = [
        Case {
            name: "an unscoped grant",
            condition: |_, _| None,
            admitted: true,
        },
        Case {
            name: "ArnEquals on the invoking rule",
            condition: |rule_arn, _| Some(json!({ "ArnEquals": { "aws:SourceArn": rule_arn } })),
            admitted: true,
        },
        Case {
            name: "ArnLike on a wildcard covering the invoking rule",
            condition: |rule_arn, _| {
                let covering = rule_arn
                    .rsplit_once('/')
                    .map_or_else(|| rule_arn.to_string(), |(stem, _)| format!("{stem}/*"));
                Some(json!({ "ArnLike": { "aws:SourceArn": covering } }))
            },
            admitted: true,
        },
        Case {
            name: "StringEquals on the invoking rule's account",
            condition: |_, account| {
                Some(json!({ "StringEquals": { "aws:SourceAccount": account } }))
            },
            admitted: true,
        },
        Case {
            name: "both published keys at once",
            condition: |rule_arn, account| {
                Some(json!({
                    "ArnEquals": { "aws:SourceArn": rule_arn },
                    "StringEquals": { "aws:SourceAccount": account },
                }))
            },
            admitted: true,
        },
        Case {
            name: "ArnLike on a partition wildcard over every rule of the invoking account",
            condition: |rule_arn, account| {
                Some(json!({ "ArnLike": { "aws:SourceArn": every_rule_of(rule_arn, account) } }))
            },
            admitted: true,
        },
        Case {
            name: "ArnLike on a partition wildcard over every rule of another account",
            condition: |rule_arn, _| {
                Some(json!({
                    "ArnLike": { "aws:SourceArn": every_rule_of(rule_arn, ANOTHER_ACCOUNT) },
                }))
            },
            admitted: false,
        },
        Case {
            name: "ArnEquals on another rule",
            condition: |rule_arn, _| {
                Some(json!({ "ArnEquals": { "aws:SourceArn": format!("{rule_arn}-elsewhere") } }))
            },
            admitted: false,
        },
        Case {
            name: "StringEquals on another account",
            condition: |_, _| {
                Some(json!({ "StringEquals": { "aws:SourceAccount": ANOTHER_ACCOUNT } }))
            },
            admitted: false,
        },
    ];

    let router = router();
    for (index, case) in cases.iter().enumerate() {
        let name = case.name;
        let stem = format!("scoped-queue-policy-{index}");
        let repository_arn = given_repository(&router, name, &stem).await;

        // The queue whose policy is under test, and the control queue that grants the send
        // unconditionally: the control is what says this publication's delivery pass has run.
        let scoped = given_queue(&router, name, &format!("{stem}-scoped")).await;
        let control = given_queue(&router, name, &format!("{stem}-control")).await;
        given_policy(&router, name, &control.url, &grant(&control.arn, None)).await;

        let rule_arn = given_rule(
            &router,
            name,
            &stem,
            &json!({
                "source": [EVENT_SOURCE],
                "detail-type": [REPOSITORY_STATE_CHANGE],
                "resources": [&repository_arn],
            }),
        )
        .await;
        let account = account_of(&rule_arn);
        assert!(
            !account.is_empty(),
            "case {name:?}: the rule ARN must name the account it belongs to, got {rule_arn:?}"
        );

        given_policy(
            &router,
            name,
            &scoped.url,
            &grant(&scoped.arn, (case.condition)(&rule_arn, &account)),
        )
        .await;
        given_targets(
            &router,
            name,
            &stem,
            &[("scoped", &scoped.arn), ("control", &control.arn)],
        )
        .await;

        let commit_id = given_commit(&router, name, &stem).await;

        let control_arrived = delivered(&router, name, &control.url).await;
        assert_eq!(
            control_arrived.len(),
            1,
            "case {name:?}: the control queue must receive the one envelope, got \
             {control_arrived:?}"
        );
        assert_eq!(
            control_arrived[0]["detail"]["commitId"].as_str(),
            Some(commit_id.as_str()),
            "case {name:?}: the control envelope must carry the commit the write reported, got {}",
            control_arrived[0]
        );

        let scoped_arrived = drain_waiting(&router, name, &scoped.url, 0).await;
        if case.admitted {
            assert_eq!(
                scoped_arrived.len(),
                1,
                "case {name:?}: the grant admits this rule's delivery, so the scoped queue must \
                 hold the envelope, got {scoped_arrived:?}"
            );
            assert_eq!(
                scoped_arrived[0]["detail"]["commitId"].as_str(),
                Some(commit_id.as_str()),
                "case {name:?}: the scoped envelope must carry the commit the write reported, \
                 got {}",
                scoped_arrived[0]
            );
            assert_eq!(
                scoped_arrived[0]["resources"],
                json!([repository_arn]),
                "case {name:?}: resources must name the repository the write was on, got {}",
                scoped_arrived[0]
            );
        } else {
            assert!(
                scoped_arrived.is_empty(),
                "case {name:?}: the grant names another rule or account, so no delivery may \
                 reach the scoped queue, got {scoped_arrived:?}"
            );
        }
    }
}

/// RULE: a rule's pattern matches the event when its `source` list NAMES this service's
/// source, whatever else it lists — so one rule carrying a consumer's own probe source beside
/// `aws.codecommit` is delivered both the probe the consumer publishes and the event the
/// service publishes.
#[tokio::test]
async fn a_rule_listing_a_consumers_own_source_beside_this_service_is_delivered_both() {
    let router = router();
    let case = "a rule carrying a probe source beside this service's";
    let stem = "probe-source-beside-the-service";

    let repository_arn = given_repository(&router, case, stem).await;
    let queue = given_queue(&router, case, stem).await;
    given_policy(&router, case, &queue.url, &grant(&queue.arn, None)).await;
    given_rule(
        &router,
        case,
        stem,
        &json!({
            "source": [EVENT_SOURCE, PROBE_SOURCE],
            "detail-type": [REPOSITORY_STATE_CHANGE],
            "resources": [&repository_arn],
        }),
    )
    .await;
    given_targets(&router, case, stem, &[("queue", &queue.arn)]).await;

    // The consumer's own probe on that rule, published under the source it listed.
    let published = events(
        &router,
        case,
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": PROBE_SOURCE,
                "DetailType": REPOSITORY_STATE_CHANGE,
                "Resources": [&repository_arn],
                "Detail": json!({ "probe": stem }).to_string(),
            }],
        }),
    )
    .await;
    assert_eq!(
        published["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutEvents reported a failed entry: {published}"
    );
    let probe = delivered(&router, case, &queue.url).await;
    assert_eq!(
        probe.len(),
        1,
        "case {case:?}: the probe must reach the rule's queue, got {probe:?}"
    );
    assert_eq!(
        probe[0]["source"].as_str(),
        Some(PROBE_SOURCE),
        "case {case:?}: the probe's source, got {}",
        probe[0]
    );
    assert_eq!(
        probe[0]["detail"]["probe"].as_str(),
        Some(stem),
        "case {case:?}: the probe's detail must be the document it was published with, got {}",
        probe[0]
    );

    // And this service's own publication on the same rule.
    let commit_id = given_commit(&router, case, stem).await;
    let service = delivered(&router, case, &queue.url).await;
    assert_eq!(
        service.len(),
        1,
        "case {case:?}: the write's own envelope must reach the same rule's queue, got {service:?}"
    );
    assert_eq!(
        service[0]["source"].as_str(),
        Some(EVENT_SOURCE),
        "case {case:?}: the write's envelope source, got {}",
        service[0]
    );
    assert_eq!(
        service[0]["detail"]["commitId"].as_str(),
        Some(commit_id.as_str()),
        "case {case:?}: the envelope must carry the commit the write reported, got {}",
        service[0]
    );
}
