// SPDX-License-Identifier: CC0-1.0

//! The EventBridge events OpsCenter publishes when an OpsItem is CREATED or UPDATED.
//!
//! # The rule this module implements
//!
//! OpsCenter is an event SOURCE as well as a store a client reads: an OpsItem that is opened
//! and one that is edited are each published onto the account's default event bus
//! ([`super::parameter_events::DEFAULT_EVENT_BUS`]) under the `source` this service owns
//! ([`super::parameter_events::EVENT_SOURCE`]) and the `detail-type` of that change
//! ([`OPS_ITEM_CREATE`], [`OPS_ITEM_UPDATE`]), carrying the OpsItem's ARN in the envelope's
//! `resources` and, in its `detail`, the id the create minted and the attributes a client
//! triages by — its title, source, status, the TYPE it is of, who created it and when. A rule
//! on that bus whose `EventPattern` matches then delivers the envelope to that rule's targets,
//! which is how an OpsItem opened by one workflow starts another without the client polling for
//! it: a rule separating issues from change requests and insights filters on the type, and one
//! routing or suppressing the items a given automation raised filters on the creator.
//!
//! WHICH change it is decides what the detail states beside those: a CREATE reports the item as
//! it was opened, including the priority, severity and category it carries one of, while an
//! EDIT names who last changed the item and when — the pair that tells a consumer routing or
//! auditing edits an edit from the create of the same item — and states none of those optional
//! attributes.
//!
//! Every member of the detail is READ OFF the stored OpsItem, so each is the value the
//! single-OpsItem read reports for it — the type the create resolved, which is the default
//! [`super::ops_items::DEFAULT_OPS_ITEM_TYPE`] for a create that named none, and the ARN of
//! the principal the create ran for.
//!
//! # How a write becomes an event
//!
//! Nothing here decides WHAT changed: the operation that changed the store does, and the event
//! is built from the record that operation left behind — so a call this service REFUSED stored
//! no OpsItem and publishes nothing, and a read publishes nothing at all.
//!
//! Publication is made with NO store lock held, through the framework's in-process callback
//! ([`::service_common::eventbridge_client`]), so this crate names no other service's crate.
//! It is best effort — an emulator with no EventBridge mounted has nowhere to publish — so a
//! failure is logged and the operation's own answer stands.

use ::std::time::SystemTime;

use super::ops_items::OpsItemRecord;
use super::parameter_events::{DEFAULT_EVENT_BUS, EVENT_SOURCE};

/// The `detail-type` of the event published when an OpsItem is opened.
pub const OPS_ITEM_CREATE: &str = "OpsItem Create";

/// The `detail-type` of the event published when one is edited.
pub const OPS_ITEM_UPDATE: &str = "OpsItem Update";

/// ONE change to one OpsItem that an operation really carried out, waiting to be published.
///
/// Every field is read off the record the write left behind, so the event reports the OpsItem
/// a read of the same instant reports and never a second, invented copy of it.
#[derive(Debug, Clone)]
pub struct OpsItemChange {
    /// Which change this is — [`OPS_ITEM_CREATE`] or [`OPS_ITEM_UPDATE`].
    pub detail_type: &'static str,
    /// The OpsItem's ARN, which the envelope's `resources` carries.
    pub arn: String,
    /// The event `detail`: the id and the attributes a client triages by.
    pub detail: ::serde_json::Value,
    /// WHEN the change was made — the instant the record carries, not the instant the event
    /// happened to be published.
    pub at: SystemTime,
}

