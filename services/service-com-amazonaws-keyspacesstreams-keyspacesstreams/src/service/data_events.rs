// SPDX-License-Identifier: CC0-1.0

//! This front door's DATA leg: the calls that read a stream's CONTENTS, which CloudTrail
//! records as events of the `Data` category rather than as management events.
//!
//! CloudTrail classes the calls of an account in two, and the two reach different readers.
//! Discovering and describing a table's streams is control-plane work, so `ListStreams` and
//! `GetStream` are MANAGEMENT events, recorded in event history where `LookupEvents` reports
//! them ([`super::management_events`]). Positioning a consumer in a shard and reading the
//! change records that shard holds reaches into the stream's contents instead, so
//! `GetShardIterator` and `GetRecords` are DATA events:
//!
//! * they are NOT event history ("data events are not logged by default when you create a
//!   trail", and a lookup serves management and Insights events), which is what keeps a
//!   consumer's polling — one call every few hundred milliseconds, for as long as it runs —
//!   out of the account's event history;
//! * they are NOT published onto the default event bus, which carries management events; and
//! * they are delivered to a trail's BUCKET only while one of that trail's event selectors
//!   admits them, which such a selector states by naming the `Data` category and the TYPE of
//!   the resource the call acted on ([`TABLE_RESOURCE_TYPE`]), and may narrow further by that
//!   resource's ARN.
//!
//! Which class a call falls in is stated once, where this service's routing table is built
//! ([`super::management_events::audited_table`]): the record itself is built from the typed
//! call by the shared recorder either way ([`service_common::audited_operation`]), so a data
//! event reports the same parameters, identity and outcome a management event of this service
//! would.
//!
//! This module is the two things that are THIS service's: which resources such a record names
//! ([`data_event_resources`]) and the delivery of one record into the account's trails
//! ([`StreamDataEvents`]).

use std::sync::Arc;
use std::time::SystemTime;

use service_common::data_events::DataEventDelivery;
use service_common::management_events::{recorded_member_name, AuditedResource, ServedApiCall};
use service_common::trail_log_files::DeliveredLogFile;

/// The type the TABLE a stream follows is named by in a delivered record's `resources` and in
/// an advanced event selector's `resources.type` field.
///
/// A stream captures the changes to one Amazon Keyspaces table, and that table is the
/// resource whose contents a read of the stream reaches into — so it is the type a trail
/// selects these data events by (the one Amazon Keyspaces type CloudTrail admits in a
/// `resources.type` condition, as
/// `service-com-amazonaws-cloudtrail-cloudtrail-20131101`'s own catalog of those types
/// states).
pub const TABLE_RESOURCE_TYPE: &str = "AWS::Cassandra::Table";

/// The type the STREAM itself is named by in such a record's `resources`.
///
/// The record names both: the call reached into the contents of one table THROUGH one of its
/// streams, and a reader of the trail correlating the record with the consumer that made the
/// call has only the stream to correlate it by — the shard iterator a `GetRecords` carries
/// names no table at all.
pub const STREAM_RESOURCE_TYPE: &str = "AWS::Cassandra::Stream";

