// SPDX-License-Identifier: CC0-1.0

//! What a stream's `NotificationConfiguration` OWES once a fragment of that stream has been
//! PERSISTED: one Amazon SNS notification, published to the destination the configuration
//! names.
//!
//! `UpdateNotificationConfiguration` stores the structure that configures "Amazon Simple
//! Notification Service (Amazon SNS) notifications for when fragments become available in a
//! stream" (`smithy_query(query="doc", shape="NotificationConfiguration")`), whose `Status`
//! "indicates if a notification configuration is enabled or disabled" and whose
//! `DestinationConfig` carries "[t]he destination information required to deliver a
//! notification to a customer". Storing it is only half the behaviour: the configuration
//! exists so that each fragment a producer persists is ANNOUNCED on that destination, which
//! is the only signal a consumer has that a fragment became available.
//!
//! So this module is the READ seam of that configuration plus the publication it owes, held
//! here beside the record the configuration lives on:
//!
//! * [`persisted_fragment_notification`] answers what one persisted fragment owes, reading
//!   the stream's own record — a stream whose configuration is absent, `DISABLED`, or names
//!   no Amazon SNS topic owes nothing, and neither does one that retains no data, since a
//!   stream at zero retention persists no fragment to announce;
//! * [`FragmentNotification::publish`] delivers it, through the tree's ONE construction of
//!   the in-process Amazon SNS client ([`::service_common::sns_client`]), so the publish
//!   reaches a topic of THIS emulator and opens no socket. The stored destination is a
//!   PARAMETER of that in-process call and never an address: the client is addressed from
//!   the Region alone, and that Region is read off the destination under the Region grammar
//!   every model states for the field ([`topic_region`]), so no other part of a stored value
//!   reaches the address the publish is sent to.
//!
//! The fragment-ingest plane is what CALLS it: a produced fragment is persisted by Kinesis
//! Video Media's one ingest write, so that plane hands each fragment it persisted to this
//! seam rather than keeping a copy of the configuration of its own, which would answer for a
//! configuration this store no longer holds.

use std::time::{SystemTime, UNIX_EPOCH};

/// The `ConfigurationStatus` value under which a notification configuration DELIVERS, from
/// `smithy_query(query="shape", shape="ConfigurationStatus")` via
/// [`crate::ops::types::CONFIGURATION_STATUS_VALUES`]; its sibling (`DISABLED`) is a
/// configuration that is stored and delivers nothing.
pub const CONFIGURATION_STATUS_ENABLED: &str = "ENABLED";

/// What a published notification says it is ABOUT: a fragment that has been persisted, which
/// is the event a notification configuration announces ("notifications for when fragments
/// become available in a stream").
pub const PERSISTED_FRAGMENT_NOTIFICATION_TYPE: &str = "PERSISTED_FRAGMENT";

/// The vendor field a destination ARN must carry for this emulator to deliver on it: the
/// configuration delivers through Amazon SNS, so the destination is one of that service's
/// topics and nothing else names somewhere to publish.
const SNS_ARN_VENDOR: &str = "sns";

/// One fragment a producer PERSISTED, as the announcing of it needs to describe it.
///
/// Carried as one value because a fragment's number and its two instants are one fact about
/// one fragment: splitting them across an argument list is how a notification ends up naming
/// another fragment's instant.
#[derive(Debug, Clone)]
pub struct PersistedFragment {
    /// The `StreamARN` of the stream the fragment was persisted to.
    pub stream_arn: String,
    /// The fragment number the ingest minted for it.
    pub fragment_number: String,
    /// When the producer says the fragment was captured.
    pub producer_timestamp: SystemTime,
    /// When the ingest plane accepted it.
    pub server_timestamp: SystemTime,
}

/// One notification a stream owes its configured destination, rendered and ready to publish.
#[derive(Debug, Clone)]
pub struct FragmentNotification {
    /// The Region the publish is addressed to: the Region of the topic it goes to, since a
    /// publish only reaches topics of the same Region.
    region: String,
    /// The Amazon SNS topic the stream's `DestinationConfig` named.
    topic_arn: String,
    /// The stream the notification is about, for the log.
    stream_arn: String,
    /// The fragment it announces, for the log.
    fragment_number: String,
    /// The JSON document the published message carries.
    document: ::serde_json::Value,
}

