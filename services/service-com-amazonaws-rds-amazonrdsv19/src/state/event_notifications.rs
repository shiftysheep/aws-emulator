// SPDX-License-Identifier: CC0-1.0

//! The NOTIFICATION each event subscription receives on the Amazon SNS topic it names.
//!
//! An event notification subscription exists to be told. `CreateEventSubscription` "creates
//! an RDS event notification subscription […] you receive notice of the events" and takes
//! "the Amazon Resource Name (ARN) of the SNS topic created for event notification", so a
//! subscription whose topic is never published to is a rule that does nothing. This module
//! is the half that does the telling, beside [`super::bus_events`], which publishes the same
//! recorded change onto the account's default event bus: both are rendered from the
//! [`super::EventRecord`] the change was written into, so what a subscriber receives, what a
//! bus consumer receives and the row `DescribeEvents` reports are ONE record.
//!
//! Two publications reach a topic:
//!
//! * the NOTICE a subscription's create sends, which tells the topic that this service will
//!   be sending it event notifications of the source type the subscription covers
//!   ([`subscription_confirmation_message`]);
//! * one notification per recorded event, for each subscription whose scope admits it
//!   ([`admits`]), carrying the JSON document [`notification_document`] renders.
//!
//! The work splits the way the bus publication does, and for the same reason: what a
//! recorded change OWES is decided under this service's store lock ([`notifications_owed`],
//! called where the record is written) and queued, and the queue is drained with nothing
//! held ([`publish_event_notifications`]) by the ONE seam every request of this front door
//! passes through. Amazon SNS is reached the way every emulated service reaches another —
//! the AWS SDK over the framework's in-process callback, through the one client construction
//! [`service_common::sns_client`] — so nothing here opens a socket, and the only thing the
//! address is built from is the Region label read out of the topic's own ARN.
//!
//! Publication is BEST EFFORT: Amazon RDS does not refuse a control-plane write because a
//! notification could not be delivered, so a refusal is traced and the operation's own
//! answer stands.

use super::*;

/// How many notifications one store holds before the oldest is dropped.
///
/// The queue is drained by the request that filled it, so in practice it holds the
/// publications of a single call. The bound is what keeps it a queue rather than a leak when
/// there is nothing to drain it, exactly as [`MAX_PENDING_BUS_EVENTS`] bounds the bus queue
/// beside it.
pub const MAX_PENDING_EVENT_NOTIFICATIONS: usize = 64;

/// The `Subject` of every notification this front door sends: the notice a subscription's
/// create sends, and the notifications of every resource whose engine is one this door's own
/// service owns.
pub const RDS_NOTIFICATION_SUBJECT: &str = "RDS Notification Message";

/// The `Subject` of a notification about a resource of the GRAPH engine.
///
/// The subject names the service that owns the resource the event is about, and the graph
/// engine's resources are Amazon Neptune's: a client filtering its subscriber on the subject
/// reads the service it asked about. Recorded behaviour: a Neptune cluster parameter group's
/// configuration-change notification carries this subject, while the notice its subscription's
/// create sends carries [`RDS_NOTIFICATION_SUBJECT`] — the notice is about the subscription,
/// which is this front door's own resource, rather than about any engine's.
pub const NEPTUNE_NOTIFICATION_SUBJECT: &str = "AWS Neptune Notification Message";

/// The published event reference of this front door's own service, which a notification's
/// `Event ID` addresses, anchored at the event identifier.
const RDS_EVENT_REFERENCE: &str = "http://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_Events.html";

/// The published event reference of the graph engine's service, the counterpart of
/// [`RDS_EVENT_REFERENCE`] for a notification carrying [`NEPTUNE_NOTIFICATION_SUBJECT`].
const NEPTUNE_EVENT_REFERENCE: &str = "http://docs.aws.amazon.com/neptune/latest/userguide/events.html";

/// How a subscription's create tells its topic that this service will be sending it event
/// notifications.
///
/// ONE sentence, whose only variable parts are the source type the subscription covers and
/// the topic ARN the request named; everything else is fixed text. A subscription that names
/// NO source type covers every one of them, which the sentence names with
/// [`EVERY_SOURCE_TYPE`].
pub fn subscription_confirmation_message(source_type: Option<&str>, topic_arn: &str) -> String {
    let covered = source_type.unwrap_or(EVERY_SOURCE_TYPE);
    format!(
        "This is a message to notify that RDS will attempt to send you event notifications of \
         type {covered} to the topic {topic_arn}."
    )
}