/// How a request of one of the data-plane operations names the stream the call reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressedStream {
    /// The member carrying the stream's own ARN (`GetShardIterator`'s `streamArn`).
    Arn(&'static str),
    /// The member carrying a shard ITERATOR, which is opaque: the stream it bookmarks is the
    /// one this service issued it for (`GetRecords`'s `shardIterator`).
    Iterator(&'static str),
}

/// The operations of this service CloudTrail records as DATA events, each with the way its
/// request names the stream the call reads.
///
/// Public, so this crate's own tests read the catalog the routing table is built from rather
/// than a second copy of it.
pub const DATA_EVENT_OPERATIONS: &[(&str, AddressedStream)] = &[
    ("GetRecords", AddressedStream::Iterator("shardIterator")),
    ("GetShardIterator", AddressedStream::Arn("streamArn")),
];

/// Whether CloudTrail records the calls of `operation` as DATA events.
#[must_use]
pub fn is_data_event(operation: &str) -> bool {
    addressing(operation).is_some()
}

/// How a request of `operation` names its stream, or `None` for an operation whose calls are
/// management events.
fn addressing(operation: &str) -> Option<AddressedStream> {
    DATA_EVENT_OPERATIONS
        .iter()
        .find(|(named, _)| *named == operation)
        .map(|(_, addressing)| *addressing)
}

/// The resources a call of `operation` acted on, read off the parameters its record carries —
/// the stream the call read, and the table that stream captures the changes to.
///
/// A record names the resource a data event acted on because that is what a trail's selector
/// SELECTS the event by: `resources.type` names the class of data events a trail logs and
/// `resources.ARN` narrows it to one resource, so a record naming none is admitted by no such
/// selector. A MANAGEMENT call of this service names none (see [`super::management_events`]),
/// so this answers a resource only for the operations above.
///
/// Every value is RESOLVED against this service's own store rather than built from what the
/// request wrote: the stream a shard iterator bookmarks is a registration only this service
/// holds, and the keyspace, table and Region a record names a table by come off the stored
/// stream. A request addressing a stream this service does not hold names no resource rather
/// than one nothing resolved, which is the fail-closed direction the shared selector match
/// takes as well.
#[must_use]
pub fn data_event_resources<Eng: Send + Sync + 'static>(
    engine: &Eng,
    operation: &str,
    request_parameters: &serde_json::Value,
) -> Vec<AuditedResource> {
    let Some(addressing) = addressing(operation) else {
        return Vec::new();
    };
    let Some(store) = crate::state::service_state(engine) else {
        return Vec::new();
    };
    let state = store.lock();
    let addressed = match addressing {
        AddressedStream::Arn(member) => member_text(request_parameters, member),
        AddressedStream::Iterator(member) => member_text(request_parameters, member)
            .and_then(|token| state.shard_iterator(&token).map(|at| at.stream_arn.clone())),
    };
    let Some(stream) = addressed.and_then(|stream_arn| state.stream(&stream_arn)) else {
        return Vec::new();
    };
    vec![
        AuditedResource::new(
            TABLE_RESOURCE_TYPE,
            crate::state::table_arn(&stream.region, &stream.keyspace_name, &stream.table_name),
        ),
        AuditedResource::new(STREAM_RESOURCE_TYPE, stream.stream_arn.clone()),
    ]
}

