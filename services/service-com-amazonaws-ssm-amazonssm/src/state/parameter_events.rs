// SPDX-License-Identifier: CC0-1.0

//! The EventBridge event Parameter Store publishes when a parameter is CREATED, UPDATED,
//! DELETED or has a LABEL pointed at one of its versions.
//!
//! # The rule this module implements
//!
//! Parameter Store is an event SOURCE, not only a control plane a client reads: every change
//! to which parameter versions an account holds, or to which version a read by name resolves
//! to — a put that creates a parameter, a put that stores another version of one, a delete
//! that removes one, a call that attaches a label to a version or moves one there — is
//! published onto the account's default event bus ([`DEFAULT_EVENT_BUS`]) under the `source`
//! this service owns ([`EVENT_SOURCE`]) and the `detail-type` of a parameter change
//! ([`PARAMETER_STORE_CHANGE`]), carrying the changed parameter's ARN in the envelope's
//! `resources` and, in its `detail`, that parameter's name, its type, the operation the change
//! performed ([`OPERATION_CREATE`], [`OPERATION_UPDATE`], [`OPERATION_DELETE`],
//! [`OPERATION_LABEL`]) and what that operation reports beside them — a write its description,
//! a label call the label and the versions it moved between. A rule on that bus whose
//! `EventPattern` matches then delivers the envelope to that rule's targets, which is how a
//! configuration change starts a function or a workflow without the client calling anything
//! else.
//!
//! # How a write becomes an event
//!
//! Nothing here decides WHAT changed: the operation that changed the store does, and what it
//! recorded is the fact an event reports — so each event is built from the stored record the
//! operation's own answer is built from, and a write nothing performed publishes nothing. A
//! refused call changes no parameter, and so publishes no event either: only the writes an
//! operation really carried out reach [`publish`]. A read publishes nothing at all.
//!
//! Publication is made with NO store lock held: EventBridge is reached the way every
//! emulated service reaches another, through the framework's in-process callback
//! ([`::service_common::eventbridge_client`]), so this crate names no other service's crate.
//! It is best effort — an emulator with no EventBridge mounted has nowhere to publish — so a
//! failure is logged and the operation's own answer stands.

use ::std::time::SystemTime;

/// The `source` of every event Parameter Store publishes.
///
/// EventBridge names the publishing service in an event's `source` as `aws.<service>`, and
/// this service's namespace is the one its ARNs carry (`ssm`).
pub const EVENT_SOURCE: &str = "aws.ssm";

/// The `detail-type` of the event published when a parameter is created, updated or deleted.
pub const PARAMETER_STORE_CHANGE: &str = "Parameter Store Change";

/// The event bus this service publishes onto.
///
/// The events an AWS service generates go to the account's default event bus, which is the
/// bus a rule carrying no `EventBusName` is created on.
pub const DEFAULT_EVENT_BUS: &str = "default";

/// The `detail.operation` of a put that created a parameter the store did not hold.
pub const OPERATION_CREATE: &str = "Create";

/// The `detail.operation` of a put that stored another version of a parameter the store
/// already held.
pub const OPERATION_UPDATE: &str = "Update";

/// The `detail.operation` of a delete that removed a parameter from the store.
pub const OPERATION_DELETE: &str = "Delete";

/// The `detail.operation` of a call that pointed a label at a version of a parameter.
pub const OPERATION_LABEL: &str = "LabelParameterVersion";

/// How many entries one `PutEvents` request carries.
///
/// The bound the service this publishes to declares: its `PutEventsRequestEntryList` is
/// `@length(min: 1, max: 10)`, so a call that changed more parameters than that publishes
/// them in several requests rather than one the service would refuse.
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// One change to one parameter that an operation really carried out, waiting to be
/// published.
///
/// Every field is read off the record the operation wrote or removed, so the event reports
/// the parameter that a read of the same instant reports and never a second, invented copy
/// of it.
#[derive(Debug, Clone)]
pub struct ParameterChange {
    /// The parameter's name as the store holds it ([`super::reported_name`]), which is what
    /// every read of it reports and what its ARN is built from.
    pub name: String,
    /// The parameter's `Type` — a `ParameterType` value — as the version the write left
    /// behind carries it, which for a delete is the version it removed.
    pub type_: String,
    /// [`OPERATION_CREATE`], [`OPERATION_UPDATE`] or [`OPERATION_DELETE`].
    pub operation: &'static str,
    /// The parameter's description, when it carries one: `Description` is optional, so a
    /// parameter without one states no `description` rather than an empty one.
    pub description: Option<String>,
    /// WHEN the change was made — the instant the operation recorded, not the instant the
    /// event happened to be published.
    pub at: SystemTime,
}