/// What the notice above names the coverage of a subscription that scopes itself to no
/// source type at all — "if you do not specify either the SourceType nor the SourceIdentifier,
/// you are notified of events generated from all […] sources belonging to your customer
/// account" (`CreateEventSubscription`).
pub const EVERY_SOURCE_TYPE: &str = "ALL";

/// One notification waiting to be published: the topic it goes to, the Region that topic
/// lives in, and the envelope published onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "a notification an event owes is published to the subscription's topic"]
pub struct EventNotification {
    /// The Region the publish is addressed in: the Region label read out of the topic's own
    /// ARN, so no part of a caller's request decides the authority this hop is addressed to.
    pub region: String,
    /// The topic a subscription's `SnsTopicArn` named.
    pub topic_arn: String,
    /// `Publish$Subject`.
    pub subject: String,
    /// `Publish$Message`.
    pub message: String,
}

impl EventNotification {
    /// The notification `message` owed to `topic_arn`, or `None` when the ARN names no
    /// Region to address the publish in — a value that names no topic this emulator could
    /// publish to at all.
    pub fn to_topic(topic_arn: &str, subject: &str, message: String) -> Option<Self> {
        Some(Self {
            region: topic_region(topic_arn)?.to_string(),
            topic_arn: topic_arn.to_string(),
            subject: subject.to_string(),
            message,
        })
    }

    /// Publish this notification to its topic.
    ///
    /// Call it with NO store guard held: Amazon SNS's own handler fans the message out to
    /// every subscriber of the topic, and a subscriber may call back into this service.
    /// Nothing about the outcome changes what the caller of the operation that recorded the
    /// change is told.
    pub async fn publish(self, callback: &::smithy_server_runtime::EmbeddedEmulator) {
        let client = ::service_common::sns_client::sns_client(callback, &self.region);
        let published = client
            .publish()
            .topic_arn(&self.topic_arn)
            .subject(&self.subject)
            .message(&self.message)
            .send()
            .await;
        if let Err(error) = published {
            ::tracing::warn!(
                topic = %self.topic_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "an event notification could not be published to a subscription's topic"
            );
        }
    }
}

/// The ARN vendor of the service that OWNS topics, which a subscription's `SnsTopicArn` has to
/// name for a publish to it to be addressed at all.
const SNS_ARN_VENDOR: &str = "sns";

/// The Region label the topic ARN `topic_arn` names, or `None` when it names no topic of Amazon
/// SNS at all.
///
/// A topic ARN is CALLER-SUPPLIED text that ends up in the authority of the address this hop is
/// routed on, so it is read through the ONE reading this tree has of a caller-supplied ARN's
/// Region (`service_common::arn::region_of`): it parses the ARN, holds its vendor to the service
/// that owns topics, and holds the Region field to the published Region-id grammar. Anything else
/// — text that is not an ARN, an ARN of another vendor, a Region field outside that grammar —
/// names no topic this emulator could publish to.
fn topic_region(topic_arn: &str) -> Option<&str> {
    ::service_common::arn::region_of(topic_arn, SNS_ARN_VENDOR)
}

