// SPDX-License-Identifier: CC0-1.0

//! An RDS event notification subscription really DELIVERS: the notice its create sends and
//! the configuration-change event a parameter change records both reach the queue subscribed
//! to its topic, over the whole mounted service set.
//!
//! The RULE under test: **creating an event notification subscription publishes a notice onto
//! the topic it names, telling the subscriber that this service will attempt to send it event
//! notifications of the source type the subscription covers; and every change this front door
//! records an event for — a change to a parameter of a parameter group among them — is
//! published onto the topic of each ACTIVE, enabled subscription whose `SourceType` /
//! `SourceIds` / `EventCategories` admit it, carrying a JSON document naming the event's
//! source type, the source it happened to by identifier and by ARN, the published event
//! identifier and the event's message, while a subscription that is not activated is
//! published nothing until it is.** Sources: `CreateEventSubscription` ("this action requires a
//! topic Amazon Resource Name (ARN) […] you receive notice of the events"),
//! `CreateEventSubscription$Enabled` ("set to false to create the subscription but not
//! activate it") and `ModifyEventSubscription$Enabled`.
//!
//! Three services have to agree for that to hold — Amazon RDS publishes, Amazon SNS fans out,
//! Amazon SQS holds what arrived — and the publish this front door makes is an in-process call
//! addressed the way a client's own `sns`-scoped call is, so WHICH mounted model claims it is
//! only decidable with every service mounted. The crate-local suite
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/parameter_group_configuration_change_events.rs`
//! pins what the change RECORDS over a table of parameter-group levels and families; the unit
//! tests of `crate::state::event_notifications` in that crate pin which subscriptions a
//! recorded change owes. What only this suite can reach is the delivery itself.
//!
//! The legs differ along what the rule generalises over: the kind of publication (the
//! subscription notice and the recorded event), whether the subscription is activated, and
//! what happens to a subscription that is activated after the fact.

use std::time::{Duration, Instant};

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::{
    given_topic_with_subscriber, router, Grant,
};
use crate::pipes_wire::{sqs, REGION};
use crate::query_wire::{element, query};

/// The API version this front door's awsQuery wire carries.
const RDS_API_VERSION: &str = "2014-10-31";

/// The subject every publication of this front door carries, and the one a notification about
/// a GRAPH-engine resource carries instead — spelled out here rather than imported, so a wrong
/// constant in the implementation cannot make this suite pass.
const RDS_SUBJECT: &str = "RDS Notification Message";
const NEPTUNE_SUBJECT: &str = "AWS Neptune Notification Message";

/// The published identifier of the configuration-change event a parameter change records,
/// which the notification's `Event ID` is anchored at.
const EVENT_ID_ANCHOR: &str = "#RDS-EVENT-0037";

/// The event source type a parameter group's changes are published under.
const SOURCE_TYPE: &str = "db-parameter-group";

/// The parameter group every leg changes a parameter of, and the family it belongs to: a
/// release line of the GRAPH engine, so the notification speaks in that engine's voice.
const GROUP: &str = "emu-notified-cpg";
const FAMILY: &str = "neptune1.4";
const PARAMETER: &str = "neptune_query_timeout";

/// How long a leg keeps looking at a queue for a publication before calling it undelivered,
/// and how long one look waits. Generous: the wait is on the CONDITION, so a slow host delays
/// a leg instead of breaking it, and nothing is asserted about how fast the host got there.
const DELIVERY_WAIT: Duration = Duration::from_secs(90);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// One Amazon RDS awsQuery call that must be served, answered with its XML body.
async fn rds(router: &MultiServiceRouter, case: &str, action: &str, members: &[(&str, &str)]) -> String {
    let (status, body) = query(router, "rds", REGION, RDS_API_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from RDS {action}, got {status} with {body}"
    );
    body
}

/// Take every ENVELOPE waiting on the queue at `url` — its `Subject` and the `Message` it
/// carries, as the publisher enveloped it — deleting what it reads so a later leg reads only
/// what arrived since.
///
/// The envelope is kept whole rather than parsed as a document, because one of the two
/// publications under test is a SENTENCE and the other a JSON document, and the subject is
/// what tells them apart.
async fn envelopes(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<(String, String)> {
    let (status, answer) = sqs(
        router,
        "ReceiveMessage",
        &serde_json::json!({"QueueUrl": url, "MaxNumberOfMessages": 10, "WaitTimeSeconds": 1}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from SQS ReceiveMessage, got {status} with {answer}"
    );
    let messages = answer["Messages"].as_array().cloned().unwrap_or_default();
    let mut held = Vec::with_capacity(messages.len());
    for message in &messages {
        let body = message["Body"].as_str().unwrap_or_default();
        let envelope: Value = serde_json::from_str(body).unwrap_or_else(|error| {
            panic!("case {case:?}: the body is not an SNS envelope ({error}): {body}")
        });
        held.push((
            envelope["Subject"].as_str().unwrap_or_default().to_string(),
            envelope["Message"].as_str().unwrap_or_default().to_string(),
        ));
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                router,
                "DeleteMessage",
                &serde_json::json!({"QueueUrl": url, "ReceiptHandle": handle}),
            )
            .await;
        }
    }
    held
}

/// Keep looking at the queue at `url` until an envelope whose subject is `subject` has
/// arrived, or the deadline passes; answers everything that arrived meanwhile.
async fn await_subject(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    subject: &str,
) -> Vec<(String, String)> {
    let started = Instant::now();
    let mut arrived: Vec<(String, String)> = Vec::new();
    while started.elapsed() < DELIVERY_WAIT {
        arrived.extend(envelopes(router, case, url).await);
        if arrived.iter().any(|(held, _)| held == subject) {
            return arrived;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    arrived
}

/// The messages of `arrived` whose subject is `subject`.
fn under_subject<'a>(arrived: &'a [(String, String)], subject: &str) -> Vec<&'a str> {
    arrived
        .iter()
        .filter(|(held, _)| held == subject)
        .map(|(_, message)| message.as_str())
        .collect()
}

/// Ask for `value` on this suite's parameter, which is the change that records the event.
async fn change_the_parameter(router: &MultiServiceRouter, case: &str, value: &str) {
    rds(
        router,
        case,
        "ModifyDBClusterParameterGroup",
        &[
            ("DBClusterParameterGroupName", GROUP),
            ("Parameters.Parameter.1.ParameterName", PARAMETER),
            ("Parameters.Parameter.1.ParameterValue", value),
            ("Parameters.Parameter.1.ApplyMethod", "pending-reboot"),
        ],
    )
    .await;
}

/// RULE: a subscription's create tells its topic so, every recorded change reaches the topic
/// of each enabled subscription scoped to it, and a subscription created but not activated
/// receives nothing until it is activated.
#[tokio::test(flavor = "current_thread")]
async fn an_event_subscription_notifies_the_queue_subscribed_to_its_topic() {
    let router = router();

    // Two topic/queue pairs: one an ENABLED subscription publishes to, one a subscription
    // that is created but not activated names.
    let case = "an enabled subscription beside one that is not activated";
    let (enabled_topic, enabled_queue) =
        given_topic_with_subscriber(&router, case, REGION, "emu-notified-enabled", Grant::Unscoped)
            .await;
    let (withheld_topic, withheld_queue) = given_topic_with_subscriber(
        &router,
        case,
        REGION,
        "emu-notified-withheld",
        Grant::Unscoped,
    )
    .await;

    // The resource whose configuration the legs below change.
    rds(
        &router,
        case,
        "CreateDBClusterParameterGroup",
        &[
            ("DBClusterParameterGroupName", GROUP),
            ("DBParameterGroupFamily", FAMILY),
            ("Description", "the group this suite changes a parameter of"),
        ],
    )
    .await;

    // Leg 1: the create of a subscription publishes the notice onto the topic it names.
    let created = rds(
        &router,
        case,
        "CreateEventSubscription",
        &[
            ("SubscriptionName", "emu-notified-enabled"),
            ("SnsTopicArn", &enabled_topic),
            ("SourceType", SOURCE_TYPE),
            ("Enabled", "true"),
        ],
    )
    .await;
    assert_eq!(
        element(&created, "Enabled"),
        "true",
        "case {case:?}: the subscription is created activated, got {created}"
    );
    rds(
        &router,
        case,
        "CreateEventSubscription",
        &[
            ("SubscriptionName", "emu-notified-withheld"),
            ("SnsTopicArn", &withheld_topic),
            ("SourceType", SOURCE_TYPE),
            ("Enabled", "false"),
        ],
    )
    .await;

    let noticed = await_subject(&router, case, &enabled_queue, RDS_SUBJECT).await;
    let notices = under_subject(&noticed, RDS_SUBJECT);
    let expected_notice = format!(
        "This is a message to notify that RDS will attempt to send you event notifications of \
         type {SOURCE_TYPE} to the topic {enabled_topic}."
    );
    assert!(
        notices.contains(&expected_notice.as_str()),
        "case {case:?}: expected the notice {expected_notice:?} on {enabled_queue}, got \
         {noticed:?}"
    );

    // Leg 2: the recorded configuration change reaches the enabled subscription's topic, in
    // the GRAPH engine's voice, carrying the change's own values.
    change_the_parameter(&router, case, "61000").await;
    let delivered = await_subject(&router, case, &enabled_queue, NEPTUNE_SUBJECT).await;
    let documents = under_subject(&delivered, NEPTUNE_SUBJECT);
    assert!(
        !documents.is_empty(),
        "case {case:?}: expected a {NEPTUNE_SUBJECT:?} envelope on {enabled_queue}, got \
         {delivered:?}"
    );
    for document in &documents {
        let parsed: Value = serde_json::from_str(document).unwrap_or_else(|error| {
            panic!("case {case:?}: the notification is not a JSON document ({error}): {document}")
        });
        for (member, expected) in [
            ("Event Source", SOURCE_TYPE.to_string()),
            ("Source ID", GROUP.to_string()),
            (
                "Source ARN",
                format!("arn:aws:rds:{REGION}:{}:pg:{GROUP}", engine::EMULATOR_ACCOUNT_ID),
            ),
            (
                "Event Message",
                format!("Updated parameter {PARAMETER} to 61000 with apply method pending-reboot"),
            ),
        ] {
            let actual = parsed[member].as_str().unwrap_or_default();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {member:?} to be {expected:?}, got {actual:?} in \
                 {document}"
            );
        }
        let event_id = parsed["Event ID"].as_str().unwrap_or_default();
        assert!(
            event_id.ends_with(EVENT_ID_ANCHOR),
            "case {case:?}: expected the Event ID to be anchored at {EVENT_ID_ANCHOR:?}, got \
             {event_id:?} in {document}"
        );
        // The notification names WHEN the change happened, which is what a consumer reads
        // off one.
        let at = parsed["Event Time"].as_str().unwrap_or_default();
        assert!(
            !at.is_empty(),
            "case {case:?}: expected the notification to carry an Event Time, got {document}"
        );
    }

    // The same change is readable as the row `DescribeEvents` reports, so the notification
    // and the control-plane row are one record.
    let reported = rds(
        &router,
        case,
        "DescribeEvents",
        &[("SourceType", SOURCE_TYPE), ("SourceIdentifier", GROUP)],
    )
    .await;
    assert!(
        reported.contains("Updated parameter"),
        "case {case:?}: expected the change to be reported by DescribeEvents, got {reported}"
    );

    // Leg 3: the subscription that was never activated was published nothing at all — the
    // publications above prove the same wiring delivers, so what is left on this queue is
    // everything it will ever get for those changes.
    let withheld = envelopes(&router, case, &withheld_queue).await;
    assert!(
        withheld.is_empty(),
        "case {case:?}: a subscription created but not activated receives nothing, got \
         {withheld:?} on {withheld_queue}"
    );

    // Leg 4: activated after the fact, it receives the changes that follow.
    rds(
        &router,
        case,
        "ModifyEventSubscription",
        &[
            ("SubscriptionName", "emu-notified-withheld"),
            ("Enabled", "true"),
        ],
    )
    .await;
    change_the_parameter(&router, case, "62000").await;
    let after = await_subject(&router, case, &withheld_queue, NEPTUNE_SUBJECT).await;
    let activated = under_subject(&after, NEPTUNE_SUBJECT);
    assert!(
        activated.iter().any(|document| document
            .contains(&format!("Updated parameter {PARAMETER} to 62000"))),
        "case {case:?}: an activated subscription receives the changes that follow, got \
         {after:?} on {withheld_queue}"
    );
}