impl ParameterChange {
    /// The event `detail` this change is reported in.
    ///
    /// Public because it IS the contract: the members a rule's `EventPattern` filters on,
    /// which is what a suite holds the published event to.
    #[must_use]
    pub fn detail(&self) -> ::serde_json::Value {
        let mut detail = ::serde_json::Map::new();
        detail.insert(
            "operation".to_string(),
            ::serde_json::Value::String(self.operation.to_string()),
        );
        detail.insert(
            "name".to_string(),
            ::serde_json::Value::String(self.name.clone()),
        );
        detail.insert(
            "type".to_string(),
            ::serde_json::Value::String(self.type_.clone()),
        );
        if let Some(description) = &self.description {
            detail.insert(
                "description".to_string(),
                ::serde_json::Value::String(description.clone()),
            );
        }
        ::serde_json::Value::Object(detail)
    }
}

/// ONE label pointed at ONE version of a parameter that a label call really carried out,
/// waiting to be published.
///
/// A label is how a consumer PINS a version it reads by name, so moving one is a change to
/// which version that read resolves to even though no version was stored: the change is
/// reported under the same `source` and `detail-type` every other Parameter Store change is,
/// naming the label, the version that held it before this call and the version that holds it
/// after.
///
/// Every field is read off the record the call wrote, so the event reports the parameter that
/// a read of the same instant reports and never a second, invented copy of it.
#[derive(Debug, Clone)]
pub struct ParameterLabelChange {
    /// The parameter's name as the store holds it ([`super::reported_name`]), which is what
    /// every read of it reports and what its ARN is built from.
    pub name: String,
    /// The parameter's `Type` — a `ParameterType` value — as the labelled version carries it.
    pub type_: String,
    /// The label this call pointed at [`Self::to_version`].
    pub label: String,
    /// The version of this parameter that held the label BEFORE this call, when one did: a
    /// label no version of the parameter held is attached rather than moved, and is reported
    /// as coming from no version at all.
    pub from_version: Option<i64>,
    /// The version the label is held by after this call — the one the request named, or the
    /// newest the parameter carries when it named none.
    pub to_version: i64,
    /// WHEN the change was made — the instant the operation recorded, not the instant the
    /// event happened to be published.
    pub at: SystemTime,
}

impl ParameterLabelChange {
    /// The event `detail` this change is reported in.
    ///
    /// Public because it IS the contract: the members a rule's `EventPattern` filters on,
    /// which is what a suite holds the published event to. A version is stated the way an
    /// event states every value, as text, and the version a label came from is stated EMPTY
    /// where it came from none — the member is always present, so a pattern may filter on it.
    #[must_use]
    pub fn detail(&self) -> ::serde_json::Value {
        let mut detail = ::serde_json::Map::new();
        detail.insert(
            "operation".to_string(),
            ::serde_json::Value::String(OPERATION_LABEL.to_string()),
        );
        detail.insert(
            "name".to_string(),
            ::serde_json::Value::String(self.name.clone()),
        );
        detail.insert(
            "type".to_string(),
            ::serde_json::Value::String(self.type_.clone()),
        );
        detail.insert(
            "label".to_string(),
            ::serde_json::Value::String(self.label.clone()),
        );
        detail.insert(
            "fromVersion".to_string(),
            ::serde_json::Value::String(
                self.from_version
                    .map(|version| version.to_string())
                    .unwrap_or_default(),
            ),
        );
        detail.insert(
            "toVersion".to_string(),
            ::serde_json::Value::String(self.to_version.to_string()),
        );
        ::serde_json::Value::Object(detail)
    }
}

/// One change to one parameter as it goes onto the bus: the parameter it was made to, the
/// `detail` reporting it and the instant it was made.
///
/// The ONE envelope every Parameter Store change is published in, whatever the change was, so
/// a label change and a write reach a rule's pattern the same way.
struct Publication {
    /// The parameter the change was made to, which the envelope's `resources` names by ARN.
    name: String,
    /// The `detail` the change is reported in.
    detail: ::serde_json::Value,
    /// The instant the change was made.
    at: SystemTime,
}

impl From<&ParameterChange> for Publication {
    fn from(change: &ParameterChange) -> Self {
        Self {
            name: change.name.clone(),
            detail: change.detail(),
            at: change.at,
        }
    }
}

impl From<&ParameterLabelChange> for Publication {
    fn from(change: &ParameterLabelChange) -> Self {
        Self {
            name: change.name.clone(),
            detail: change.detail(),
            at: change.at,
        }
    }
}

/// Publish the parameter changes `changes` reports onto the account's default EventBridge
/// bus, each naming the parameter it changed in `region`.
///
/// Called with NO store lock held, after the operation has recorded what it did: a
/// publication reaches EventBridge's own handler, which matches the event against the
/// account's rules and delivers it to their targets — and a target may call back into this
/// service, so holding this store's lock across it would deadlock the very call the event
/// set off.
pub async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    changes: &[ParameterChange],
) {
    let published: Vec<Publication> = changes.iter().map(Publication::from).collect();
    publish_all(callback, region, &published).await;
}