/// Whether `subscription` is told about a recorded event of `source_type` / `source_identifier`
/// in `category`.
///
/// The four members a subscription scopes itself with, each read as its own documentation
/// defines it:
///
/// * it has to be ACTIVE and enabled — `Enabled` is "specifies whether to activate the
///   subscription. If the event notification subscription isn't activated, the subscription
///   is created but not active", and `Status` is
///   [`EVENT_SUBSCRIPTION_STATUS_ACTIVE`] only while the subscription is delivering;
/// * `SourceType` is "the type of source that is generating the events […] if this value
///   isn't specified, all events are returned";
/// * `SourceIds` is "the list of identifiers of the event sources for which events are
///   returned. If not specified, then all sources are included in the response", and an
///   identifier "isn't case-sensitive", so it is compared the way the store folds one;
/// * `EventCategories` is "a list of event categories for a particular source type […] that
///   you want to subscribe to", so a subscription naming none takes every category of its
///   source type.
pub fn admits(
    subscription: &EventSubscriptionRecord,
    source_type: &str,
    source_identifier: &str,
    category: &str,
) -> bool {
    if !subscription.enabled || subscription.status != EVENT_SUBSCRIPTION_STATUS_ACTIVE {
        return false;
    }
    if subscription
        .source_type
        .as_deref()
        .is_some_and(|scoped| scoped != source_type)
    {
        return false;
    }
    if !subscription.source_ids.is_empty()
        && !subscription
            .source_ids
            .iter()
            .any(|scoped| scoped.eq_ignore_ascii_case(source_identifier))
    {
        return false;
    }
    if !subscription.event_categories.is_empty()
        && !subscription
            .event_categories
            .iter()
            .any(|scoped| scoped == category)
    {
        return false;
    }
    true
}

/// The notifications the recorded change `record` owes in `region`, one per ADMITTING
/// subscription of that region.
///
/// A topic two subscriptions of one account name is published to once for each: each
/// subscription is told about the event it subscribed to. A subscription whose `SnsTopicArn`
/// names no Region at all is skipped rather than attempted, so the fan-out one write owes is
/// bounded by the region's event-subscription quota — each entry of which is a record a
/// caller created and a delete releases, so no single request can grow the work a recorded
/// change does.
pub fn notifications_owed(
    store: &ComAmazonawsRdsAmazonrdsv19State,
    region: &str,
    record: &EventRecord,
) -> Vec<EventNotification> {
    let voice = notification_voice(store, region, record);
    let message = notification_document(record, voice.event_reference);
    store
        .event_subscriptions_in(region)
        .into_iter()
        .filter(|subscription| {
            admits(
                subscription,
                record.source_type,
                &record.source_identifier,
                record.category,
            )
        })
        .filter_map(|subscription| {
            EventNotification::to_topic(&subscription.sns_topic_arn, voice.subject, message.clone())
        })
        .collect()
}

/// WHO a notification speaks as: the subject it carries and the event reference its
/// `Event ID` addresses. See [`NEPTUNE_NOTIFICATION_SUBJECT`] for why a resource's engine
/// decides it.
struct NotificationVoice {
    subject: &'static str,
    event_reference: &'static str,
}

/// This front door's own voice, which every resource whose engine is not the graph engine's
/// is reported in.
const RDS_VOICE: NotificationVoice = NotificationVoice {
    subject: RDS_NOTIFICATION_SUBJECT,
    event_reference: RDS_EVENT_REFERENCE,
};

/// The graph engine's voice.
const NEPTUNE_VOICE: NotificationVoice = NotificationVoice {
    subject: NEPTUNE_NOTIFICATION_SUBJECT,
    event_reference: NEPTUNE_EVENT_REFERENCE,
};

/// The voice the event `record` is reported in: the graph engine's where the resource the
/// event is about runs that engine, and this front door's own otherwise — including for a
/// resource this store no longer holds, which is the honest answer when the engine cannot be
/// read at all.
fn notification_voice(
    store: &ComAmazonawsRdsAmazonrdsv19State,
    region: &str,
    record: &EventRecord,
) -> NotificationVoice {
    if event_source_runs_the_graph_engine(store, region, record) {
        NEPTUNE_VOICE
    } else {
        RDS_VOICE
    }
}