/// The text a record's `request_parameters` carries at the modelled member `member`, as the
/// request wrote it.
fn member_text(request_parameters: &serde_json::Value, member: &str) -> Option<String> {
    request_parameters
        .get(recorded_member_name(member))
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

/// What this service contributes to the delivery of one of its data events: the log files the
/// account's trails deliver it as.
///
/// Holds the shared engine — the trail projection the delivery is decided by lives in the log
/// that engine carries, the one CloudTrail recomputes whenever a trail of the account is
/// created, reconfigured, started or stopped — so it is generic over the engine type exactly
/// as the service is.
pub struct StreamDataEvents<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> StreamDataEvents<Eng> {
    /// Build the deliverer from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> DataEventDelivery for StreamDataEvents<Eng> {
    fn delivered(
        &self,
        call: ServedApiCall,
        served_at: SystemTime,
        answered_as: &str,
    ) -> Vec<DeliveredLogFile> {
        // Decided against the trails of the account that are logging AS THIS CALL IS SERVED,
        // read from CloudTrail's own registry through the one shared seam — so a trail whose
        // selectors were replaced a moment ago decides this call by its new set.
        ::service_common::delivering_trails::data_event_log_files(
            &*self.engine,
            call,
            served_at,
            answered_as,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region every stream below is enabled in.
    const REGION: &str = "us-east-1";

    /// The resources as the `<type> <arn>` pairs they name — the SET of them, which is what
    /// the rule is about.
    fn named(resources: &[AuditedResource]) -> Vec<String> {
        resources
            .iter()
            .map(|resource| format!("{} {}", resource.resource_type, resource.resource_name))
            .collect()
    }

    /// RULE: a data event's record names the stream the call read AND the table that stream
    /// captures the changes to, each by its ARN and under its own resource type; a management
    /// call of this service names no resource, and so does a call addressing a stream this
    /// service does not hold.
    ///
    /// The rows differ along the FORM the request names its stream in (the stream's own ARN,
    /// and the opaque iterator this service issued), along the class of the call, and along
    /// every way a value can fail to name a stream (a stream nothing holds, an iterator never
    /// issued, no value, an empty one, one of another type).
    #[test]
    fn a_data_events_record_names_the_stream_and_its_table() {
        let engine = ::engine::InMemoryEngine::new();
        let store = crate::state::service_state(&engine).expect("the engine holds this state");
        let stream_arn = store
            .lock()
            .enable_stream(REGION, "shop", "orders", "NEW_IMAGE")
            .expect("the fixture stream is enabled");
        let shard_id = store
            .lock()
            .stream(&stream_arn)
            .expect("the fixture stream is held")
            .shards
            .first()
            .expect("a new stream is partitioned into shards")
            .shard_id
            .clone();
        let iterator = store
            .lock()
            .mint_shard_iterator(&stream_arn, &shard_id, 0);
        let table = crate::state::table_arn(REGION, "shop", "orders");
        let both = vec![
            AuditedResource::new(TABLE_RESOURCE_TYPE, table),
            AuditedResource::new(STREAM_RESOURCE_TYPE, stream_arn.clone()),
        ];
        // Well-formed and held by nothing: the resource a record names is RESOLVED, so such a
        // value names none.
        let unheld = format!(
            "{}/stream/2026-01-01T00:00:00.000",
            crate::state::table_arn(REGION, "shop", "gone")
        );

        let rows: Vec<(&str, &str, serde_json::Value, Vec<AuditedResource>)> = vec![
            (
                "a shard iterator minted on the stream, named by the stream's ARN",
                "GetShardIterator",
                serde_json::json!({"streamArn": stream_arn, "shardId": shard_id}),
                both.clone(),
            ),
            (
                "a read of the stream, named by the iterator this service issued",
                "GetRecords",
                serde_json::json!({"shardIterator": iterator, "maxResults": 5}),
                both.clone(),
            ),
            (
                "a control-plane read of the same stream",
                "GetStream",
                serde_json::json!({"streamArn": stream_arn}),
                Vec::new(),
            ),
            (
                "a control-plane enumeration",
                "ListStreams",
                serde_json::json!({"keyspaceName": "shop", "tableName": "orders"}),
                Vec::new(),
            ),
            (
                "a stream this service does not hold",
                "GetShardIterator",
                serde_json::json!({"streamArn": unheld}),
                Vec::new(),
            ),
            (
                "an iterator this service never issued",
                "GetRecords",
                serde_json::json!({"shardIterator": "ksstreams-iterator-never"}),
                Vec::new(),
            ),
            (
                "a call carrying no stream at all",
                "GetShardIterator",
                serde_json::json!({"shardId": shard_id}),
                Vec::new(),
            ),
            (
                "a member carrying no text",
                "GetShardIterator",
                serde_json::json!({"streamArn": ""}),
                Vec::new(),
            ),
            (
                "a member carrying a value of another type",
                "GetShardIterator",
                serde_json::json!({"streamArn": 7}),
                Vec::new(),
            ),
        ];
        for (case, operation, request_parameters, expected) in rows {
            let actual = data_event_resources(&engine, operation, &request_parameters);
            assert_eq!(
                named(&actual),
                named(&expected),
                "case {case:?}: expected the record to name {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the operations recorded as data events are exactly the catalog, and every other
    /// operation of this service is a management event.
    #[test]
    fn only_the_cataloged_operations_are_data_events() {
        for (operation, _) in DATA_EVENT_OPERATIONS {
            assert!(
                is_data_event(operation),
                "case {operation:?}: a cataloged operation is a data event"
            );
        }
        for operation in ["GetStream", "ListStreams", "NoSuchOperation", ""] {
            assert!(
                !is_data_event(operation),
                "case {operation:?}: a control-plane call is no data event"
            );
        }
    }
}