impl OpsItemChange {
    /// The change `detail_type` made to `record`, read off that record.
    #[must_use]
    pub fn of(detail_type: &'static str, record: &OpsItemRecord, at: SystemTime) -> Self {
        let mut detail = ::serde_json::Map::new();
        detail.insert(
            "ops-item-id".to_string(),
            ::serde_json::Value::String(record.ops_item_id.clone()),
        );
        detail.insert(
            "title".to_string(),
            ::serde_json::Value::String(record.title.clone()),
        );
        detail.insert(
            "description".to_string(),
            ::serde_json::Value::String(record.description.clone()),
        );
        detail.insert(
            "source".to_string(),
            ::serde_json::Value::String(record.source.clone()),
        );
        // "The type of OpsItem" the item is of, which a create that named none resolved to the
        // default type ([`super::ops_items::DEFAULT_OPS_ITEM_TYPE`]) before it was stored.
        detail.insert(
            "ops-item-type".to_string(),
            ::serde_json::Value::String(record.ops_item_type.clone()),
        );
        detail.insert(
            "status".to_string(),
            ::serde_json::Value::String(record.status.clone()),
        );
        // "The ARN of the Amazon Web Services account that created the OpsItem"
        // (`OpsItem$CreatedBy`) and "the date and time the OpsItem was created"
        // (`OpsItem$CreatedTime`), as the record carries them — the same values the read of
        // this OpsItem reports.
        detail.insert(
            "created-by".to_string(),
            ::serde_json::Value::String(record.created_by.clone()),
        );
        detail.insert(
            "created-time".to_string(),
            ::serde_json::Value::String(super::commands::iso8601(record.created_time)),
        );
        // An edit names WHO changed the OpsItem and WHEN, which is what tells a consumer an
        // edit from the create of the same item: "the ARN of the Amazon Web Services account
        // that last updated the OpsItem" (`OpsItem$LastModifiedBy`) and "the date and time the
        // OpsItem was last updated" (`OpsItem$LastModifiedTime`), as the record carries them.
        // A create states that pair for nothing — the item has only been created — and states
        // instead the optional attributes a client triages the OPENED item by, each left OUT
        // where the item carries nothing for it, the way a read of it reports nothing for it.
        if detail_type == OPS_ITEM_UPDATE {
            detail.insert(
                "modified-by".to_string(),
                ::serde_json::Value::String(record.last_modified_by.clone()),
            );
            detail.insert(
                "modified-time".to_string(),
                ::serde_json::Value::String(super::commands::iso8601(record.last_modified_time)),
            );
        } else {
            if let Some(priority) = record.priority {
                detail.insert(
                    "priority".to_string(),
                    ::serde_json::Value::Number(priority.into()),
                );
            }
            if let Some(severity) = &record.severity {
                detail.insert(
                    "severity".to_string(),
                    ::serde_json::Value::String(severity.clone()),
                );
            }
            if let Some(category) = &record.category {
                detail.insert(
                    "category".to_string(),
                    ::serde_json::Value::String(category.clone()),
                );
            }
        }
        Self {
            detail_type,
            arn: record.arn(),
            detail: ::serde_json::Value::Object(detail),
            at,
        }
    }
}

/// Publish the OpsItem change `change` reports onto the account's default EventBridge bus.
///
/// Called with NO store lock held, after the operation has recorded what it did: a publication
/// reaches EventBridge's own handler, which matches the event against the account's rules and
/// delivers it to their targets — and a target may call back into this service, so holding
/// this store's lock across it would deadlock the very call the event set off.
pub async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    change: &OpsItemChange,
) {
    let client = ::service_common::eventbridge_client::eventbridge_client(callback, region);
    let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
        .event_bus_name(DEFAULT_EVENT_BUS)
        .source(EVENT_SOURCE)
        .detail_type(change.detail_type)
        // "The time stamp of the event, per RFC3339. If no time stamp is provided, the time
        // stamp of the PutEvents call is used" (`PutEventsRequestEntry$Time`): the instant the
        // change was made.
        .time(::aws_sdk_eventbridge::primitives::DateTime::from(change.at))
        // "The Amazon Resource Names (ARNs) that identify the resources that are involved in
        // the event" — the OpsItem this change was made to.
        .resources(change.arn.clone())
        .detail(change.detail.to_string())
        .build();
    if let Err(error) = client.put_events().entries(entry).send().await {
        ::tracing::warn!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "an OpsItem change could not be published to EventBridge"
        );
    }
}

#[cfg(test)]
mod tests {
    use ::std::collections::BTreeMap;
    use ::std::time::{Duration, UNIX_EPOCH};

    use super::super::ops_items::{minted_ops_item_version, DEFAULT_OPS_ITEM_TYPE};
    use super::*;

    /// The optional attributes a client triages an OpsItem by, as a row states them: its
    /// `Priority`, its `Category` and its `Severity`.
    type Triage = (i32, &'static str, &'static str);