/// Whether the resource the event `record` is about runs the GRAPH engine, read off that
/// resource's own record: its `Engine` for a DB instance, a DB cluster or a snapshot of either,
/// and the `DBParameterGroupFamily` of a parameter group — a family is a release line of one
/// engine, and the graph engine's service publishes which lines are its
/// (`service_common::neptune_engine_catalog::publishes_parameter_group_family`).
fn event_source_runs_the_graph_engine(
    store: &ComAmazonawsRdsAmazonrdsv19State,
    region: &str,
    record: &EventRecord,
) -> bool {
    let key = (region.to_string(), record.source_identifier.to_ascii_lowercase());
    match record.source_type {
        "db-instance" => store
            .db_instances
            .get(&key)
            .is_some_and(|instance| is_the_graph_engine(&instance.engine)),
        "db-cluster" => store
            .db_clusters
            .get(&key)
            .is_some_and(|cluster| is_the_graph_engine(&cluster.engine)),
        // A snapshot carries the engine of the resource it was taken from, so a snapshot of a
        // graph cluster or instance is reported in that engine's voice too.
        "db-snapshot" => store
            .db_snapshots
            .get(&key)
            .is_some_and(|snapshot| is_the_graph_engine(&snapshot.engine)),
        "db-cluster-snapshot" => store
            .db_cluster_snapshots
            .get(&key)
            .is_some_and(|snapshot| is_the_graph_engine(&snapshot.engine)),
        // One source type covers both levels of parameter group, so both maps answer for it.
        "db-parameter-group" => store
            .db_cluster_parameter_groups
            .get(&key)
            .map(|group| group.family.clone())
            .or_else(|| {
                store
                    .db_parameter_groups
                    .get(&key)
                    .map(|group| group.family.clone())
            })
            .is_some_and(|family| {
                ::service_common::neptune_engine_catalog::publishes_parameter_group_family(&family)
            }),
        _ => false,
    }
}

/// Whether `engine` names the graph engine, as its own catalog publishes that name. An
/// engine name "isn't case-sensitive" on this front door, so the comparison folds case.
fn is_the_graph_engine(engine: &str) -> bool {
    engine.eq_ignore_ascii_case(::service_common::neptune_engine_catalog::ENGINE)
}

/// The JSON document a subscriber receives for the recorded change `record`.
///
/// The model declares no shape for it — a notification is not an API response — so every
/// member is read off the stored record and the published event reference rather than copied
/// from any one notification: the source type the change happened to, the instant it was
/// recorded at, the source it happened to by identifier and by ARN, the published event
/// identifier as an address of its own reference entry, and the message the record carries.
fn notification_document(record: &EventRecord, event_reference: &str) -> String {
    ::serde_json::json!({
        "Event Source": record.source_type,
        "Event Time": event_time_text(record.date),
        "Source ID": record.source_identifier,
        "Source ARN": record.source_arn,
        "Event ID": format!("{event_reference}#{}", record.event_id),
        "Event Message": record.message,
    })
    .to_string()
}

/// The instant `at` as a notification's `Event Time` carries it: the calendar date and the time
/// of day to the millisecond, in UTC and with no zone marker.
///
/// The one form this front door writes an instant of its own in, which is why it is rendered by
/// the renderer that already states it ([`event_subscription_creation_time`], written for
/// `EventSubscription$SubscriptionCreationTime`) rather than by a second statement of the same
/// form. Named for what it renders HERE, so a reader of the document above does not take the
/// event's instant for a member of a subscription.
fn event_time_text(at: ::aws_smithy_types::DateTime) -> String {
    event_subscription_creation_time(at)
}

/// Publish every notification this service has queued and not published yet, in the order
/// the changes that owe them were recorded.
///
/// The ONE handover from a served call to Amazon SNS: the queue is taken out of the store
/// under its own lock and published with nothing held, so this is safe to await after the
/// response the caller gets has been rendered. An engine this service has no store in has
/// nothing queued and so nothing to publish.
pub async fn publish_event_notifications<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    // The guard is BOUND to this block, so it is released before the first publication is
    // awaited.
    let pending = {
        let mut store = state.lock();
        store.take_pending_event_notifications()
    };
    for notification in pending {
        notification.publish(callback).await;
    }
}