impl FragmentNotification {
    /// The document a subscriber of the topic receives as the message.
    #[must_use]
    pub fn document(&self) -> &::serde_json::Value {
        &self.document
    }

    /// The topic this notification is published to.
    #[must_use]
    pub fn topic_arn(&self) -> &str {
        &self.topic_arn
    }

    /// Publish it to that topic, in that topic's Region.
    ///
    /// Call it with NO store lock held. Best effort: what the ingest plane persisted stands
    /// whatever becomes of the publication, exactly as a fragment stays persisted when the
    /// topic a configuration names has been deleted, so a failure is traced and nothing about
    /// the producer's answer changes.
    pub async fn publish(&self, callback: &::smithy_server_runtime::EmbeddedEmulator) {
        let published = ::service_common::sns_client::sns_client(callback, &self.region)
            .publish()
            .topic_arn(&self.topic_arn)
            .message(self.document.to_string())
            .send()
            .await;
        match published {
            Ok(_) => ::tracing::debug!(
                stream_arn = %self.stream_arn,
                fragment_number = %self.fragment_number,
                "a persisted fragment was announced on the stream's notification destination"
            ),
            // The stored value is rendered in its escaped `Debug` form, so a destination
            // carrying a newline cannot forge a log line.
            Err(error) => ::tracing::warn!(
                stream_arn = %self.stream_arn,
                topic = ?self.topic_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a persisted fragment could not be announced on the stream's notification \
                 destination"
            ),
        }
    }
}

/// What the stream `fragment` was persisted to OWES for it, or `None` when it owes nothing.
///
/// `region` is the Region the fragment was ingested in, which is the Region the stream's
/// record lives in: a stream is a per-account, per-region record of this control plane.
///
/// Reads the stored record on every call rather than a copy taken earlier, so a
/// configuration written, disabled or deleted since the last fragment decides this one.
/// Reporting only: the read mints nothing, and the clock is settled exactly as every other
/// reader of this store settles it.
#[must_use]
pub fn persisted_fragment_notification<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    fragment: &PersistedFragment,
) -> Option<FragmentNotification> {
    let state = super::service_state(engine)?;
    let mut store = state.lock();
    store.settle_clock();
    let stream = store
        .region(region)
        .resolve(None, Some(&fragment.stream_arn))
        .ok()?;
    let topic_arn = enabled_destination(stream)?;
    Some(notification_to(&topic_arn, region, fragment))
}

/// The Amazon SNS topic `stream` delivers a persisted fragment on, or `None` when it
/// delivers nothing.
///
/// The one statement of "this stream announces its persisted fragments", so the seam above
/// and any other reader of the configuration read it the one way. Four records owe nothing:
///
/// * a stream carrying no configuration at all — "if the structure is null, the configuration
///   will be deleted from the stream", which is the state a stream is created in;
/// * a configuration whose `Status` is not [`CONFIGURATION_STATUS_ENABLED`], the value that
///   "indicates if a notification configuration is enabled or disabled";
/// * a configuration whose `Uri` names no Amazon SNS topic, which names nowhere this emulator
///   can deliver;
/// * a stream that retains no data, which persists no fragment at all
///   ([`super::Stream::has_data_retention`]) — the same retention the configuration's own
///   write is refused on — and one whose deletion has been accepted, whose media is
///   inaccessible from that moment ([`super::Stream::marked_for_deletion`]).
#[must_use]
pub fn enabled_destination(stream: &super::Stream) -> Option<String> {
    if !stream.has_data_retention() || stream.marked_for_deletion() {
        return None;
    }
    let configuration = stream.notification_configuration.as_ref()?;
    if configuration.status != CONFIGURATION_STATUS_ENABLED {
        return None;
    }
    let uri = configuration.destination_config.uri.trim();
    ::service_common::arn::parse_of(uri, SNS_ARN_VENDOR)?;
    Some(uri.to_string())
}