/// Publish the label changes `changes` reports onto the same bus, under the same `source` and
/// `detail-type` every other Parameter Store change is published under.
///
/// Called with NO store lock held, for the same reason [`publish`] is.
pub async fn publish_label_changes(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    changes: &[ParameterLabelChange],
) {
    let published: Vec<Publication> = changes.iter().map(Publication::from).collect();
    publish_all(callback, region, &published).await;
}

/// Put every publication in `published` onto the account's default bus, in as many requests as
/// the bound on one `PutEvents` takes.
async fn publish_all(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    published: &[Publication],
) {
    if published.is_empty() {
        return;
    }
    let client = ::service_common::eventbridge_client::eventbridge_client(callback, region);
    for window in published.chunks(MAX_PUT_EVENTS_ENTRIES) {
        let mut request = client.put_events();
        for change in window {
            let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                .event_bus_name(DEFAULT_EVENT_BUS)
                .source(EVENT_SOURCE)
                .detail_type(PARAMETER_STORE_CHANGE)
                // The event's `time` is WHEN the change was made:
                // `PutEventsRequestEntry$Time` is "the time stamp of the event, per
                // RFC3339. If no time stamp is provided, the time stamp of the PutEvents
                // call is used."
                .time(::aws_sdk_eventbridge::primitives::DateTime::from(change.at))
                // "The Amazon Resource Names (ARNs) that identify the resources that are
                // involved in the event" — the parameter this change was made to, named by
                // the one ARN every read of it reports ([`super::parameter_arn`]).
                .resources(super::parameter_arn(region, &change.name))
                .detail(change.detail.to_string())
                .build();
            request = request.entries(entry);
        }
        if let Err(error) = request.send().await {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a Parameter Store change could not be published to EventBridge"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The members a label change's detail states, and nothing else: a version is stated as
    /// text, and the version a label came from is stated EMPTY where it came from none — the
    /// member is present either way, so a rule's pattern may filter on it.
    #[test]
    fn a_label_change_states_the_label_and_the_versions_it_moved_between() {
        // (the case, the label, the version it came from, the version it moved to)
        let rows: [(&str, &str, Option<i64>, i64); 5] = [
            ("a label no version held", "stable", None, 1),
            ("a label moved off the version before it", "stable", Some(1), 2),
            ("a label moved back to where it came from", "pinned", Some(2), 1),
            ("a label moved across a wide gap", "release.1", Some(7), 103),
            ("a label attached to a later version", "edge-case_2", None, 42),
        ];
        for (case, label, from_version, to_version) in rows {
            let change = ParameterLabelChange {
                name: "/events/labelled".to_string(),
                type_: "String".to_string(),
                label: label.to_string(),
                from_version,
                to_version,
                at: ::std::time::UNIX_EPOCH,
            };
            let detail = change.detail();
            let stated = detail
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: expected an object, got {detail}"));
            let mut members: Vec<&str> = stated.keys().map(String::as_str).collect();
            members.sort_unstable();
            assert_eq!(
                members,
                vec!["fromVersion", "label", "name", "operation", "toVersion", "type"],
                "case {case:?}: expected exactly the members of a label change, got {detail}"
            );
            assert_eq!(
                stated["operation"],
                ::serde_json::Value::String(OPERATION_LABEL.to_string()),
                "case {case:?}: expected the label operation, got {detail}"
            );
            assert_eq!(
                stated["label"],
                ::serde_json::Value::String(label.to_string()),
                "case {case:?}: expected the label the call carried, got {detail}"
            );
            assert_eq!(
                stated["fromVersion"],
                ::serde_json::Value::String(
                    from_version.map(|held| held.to_string()).unwrap_or_default()
                ),
                "case {case:?}: expected the version the label came from, got {detail}"
            );
            assert_eq!(
                stated["toVersion"],
                ::serde_json::Value::String(to_version.to_string()),
                "case {case:?}: expected the version the label moved to, got {detail}"
            );
        }
    }

    /// A write's detail is unchanged by the label change beside it: it states the operation,
    /// the parameter and its type, and the description only where the parameter carries one.
    #[test]
    fn a_write_change_states_its_description_only_where_it_has_one() {
        // (the case, the description the parameter carries, the members the detail states)
        let rows: [(&str, Option<&str>, &[&str]); 2] = [
            (
                "a parameter carrying a description",
                Some("the described one"),
                &["description", "name", "operation", "type"],
            ),
            (
                "a parameter carrying none",
                None,
                &["name", "operation", "type"],
            ),
        ];
        for (case, description, owed) in rows {
            let change = ParameterChange {
                name: "/events/written".to_string(),
                type_: "SecureString".to_string(),
                operation: OPERATION_UPDATE,
                description: description.map(str::to_string),
                at: ::std::time::UNIX_EPOCH,
            };
            let detail = change.detail();
            let stated = detail
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: expected an object, got {detail}"));
            let mut members: Vec<&str> = stated.keys().map(String::as_str).collect();
            members.sort_unstable();
            assert_eq!(
                members,
                owed.to_vec(),
                "case {case:?}: expected the members {owed:?}, got {detail}"
            );
        }
    }
}