    /// An OpsItem carrying the triage attributes `triage` states, edited by `last_modified_by`.
    fn record(triage: Option<Triage>) -> OpsItemRecord {
        OpsItemRecord {
            ops_item_id: "oi-0123456789ab".to_string(),
            region: "us-east-1".to_string(),
            title: "An OpsItem".to_string(),
            description: "what it is about".to_string(),
            source: "tests".to_string(),
            ops_item_type: DEFAULT_OPS_ITEM_TYPE.to_string(),
            status: "Open".to_string(),
            priority: triage.map(|(priority, _, _)| priority),
            category: triage.map(|(_, category, _)| category.to_string()),
            severity: triage.map(|(_, _, severity)| severity.to_string()),
            notifications: Vec::new(),
            related_ops_items: Vec::new(),
            operational_data: BTreeMap::new(),
            dedup: None,
            actual_start_time: None,
            actual_end_time: None,
            planned_start_time: None,
            planned_end_time: None,
            tags: BTreeMap::new(),
            created_by: "arn:aws:sts::123456789012:assumed-role/opener/session".to_string(),
            created_time: UNIX_EPOCH,
            last_modified_by: "arn:aws:sts::123456789012:assumed-role/editor/session".to_string(),
            last_modified_time: UNIX_EPOCH + Duration::from_secs(60),
            version: minted_ops_item_version(UNIX_EPOCH, None),
            delete_due: None,
        }
    }

    /// The members one change's detail states, sorted.
    fn members(change: &OpsItemChange) -> Vec<String> {
        let mut stated: Vec<String> = change
            .detail
            .as_object()
            .expect("an object detail")
            .keys()
            .cloned()
            .collect();
        stated.sort();
        stated
    }

    /// An EDIT names who last changed the OpsItem and when, whatever the edited item carries,
    /// and a CREATE states instead the optional attributes the opened item carries.
    #[test]
    fn an_edit_names_who_changed_the_ops_item_and_when() {
        // (the case, the triage attributes the OpsItem carries)
        let rows: [(&str, Option<Triage>); 3] = [
            ("an OpsItem carrying no triage attribute", None),
            (
                "an OpsItem carrying every triage attribute",
                Some((3, "Availability", "2")),
            ),
            (
                "an OpsItem carrying another set of them",
                Some((1, "Security", "4")),
            ),
        ];
        for (case, triage) in rows {
            let held = record(triage);
            let update = OpsItemChange::of(OPS_ITEM_UPDATE, &held, held.last_modified_time);
            assert_eq!(
                members(&update),
                [
                    "created-by",
                    "created-time",
                    "description",
                    "modified-by",
                    "modified-time",
                    "ops-item-id",
                    "ops-item-type",
                    "source",
                    "status",
                    "title",
                ]
                .map(str::to_string)
                .to_vec(),
                "case {case:?}: expected an edit to state the modification provenance and \
                 nothing optional, got {}",
                update.detail
            );
            assert_eq!(
                update.detail["modified-by"],
                ::serde_json::Value::String(held.last_modified_by.clone()),
                "case {case:?}: expected the principal that last changed the item, got {}",
                update.detail
            );
            assert_eq!(
                update.detail["modified-time"],
                ::serde_json::Value::String(super::super::commands::iso8601(
                    held.last_modified_time
                )),
                "case {case:?}: expected the instant the item was last changed, got {}",
                update.detail
            );

            // The create of the same item states the triage attributes it carries, and names
            // no modification of an item nothing has edited.
            let create = OpsItemChange::of(OPS_ITEM_CREATE, &held, held.created_time);
            let mut owed: Vec<String> = [
                "created-by",
                "created-time",
                "description",
                "ops-item-id",
                "ops-item-type",
                "source",
                "status",
                "title",
            ]
            .map(str::to_string)
            .to_vec();
            if triage.is_some() {
                owed.extend(["category", "priority", "severity"].map(str::to_string));
            }
            owed.sort();
            assert_eq!(
                members(&create),
                owed,
                "case {case:?}: expected a create to state {owed:?}, got {}",
                create.detail
            );
        }
    }
}