/// The notification `fragment` is announced with on `topic_arn`.
///
/// The message names the stream and the fragment that became available, with the fragment's
/// own two instants and what the notification is about, each as epoch milliseconds — the
/// reading this family states an instant on its own wire in.
fn notification_to(
    topic_arn: &str,
    request_region: &str,
    fragment: &PersistedFragment,
) -> FragmentNotification {
    FragmentNotification {
        region: topic_region(topic_arn, request_region),
        topic_arn: topic_arn.to_string(),
        stream_arn: fragment.stream_arn.clone(),
        fragment_number: fragment.fragment_number.clone(),
        document: ::serde_json::json!({
            "StreamArn": fragment.stream_arn.as_str(),
            "FragmentNumber": fragment.fragment_number.as_str(),
            "FragmentStartProducerTimestamp": epoch_millis(fragment.producer_timestamp),
            "FragmentStartServerTimestamp": epoch_millis(fragment.server_timestamp),
            "NotificationType": PERSISTED_FRAGMENT_NOTIFICATION_TYPE,
        }),
    }
}

/// The Region a notification is published in: the Region of the topic it goes to, since a
/// publish only reaches topics of the same Region.
///
/// Read off the destination ARN under the Region grammar every model states for that field
/// ([`::service_common::arn::region_of`]), because the label reaches the address the
/// in-process publish is sent to: a destination carrying no such Region leaves the
/// notification published in the Region the fragment was ingested in.
fn topic_region(topic_arn: &str, request_region: &str) -> String {
    ::service_common::arn::region_of(topic_arn, SNS_ARN_VENDOR)
        .unwrap_or(request_region)
        .to_string()
}