/// The `Event$SourceArn` of a change to a parameter GROUP, at either of the two levels a
/// group has.
///
/// `db-parameter-group` is the one event source type both levels publish under, and the ARN
/// a notification and a `DescribeEvents` row carry for such a change names the group under
/// that source type's own resource qualifier (`pg`) — which is how a consumer reading
/// `Source ARN` out of the envelope identifies the group the parameter changed in. It is NOT
/// the `DBClusterParameterGroupArn` a cluster-level group reports for itself, which names
/// the resource rather than the event source.
pub fn parameter_group_event_source_arn(region: &str, name: &str) -> String {
    emulator_server::emulator_arn(ARN_NAMESPACE, region, &format!("pg:{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::events::DB_PARAMETER_GROUP_UPDATED;

    /// A stored subscription with the scope a row asks for, active and enabled unless the
    /// row says otherwise.
    fn subscription(
        enabled: bool,
        source_type: Option<&str>,
        source_ids: &[&str],
        event_categories: &[&str],
    ) -> EventSubscriptionRecord {
        EventSubscriptionRecord::active(
            "emu-notified".to_string(),
            "us-east-1".to_string(),
            "arn:aws:sns:us-east-1:000000000000:emu-topic".to_string(),
            "2026-01-01 00:00:00.000".to_string(),
            source_type.map(str::to_string),
            source_ids.iter().map(|id| (*id).to_string()).collect(),
            event_categories
                .iter()
                .map(|category| (*category).to_string())
                .collect(),
            enabled,
            Vec::new(),
        )
    }

    /// RULE: a subscription is told about a recorded event exactly when it is active and
    /// enabled and its `SourceType`, `SourceIds` and `EventCategories` all admit the event.
    ///
    /// The rows span what the rule generalises over: each scoping member named and left
    /// unnamed, an identifier matching in another case, a member naming a value the event is
    /// not, and the two states that withhold every event.
    #[test]
    fn a_subscription_is_told_about_exactly_the_events_its_scope_admits() {
        // (case, the subscription, whether the event below is admitted)
        let rows: [(&str, EventSubscriptionRecord, bool); 9] = [
            (
                "a subscription scoped to nothing at all",
                subscription(true, None, &[], &[]),
                true,
            ),
            (
                "a subscription scoped to the event's own source type",
                subscription(true, Some("db-parameter-group"), &[], &[]),
                true,
            ),
            (
                "a subscription scoped to another source type",
                subscription(true, Some("db-instance"), &[], &[]),
                false,
            ),
            (
                "a subscription naming the source the event happened to",
                subscription(true, Some("db-parameter-group"), &["emu-cpg"], &[]),
                true,
            ),
            (
                "a subscription naming that source in another case",
                subscription(true, Some("db-parameter-group"), &["EMU-CPG"], &[]),
                true,
            ),
            (
                "a subscription naming another source",
                subscription(true, Some("db-parameter-group"), &["emu-other"], &[]),
                false,
            ),
            (
                "a subscription naming the event's own category",
                subscription(
                    true,
                    Some("db-parameter-group"),
                    &[],
                    &["configuration change"],
                ),
                true,
            ),
            (
                "a subscription naming another category",
                subscription(true, Some("db-parameter-group"), &[], &["failure"]),
                false,
            ),
            (
                "a subscription created but not activated",
                subscription(false, None, &[], &[]),
                false,
            ),
        ];
        for (case, record, expected) in rows {
            let actual = admits(
                &record,
                DB_PARAMETER_GROUP_UPDATED.source_type,
                "emu-cpg",
                DB_PARAMETER_GROUP_UPDATED.category,
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the event to be admitted = {expected}, got {actual}"
            );
        }
        // A subscription whose topic names no Region at all can be published to nowhere, so
        // it owes no notification even though its scope admits the event.
        let mut unaddressable = subscription(true, None, &[], &[]);
        unaddressable.sns_topic_arn = "not-an-arn".to_string();
        assert_eq!(
            EventNotification::to_topic(&unaddressable.sns_topic_arn, RDS_NOTIFICATION_SUBJECT, String::new()),
            None,
            "a topic ARN naming no Region addresses no publish"
        );
    }

    /// RULE: a recorded change queues one notification per ADMITTING subscription of its
    /// region, carrying the subject of the service that owns the resource the event is about.
    ///
    /// The rows are the two subscriptions one topic pair carries — one enabled and one not —
    /// over a cluster parameter group of the GRAPH engine's family, so both halves of the
    /// rule are observable at once: the enabled subscription is owed exactly one notification
    /// and the disabled one none, and the notification speaks in the graph engine's voice
    /// because the group's family is one that engine publishes.
    #[test]
    fn a_recorded_change_queues_one_notification_per_admitting_subscription() {
        let region = "us-east-1";
        for (case, family, expected_subject) in [
            (
                "a cluster parameter group of the graph engine's family",
                "neptune1.4",
                NEPTUNE_NOTIFICATION_SUBJECT,
            ),
            (
                "a cluster parameter group of a relational family",
                "aurora-postgresql15",
                RDS_NOTIFICATION_SUBJECT,
            ),
        ] {
            let mut store = ComAmazonawsRdsAmazonrdsv19State::default();
            store.db_cluster_parameter_groups.insert(
                (region.to_string(), "emu-cpg".to_string()),
                DbClusterParameterGroupRecord {
                    name: "emu-cpg".to_string(),
                    family: family.to_string(),
                    description: "a group this test changes a parameter of".to_string(),
                    region: region.to_string(),
                    parameters: ::std::collections::BTreeMap::new(),
                    tags: Vec::new(),
                },
            );
            let mut enabled = subscription(true, Some("db-parameter-group"), &[], &[]);
            enabled.subscription_name = "emu-enabled".to_string();
            enabled.sns_topic_arn = format!("arn:aws:sns:{region}:000000000000:emu-enabled");
            let mut withheld = subscription(false, Some("db-parameter-group"), &[], &[]);
            withheld.subscription_name = "emu-withheld".to_string();
            withheld.sns_topic_arn = format!("arn:aws:sns:{region}:000000000000:emu-withheld");
            for subscription in [enabled.clone(), withheld.clone()] {
                store.event_subscriptions.insert(
                    (region.to_string(), subscription.subscription_name.clone()),
                    subscription,
                );
            }

            store.record_event_with_message_at(
                region,
                DB_PARAMETER_GROUP_UPDATED,
                "emu-cpg",
                parameter_group_event_source_arn(region, "emu-cpg"),
                crate::state::events::parameter_updated_message(
                    "neptune_query_timeout",
                    "61000",
                    "pending-reboot",
                ),
                ::aws_smithy_types::DateTime::from_secs(1_767_225_600),
            );

            let queued = store.take_pending_event_notifications();
            let topics: Vec<&str> = queued
                .iter()
                .map(|notification| notification.topic_arn.as_str())
                .collect();
            assert_eq!(
                topics,
                vec![enabled.sns_topic_arn.as_str()],
                "case {case:?}: only the enabled subscription's topic is owed a notification, \
                 got {topics:?}"
            );
            let subjects: Vec<&str> = queued
                .iter()
                .map(|notification| notification.subject.as_str())
                .collect();
            assert_eq!(
                subjects,
                vec![expected_subject],
                "case {case:?}: expected the subject {expected_subject:?}, got {subjects:?}"
            );
            let addressed: Vec<&str> = queued
                .iter()
                .map(|notification| notification.region.as_str())
                .collect();
            assert_eq!(
                addressed,
                vec![region],
                "case {case:?}: the publish is addressed in the topic's own Region, got \
                 {addressed:?}"
            );
            // The same change is readable as the row `DescribeEvents` reports, so the
            // notification and the row are one record.
            let recorded = store.events_in(region);
            assert_eq!(
                recorded.len(),
                1,
                "case {case:?}: expected the change to be recorded once, got {recorded:?}"
            );
        }
    }

    /// RULE: the notice a subscription's create sends names the source type the subscription
    /// covers and the topic it was created for, around fixed text.
    ///
    /// The rows span what the rule generalises over: a subscription scoped to a source type,
    /// and one scoped to none, whose coverage the notice names with [`EVERY_SOURCE_TYPE`].
    #[test]
    fn the_subscription_notice_names_the_covered_source_type_and_the_topic() {
        let topic = "arn:aws:sns:eu-west-1:000000000000:emu-notice";
        let rows: [(&str, Option<&str>, &str); 3] = [
            (
                "a subscription covering one source type",
                Some("db-parameter-group"),
                "db-parameter-group",
            ),
            (
                "a subscription covering another source type",
                Some("db-cluster"),
                "db-cluster",
            ),
            (
                "a subscription covering every source type",
                None,
                EVERY_SOURCE_TYPE,
            ),
        ];
        for (case, source_type, named) in rows {
            let actual = subscription_confirmation_message(source_type, topic);
            let expected = format!(
                "This is a message to notify that RDS will attempt to send you event \
                 notifications of type {named} to the topic {topic}."
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the notification document carries the recorded change's own values, with the
    /// published event identifier as an anchor of its reference entry.
    #[test]
    fn the_notification_document_is_rendered_from_the_record() {
        let mut log = EventLog::default();
        let record = log.record_with_message_at(
            DB_PARAMETER_GROUP_UPDATED,
            "emu-cpg",
            parameter_group_event_source_arn("us-east-1", "emu-cpg"),
            crate::state::events::parameter_updated_message(
                "neptune_query_timeout",
                "61000",
                "pending-reboot",
            ),
            ::aws_smithy_types::DateTime::from_secs(1_767_225_600),
        );
        for (reference, expected_suffix) in [
            (RDS_EVENT_REFERENCE, "#RDS-EVENT-0037"),
            (NEPTUNE_EVENT_REFERENCE, "#RDS-EVENT-0037"),
        ] {
            let rendered = notification_document(&record, reference);
            let document: ::serde_json::Value =
                ::serde_json::from_str(&rendered).expect("the notification is a JSON document");
            for (member, expected) in [
                ("Event Source", "db-parameter-group"),
                ("Source ID", "emu-cpg"),
                (
                    "Source ARN",
                    "arn:aws:rds:us-east-1:000000000000:pg:emu-cpg",
                ),
                (
                    "Event Message",
                    "Updated parameter neptune_query_timeout to 61000 with apply method \
                     pending-reboot",
                ),
            ] {
                let actual = document[member].as_str().unwrap_or_default();
                assert_eq!(
                    actual, expected,
                    "case {member:?}: expected {expected:?}, got {actual:?} in {rendered}"
                );
            }
            let event_id = document["Event ID"].as_str().unwrap_or_default();
            assert!(
                event_id.ends_with(expected_suffix) && event_id.starts_with(reference),
                "the Event ID addresses {reference:?} anchored at {expected_suffix:?}, got \
                 {event_id:?}"
            );
            let at = document["Event Time"].as_str().unwrap_or_default();
            assert_eq!(
                at, "2026-01-01 00:00:00.000",
                "the Event Time names the instant the change was recorded, got {at:?}"
            );
        }
    }

    /// RULE: a notification's `Event Message` is the sentence this service publishes for the
    /// event it reports, carried verbatim — never a shortened retelling of it.
    ///
    /// The sentence is what a consumer matches on to tell one change of a source type from
    /// another, so each row spells the expected sentence out here rather than reading it off
    /// the table the renderer uses: a row whose published sentence was shortened in that
    /// table cannot make this test pass. The rows span the db-cluster changes this service
    /// records — the two ends of a cluster's life — each over an identifier and a Region of
    /// its own, since none of the three is a variable part of the sentence.
    #[test]
    fn a_notification_carries_the_published_sentence_of_its_event() {
        let rows: [(&str, LifecycleEvent, &str, &str, &str); 2] = [
            (
                "a DB cluster was created",
                crate::state::events::DB_CLUSTER_CREATED,
                "us-east-1",
                "emu-notified-cluster",
                "DB cluster created as a new cluster",
            ),
            (
                "a DB cluster was deleted",
                crate::state::events::DB_CLUSTER_DELETED,
                "eu-west-1",
                "emu-notified-other-cluster",
                "DB cluster deleted",
            ),
        ];
        for (case, event, region, identifier, expected) in rows {
            let mut log = EventLog::default();
            let record = log.record_at(
                event,
                identifier,
                emulator_server::emulator_arn(ARN_NAMESPACE, region, &format!("cluster:{identifier}")),
                ::aws_smithy_types::DateTime::from_secs(1_767_225_600),
            );
            let rendered = notification_document(&record, RDS_EVENT_REFERENCE);
            let document: ::serde_json::Value =
                ::serde_json::from_str(&rendered).expect("the notification is a JSON document");
            let actual = document["Event Message"].as_str().unwrap_or_default();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the published sentence {expected:?}, got {actual:?} \
                 in {rendered}"
            );
            // The row the control plane reports for the same change carries that one
            // sentence too: the notification and the row are one record.
            assert_eq!(
                record.to_wire().message.unwrap_or_default(),
                expected,
                "case {case:?}: the reported row carries the same sentence, got {record:?}"
            );
        }
    }
}