/// `at` as the epoch milliseconds a notification's instant members carry.
fn epoch_millis(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::ops::types::{NotificationConfiguration, NotificationDestinationConfig};

    /// A topic ARN of `region`, in the form Amazon SNS mints one in.
    fn topic(region: &str, name: &str) -> String {
        format!("arn:aws:sns:{region}:000000000000:{name}")
    }

    /// A stream record carrying `configuration`, with `retention` hours of data retention and
    /// the status `status`.
    fn stream(
        retention: i64,
        status: &str,
        configuration: Option<NotificationConfiguration>,
    ) -> super::super::Stream {
        super::super::Stream {
            stream_name: "probe".to_string(),
            stream_arn: "arn:aws:kinesisvideo:us-west-2:000000000000:stream/probe/1700000000000"
                .to_string(),
            device_name: None,
            media_type: Some("video/h264".to_string()),
            kms_key_id: "alias/aws/kinesisvideo".to_string(),
            version: "abc123".to_string(),
            status: status.to_string(),
            creation_time_millis: 1_700_000_000_000,
            data_retention_in_hours: i32::try_from(retention).expect("a small retention"),
            tags: Default::default(),
            default_storage_tier: None,
            activates_at: None,
            deletes_at: None,
            notification_configuration: configuration,
            image_generation_configuration: None,
            edge: None,
        }
    }

    /// A configuration with `status` delivering to `uri`.
    fn configuration(status: &str, uri: &str) -> NotificationConfiguration {
        NotificationConfiguration {
            status: status.to_string(),
            destination_config: NotificationDestinationConfig {
                uri: uri.to_string(),
            },
        }
    }

    /// One row of the table below: a stream record's retention, status and configuration,
    /// and the destination it owes.
    struct Row {
        case: &'static str,
        retention: i64,
        status: &'static str,
        held: Option<NotificationConfiguration>,
        owes: Option<String>,
    }

    /// RULE: a stream announces a persisted fragment exactly while it holds an `ENABLED`
    /// configuration naming an Amazon SNS topic AND retains data.
    #[test]
    fn only_an_enabled_configuration_on_a_retaining_stream_names_a_destination() {
        let topic_arn = topic("us-west-2", "fragments");
        let rows: Vec<Row> = vec![
            Row {
                case: "enabled on a retaining stream",
                retention: 1,
                status: super::super::STATUS_ACTIVE,
                held: Some(configuration(CONFIGURATION_STATUS_ENABLED, &topic_arn)),
                owes: Some(topic_arn.clone()),
            },
            Row {
                case: "enabled at the longest retention",
                retention: super::super::MAX_DATA_RETENTION_IN_HOURS,
                status: super::super::STATUS_ACTIVE,
                held: Some(configuration(CONFIGURATION_STATUS_ENABLED, &topic_arn)),
                owes: Some(topic_arn.clone()),
            },
            Row {
                case: "disabled",
                retention: 1,
                status: super::super::STATUS_ACTIVE,
                held: Some(configuration("DISABLED", &topic_arn)),
                owes: None,
            },
            Row {
                case: "no configuration at all",
                retention: 1,
                status: super::super::STATUS_ACTIVE,
                held: None,
                owes: None,
            },
            Row {
                case: "enabled while the stream retains nothing",
                retention: 0,
                status: super::super::STATUS_ACTIVE,
                held: Some(configuration(CONFIGURATION_STATUS_ENABLED, &topic_arn)),
                owes: None,
            },
            Row {
                case: "enabled while the stream is being deleted",
                retention: 1,
                status: super::super::STATUS_DELETING,
                held: Some(configuration(CONFIGURATION_STATUS_ENABLED, &topic_arn)),
                owes: None,
            },
            Row {
                case: "enabled on a destination of another vendor",
                retention: 1,
                status: super::super::STATUS_ACTIVE,
                held: Some(configuration(
                    CONFIGURATION_STATUS_ENABLED,
                    "arn:aws:sqs:us-west-2:000000000000:fragments",
                )),
                owes: None,
            },
            Row {
                case: "enabled on a destination that is no ARN",
                retention: 1,
                status: super::super::STATUS_ACTIVE,
                held: Some(configuration(
                    CONFIGURATION_STATUS_ENABLED,
                    "https://example",
                )),
                owes: None,
            },
        ];

        for row in rows {
            let record = stream(row.retention, row.status, row.held);
            let actual = enabled_destination(&record);
            assert_eq!(
                actual.as_deref(),
                row.owes.as_deref(),
                "case {:?}: expected the destination {:?}, got {actual:?}",
                row.case,
                row.owes
            );
        }
    }

    /// RULE: the published message names the stream, the fragment and the fragment's own two
    /// instants, and says what it is about.
    #[test]
    fn a_notification_names_the_stream_and_the_fragment_it_announces() {
        // (case, fragment number, producer millis, server millis)
        let rows: Vec<(&str, &str, u64, u64)> = vec![
            ("the first fragment of a stream", "1", 1_700_000_000_000, 1_700_000_000_500),
            ("a later fragment", "91343852333181432392682062607743920146159169528", 0, 1),
        ];

        let topic_arn = topic("eu-west-1", "fragments");
        for (case, number, producer_millis, server_millis) in rows {
            let fragment = PersistedFragment {
                stream_arn: "arn:aws:kinesisvideo:eu-west-1:000000000000:stream/probe/1700000000000"
                    .to_string(),
                fragment_number: number.to_string(),
                producer_timestamp: UNIX_EPOCH + Duration::from_millis(producer_millis),
                server_timestamp: UNIX_EPOCH + Duration::from_millis(server_millis),
            };
            let notification = notification_to(&topic_arn, "us-east-1", &fragment);
            assert_eq!(
                notification.topic_arn(),
                topic_arn,
                "case {case:?}: expected the configured topic, got {:?}",
                notification.topic_arn()
            );
            // The Region of the publish is the topic's own, not the ingest call's.
            assert_eq!(
                notification.region, "eu-west-1",
                "case {case:?}: expected the topic's Region, got {:?}",
                notification.region
            );
            let document = notification.document().clone();
            assert_eq!(
                document,
                ::serde_json::json!({
                    "StreamArn": fragment.stream_arn,
                    "FragmentNumber": number,
                    "FragmentStartProducerTimestamp": producer_millis,
                    "FragmentStartServerTimestamp": server_millis,
                    "NotificationType": PERSISTED_FRAGMENT_NOTIFICATION_TYPE,
                }),
                "case {case:?}: unexpected notification document {document:?}"
            );
        }
    }
}
