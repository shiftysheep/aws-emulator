// SPDX-License-Identifier: CC0-1.0

//! SERVER-SIDE PRINTING: the `Table` a read of a cluster's Kubernetes API is answered
//! with when the client asks for one.
//!
//! # The rule this module implements
//!
//! A Kubernetes API server prints its own tables. A client that reads a collection for
//! a person to look at does not format the objects itself: it asks for the `Table`
//! representation — `Accept: application/json;as=Table;v=v1;g=meta.k8s.io` — and the
//! server answers a `meta.k8s.io/v1` `Table` carrying the COLUMN DEFINITIONS for the
//! kind that was read and one ROW per object, whose `cells` are the values the server
//! prints in those columns. That is where `kubectl get nodes`'s `STATUS` column and
//! `kubectl get pods`'s `READY`/`STATUS`/`RESTARTS` columns come from.
//!
//! A server that ignores the ask and answers the object instead is not refusing
//! anything — the client reads a perfectly good `NodeList` — but the client has no
//! table to print, so it falls back to the two members every object has and prints
//! `NAME` and `AGE` and nothing else. Every status a person or a script reads off that
//! output is then missing: a node that is `Ready`, a pod that `Completed`, a claim that
//! is `Bound`. A client waiting for one of them never sees it and waits out its whole
//! deadline, with no error anywhere to tell it why.
//!
//! So a read of this server that asks for a `Table` is answered one, built from the
//! very object the same read would have answered with. Nothing is invented: every cell
//! is read out of that object, and a kind this module has no columns for is answered
//! the `Name`/`Age` table the API server answers for a kind with no printer of its own.
//!
//! # Where the columns come from
//!
//! The column names, their order and what each cell holds are the Kubernetes API
//! server's own, as its printers produce them for each built-in kind (the `kubectl get`
//! output of a stock cluster). They are written out per kind below rather than derived,
//! and the rows a client reads for a kind this server does not serve are the fallback's.
//!
//! A column the server prints only for a WIDE read carries `priority: 1`, which is how
//! the client is told to print it only for `-o wide`; every column of the default output
//! carries `priority: 0`.
//!
//! # What is NOT a table
//!
//! Only a READ is: the `Table` representation is what a `GET` of an object or a
//! collection is answered with. A create, an update, a delete, a request answered with a
//! `Status`, the discovery documents a client resolves kinds against, and the stream a
//! WATCH is answered with are all answered exactly as they were — a watch carries the
//! objects themselves, which is what its events are read as.
//!
//! # What one table costs
//!
//! Nothing here grows with what a caller sends. A table holds one row per object of the
//! read it answers, and the objects of a read are already what the list layer bounds
//! ([`super::kubernetes_lists::MAX_LIST_RESPONSE_BYTES`], beside the per-namespace counts
//! a namespace holds at all), so the rows are as many as that read already carried. Each
//! row holds a fixed number of cells — the columns of its kind — and each cell is a value
//! read out of the object rather than a copy of it; the object a row carries is the
//! object's metadata, or the object itself for a client that asked for it, which is what
//! that read already answered with.

use ::std::time::{Duration, SystemTime};

use ::serde_json::{json, Value};

// WHICH kind a collection answer carries, read through the list layer's own reading of a
// collection's `kind` so a table and a list cannot disagree about what a document is.
use super::kubernetes_lists::item_kind;

/// The group and version a `Table` is served under, which is also the group and version
/// a client names in its `Accept` when it asks for one.
pub const TABLE_API_VERSION: &str = "meta.k8s.io/v1";

/// The `kind` the answer carries.
pub const TABLE_KIND: &str = "Table";

/// The kind the row's own object is carried as when the client asked for the object's
/// metadata rather than for the whole object, which is what a client asking for a table
/// asks for by default: "PartialObjectMetadata ... contains only the metadata of an
/// object".
pub const PARTIAL_OBJECT_METADATA_KIND: &str = "PartialObjectMetadata";

/// The `as=` parameter a client states the representation it wants under, and the group
/// and version parameters beside it.
const AS_PARAMETER: &str = "as";
const GROUP_PARAMETER: &str = "g";
const VERSION_PARAMETER: &str = "v";

/// The query parameter a client states how much of each row's own object it wants with,
/// and the value that asks for the WHOLE object rather than for its metadata.
const INCLUDE_OBJECT_PARAMETER: &str = "includeObject";
const INCLUDE_OBJECT_OBJECT: &str = "Object";

/// What a cell holds where the object says nothing, as the API server prints it.
const NONE: &str = "<none>";

/// The kinds that are NOT objects of the cluster and are never printed as a table: the
/// discovery documents a client resolves a kind against, and the `Status` a refusal or a
/// delete is answered with. A request for one of them is answered exactly as it was.
const NOT_PRINTED: &[&str] = &[
    "Status",
    "APIVersions",
    "APIGroup",
    "APIGroupList",
    "APIResourceList",
    TABLE_KIND,
];

/// ONE column of a table: the heading the client prints, what the cell under it holds,
/// and whether the column belongs to the default output or only to a wide one.
#[derive(Debug, Clone, Copy)]
pub struct Column {
    /// The heading, as the API server names it.
    pub name: &'static str,
    /// The JSON type of the cells under it: `string`, `integer` or `date`.
    pub kind: &'static str,
    /// `0` for a column of the default output, `1` for one a client prints only for a
    /// wide read.
    pub priority: i64,
}

impl Column {
    /// A column of the default output.
    const fn shown(name: &'static str, kind: &'static str) -> Self {
        Self {
            name,
            kind,
            priority: 0,
        }
    }

    /// A column a client prints only for a wide read.
    const fn wide(name: &'static str, kind: &'static str) -> Self {
        Self {
            name,
            kind,
            priority: 1,
        }
    }

    /// This column as the `columnDefinitions` entry a client reads it from.
    fn to_json(self) -> Value {
        json!({
            "name": self.name,
            "type": self.kind,
            "format": if self.name == "Name" { "name" } else { "" },
            "description": "",
            "priority": self.priority,
        })
    }
}

/// Whether `accept` asks for the `Table` representation of what it reads.
///
/// A client states it as a parameter on the media type it can read —
/// `application/json;as=Table;v=v1;g=meta.k8s.io` — beside the plain
/// `application/json` it falls back to, so the ask is read off the PARAMETERS of each
/// offer rather than off the media type. The offers themselves are read by this crate's
/// one reader of an `Accept` header ([`super::kubernetes_openapi::offers`]), which is
/// also what negotiates the encoding of a published document: an offer the client states
/// it does NOT accept (`q=0`) asks for nothing.
///
/// Only the group and version this server serves a table under are read as such an ask
/// ([`TABLE_API_VERSION`]); an offer naming another one asks for a representation this
/// server does not have, and the read is answered with the object the client also
/// offered to read.
#[must_use]
pub fn asked_for_table(accept: Option<&str>) -> bool {
    let Some(accept) = accept else {
        return false;
    };
    super::kubernetes_openapi::offers(accept).any(|offered| {
        offered.quality() > 0.0
            && offered
                .parameter(AS_PARAMETER)
                .is_some_and(|asked| asked.eq_ignore_ascii_case(TABLE_KIND))
            && offered
                .parameter(GROUP_PARAMETER)
                .is_none_or(|group| group.eq_ignore_ascii_case(table_group()))
            && offered
                .parameter(VERSION_PARAMETER)
                .is_none_or(|version| version.eq_ignore_ascii_case(table_version()))
    })
}

/// The group half of [`TABLE_API_VERSION`], which is what a client names under `g`.
fn table_group() -> &'static str {
    TABLE_API_VERSION
        .split_once('/')
        .map_or(TABLE_API_VERSION, |(group, _)| group)
}

/// The version half of it, which is what a client names under `v`.
fn table_version() -> &'static str {
    TABLE_API_VERSION
        .split_once('/')
        .map_or(TABLE_API_VERSION, |(_, version)| version)
}

/// The `Table` for `document` — one row per object of a collection, one row for a single
/// object — and `None` for a document that is not an object of the cluster at all
/// ([`NOT_PRINTED`], and anything with no `metadata`).
///
/// `query` is the read's own, which is where a client asks for the whole object on each
/// row rather than for its metadata; `now` is the instant the answer is written at, which
/// is what every `Age` cell is measured against.
#[must_use]
pub fn table_of(document: &Value, query: Option<&str>, now: SystemTime) -> Option<Value> {
    let kind = document.get("kind").and_then(Value::as_str)?;
    if NOT_PRINTED.contains(&kind) {
        return None;
    }
    let whole_object = ::service_common::query_parameter(query.unwrap_or_default(), INCLUDE_OBJECT_PARAMETER)
        .is_some_and(|asked| asked.eq_ignore_ascii_case(INCLUDE_OBJECT_OBJECT));
    let (printed_kind, objects): (&str, Vec<&Value>) = match item_kind(document) {
        Some(item) => (
            item,
            document
                .get("items")
                .and_then(Value::as_array)
                .map(|items| items.iter().collect())
                .unwrap_or_default(),
        ),
        None => {
            document.get("metadata")?;
            (kind, vec![document])
        }
    };
    let columns = columns_for(printed_kind);
    let rows: Vec<Value> = objects
        .iter()
        .map(|object| {
            json!({
                "cells": cells_for(printed_kind, object, now),
                "object": row_object(object, whole_object),
            })
        })
        .collect();
    let mut table = json!({
        "kind": TABLE_KIND,
        "apiVersion": TABLE_API_VERSION,
        "columnDefinitions": columns.iter().map(|column| column.to_json()).collect::<Vec<_>>(),
        "rows": rows,
    });
    // The table stands WHERE IN THE STORE'S HISTORY the read it answers stands, and
    // carries the chunk token that read carries: a client paging a collection as a table
    // resumes from exactly those members, so a table that dropped them would leave it
    // with no way to ask for the rest.
    if let Some(metadata) = carried_metadata(document) {
        table["metadata"] = metadata;
    }
    Some(table)
}

/// The members of the read's own `metadata` a table carries: the revision it was read at
/// and the chunk token it stopped at, and `None` when the read carries neither.
fn carried_metadata(document: &Value) -> Option<Value> {
    let metadata = document.get("metadata")?.as_object()?;
    let mut carried = ::serde_json::Map::new();
    for name in ["resourceVersion", "continue", "remainingItemCount"] {
        if let Some(value) = metadata.get(name) {
            carried.insert(name.to_string(), value.clone());
        }
    }
    (!carried.is_empty()).then(|| Value::Object(carried))
}

/// The object a row carries: the whole object when the client asked for it, else the
/// metadata of it, which is what a client printing a table needs to address the row's
/// object and all it asks for by default.
fn row_object(object: &Value, whole_object: bool) -> Value {
    if whole_object {
        return (*object).clone();
    }
    json!({
        "kind": PARTIAL_OBJECT_METADATA_KIND,
        "apiVersion": TABLE_API_VERSION,
        "metadata": object.get("metadata").cloned().unwrap_or_else(|| json!({})),
    })
}

/// One member of `object`, addressed by the path to it.
fn member<'object>(object: &'object Value, path: &[&str]) -> Option<&'object Value> {
    let mut reached = object;
    for name in path {
        reached = reached.get(name)?;
    }
    Some(reached)
}

/// The text at `path`, and `""` where the object says nothing.
fn text<'object>(object: &'object Value, path: &[&str]) -> &'object str {
    member(object, path)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// The text at `path`, and [`NONE`] where the object says nothing — what the API server
/// prints in a cell for a member an object does not carry.
fn text_or_none<'object>(object: &'object Value, path: &[&str]) -> &'object str {
    let text = text(object, path);
    if text.is_empty() {
        NONE
    } else {
        text
    }
}

/// The whole number at `path`, and `0` where the object says nothing.
fn number(object: &Value, path: &[&str]) -> i64 {
    member(object, path).and_then(Value::as_i64).unwrap_or(0)
}

/// The list at `path`, and an empty one where the object carries none.
fn list<'object>(object: &'object Value, path: &[&str]) -> &'object [Value] {
    member(object, path)
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

/// How many entries the map at `path` holds.
fn entries(object: &Value, path: &[&str]) -> i64 {
    member(object, path)
        .and_then(Value::as_object)
        .map_or(0, |map| i64::try_from(map.len()).unwrap_or(i64::MAX))
}

/// The instant `stamped` names, and `None` for a member that is absent or is not the
/// RFC-3339 instant every Kubernetes timestamp is written as.
///
/// Parsed by `aws-smithy-types`, the same parser the wire layer uses, rather than by
/// hand-rolled calendar arithmetic. The offset it answers is SIGNED — an instant before
/// the epoch is a negative one — so an instant before 1970 stays in the past rather than
/// being mirrored into the future, which would print as no span at all.
fn instant(stamped: &str) -> Option<SystemTime> {
    let parsed = ::aws_smithy_types::DateTime::from_str(
        stamped,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .ok()?;
    let seconds = parsed.secs();
    let span = Duration::from_secs(seconds.unsigned_abs());
    if seconds < 0 {
        return SystemTime::UNIX_EPOCH.checked_sub(span);
    }
    SystemTime::UNIX_EPOCH.checked_add(span)
}

/// How long ago the instant `stamped` names was, as the API server prints a span: the
/// `AGE` of an object, and the `LAST SEEN` of an event.
///
/// `<unknown>` for a member an object does not carry, which is what the server prints
/// for an object with no timestamp at all.
fn since(stamped: &str, now: SystemTime) -> String {
    let Some(at) = instant(stamped) else {
        return "<unknown>".to_string();
    };
    human_duration(now.duration_since(at).unwrap_or_default())
}

/// A span as the Kubernetes API server prints one, to the precision the span itself
/// deserves: seconds for the first minute, then minutes, then hours, then days, then
/// years — each with the next unit down while there are few enough of the larger one for
/// it to matter.
///
/// The thresholds are the ones the server's own duration formatting uses, so a span this
/// renders reads exactly as the same span does against a stock cluster.
#[must_use]
pub fn human_duration(span: Duration) -> String {
    let seconds = span.as_secs();
    if seconds < 60 {
        return format!("{seconds}s");
    }
    let minutes = seconds / 60;
    if minutes < 10 {
        let rest = seconds % 60;
        return if rest == 0 {
            format!("{minutes}m")
        } else {
            format!("{minutes}m{rest}s")
        };
    }
    if minutes < 60 * 3 {
        return format!("{minutes}m");
    }
    let hours = seconds / 3_600;
    if hours < 8 {
        let rest = minutes % 60;
        return if rest == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h{rest}m")
        };
    }
    if hours < 48 {
        return format!("{hours}h");
    }
    let days = hours / 24;
    if hours < 24 * 8 {
        let rest = hours % 24;
        return if rest == 0 {
            format!("{days}d")
        } else {
            format!("{days}d{rest}h")
        };
    }
    if hours < 24 * 365 * 2 {
        return format!("{days}d");
    }
    let years = days / 365;
    if hours < 24 * 365 * 8 {
        let rest = days % 365;
        return if rest == 0 {
            format!("{years}y")
        } else {
            format!("{years}y{rest}d")
        };
    }
    format!("{years}y")
}

/// The `Age` cell of `object`: how long ago it was created.
fn age(object: &Value, now: SystemTime) -> Value {
    json!(since(text(object, &["metadata", "creationTimestamp"]), now))
}

/// The columns the API server prints `kind` with.
#[must_use]
pub fn columns_for(kind: &str) -> &'static [Column] {
    match kind {
        "Node" => NODE_COLUMNS,
        "Pod" => POD_COLUMNS,
        "Namespace" => NAMESPACE_COLUMNS,
        "Service" => SERVICE_COLUMNS,
        "Endpoints" => ENDPOINTS_COLUMNS,
        "EndpointSlice" => ENDPOINT_SLICE_COLUMNS,
        "ConfigMap" => CONFIG_MAP_COLUMNS,
        "Secret" => SECRET_COLUMNS,
        "ServiceAccount" => SERVICE_ACCOUNT_COLUMNS,
        "Event" => EVENT_COLUMNS,
        "PersistentVolumeClaim" => PERSISTENT_VOLUME_CLAIM_COLUMNS,
        "PersistentVolume" => PERSISTENT_VOLUME_COLUMNS,
        "StorageClass" => STORAGE_CLASS_COLUMNS,
        "CustomResourceDefinition" => CUSTOM_RESOURCE_DEFINITION_COLUMNS,
        "Deployment" => DEPLOYMENT_COLUMNS,
        "ReplicaSet" => REPLICA_SET_COLUMNS,
        "DaemonSet" => DAEMON_SET_COLUMNS,
        "StatefulSet" => STATEFUL_SET_COLUMNS,
        "Job" => JOB_COLUMNS,
        _ => FALLBACK_COLUMNS,
    }
}

/// The cells `object` is printed in those columns, in the same order.
fn cells_for(kind: &str, object: &Value, now: SystemTime) -> Vec<Value> {
    let name = json!(text(object, &["metadata", "name"]));
    match kind {
        "Node" => vec![
            name,
            json!(node_status(object)),
            json!(node_roles(object)),
            age(object, now),
            json!(text_or_none(object, &["status", "nodeInfo", "kubeletVersion"])),
            json!(node_address(object, "InternalIP")),
            json!(node_address(object, "ExternalIP")),
            json!(text_or_none(object, &["status", "nodeInfo", "osImage"])),
            json!(text_or_none(object, &["status", "nodeInfo", "kernelVersion"])),
            json!(text_or_none(
                object,
                &["status", "nodeInfo", "containerRuntimeVersion"]
            )),
        ],
        "Pod" => vec![
            name,
            json!(pod_ready(object)),
            json!(pod_status(object)),
            json!(pod_restarts(object)),
            age(object, now),
            json!(text_or_none(object, &["status", "podIP"])),
            json!(text_or_none(object, &["spec", "nodeName"])),
            json!(text_or_none(object, &["status", "nominatedNodeName"])),
            json!(NONE),
        ],
        "Namespace" => vec![
            name,
            json!(text_or_none(object, &["status", "phase"])),
            age(object, now),
        ],
        "Service" => vec![
            name,
            json!(text_or_none(object, &["spec", "type"])),
            json!(text_or_none(object, &["spec", "clusterIP"])),
            json!(service_external_address(object)),
            json!(service_ports(object)),
            age(object, now),
            json!(selector(object, &["spec", "selector"])),
        ],
        "Endpoints" => vec![name, json!(endpoint_addresses(object)), age(object, now)],
        "EndpointSlice" => vec![
            name,
            json!(text_or_none(object, &["addressType"])),
            json!(slice_ports(object)),
            json!(slice_endpoints(object)),
            age(object, now),
        ],
        "ConfigMap" => vec![
            name,
            json!(entries(object, &["data"]) + entries(object, &["binaryData"])),
            age(object, now),
        ],
        "Secret" => vec![
            name,
            json!(text_or_none(object, &["type"])),
            json!(entries(object, &["data"]) + entries(object, &["stringData"])),
            age(object, now),
        ],
        "ServiceAccount" => vec![
            name,
            json!(list(object, &["secrets"]).len()),
            age(object, now),
        ],
        "Event" => vec![
            json!(event_last_seen(object, now)),
            json!(text_or_none(object, &["type"])),
            json!(text_or_none(object, &["reason"])),
            json!(event_object(object)),
            json!(text(object, &["message"])),
            json!(text(object, &["involvedObject", "fieldPath"])),
            json!(event_source(object)),
            json!(since(text(object, &["firstTimestamp"]), now)),
            json!(number(object, &["count"])),
            name,
        ],
        "PersistentVolumeClaim" => vec![
            name,
            json!(text_or_none(object, &["status", "phase"])),
            json!(text_or_none(object, &["spec", "volumeName"])),
            json!(text_or_none(object, &["status", "capacity", "storage"])),
            json!(access_modes(object, &["spec", "accessModes"])),
            json!(text_or_none(object, &["spec", "storageClassName"])),
            age(object, now),
            json!(text_or_none(object, &["spec", "volumeMode"])),
        ],
        "PersistentVolume" => vec![
            name,
            json!(text_or_none(object, &["spec", "capacity", "storage"])),
            json!(access_modes(object, &["spec", "accessModes"])),
            json!(text_or_none(
                object,
                &["spec", "persistentVolumeReclaimPolicy"]
            )),
            json!(text_or_none(object, &["status", "phase"])),
            json!(claim_reference(object)),
            json!(text_or_none(object, &["spec", "storageClassName"])),
            json!(text(object, &["status", "reason"])),
            age(object, now),
            json!(text_or_none(object, &["spec", "volumeMode"])),
        ],
        "StorageClass" => vec![
            name,
            json!(text_or_none(object, &["provisioner"])),
            json!(text_or_none(object, &["reclaimPolicy"])),
            json!(text_or_none(object, &["volumeBindingMode"])),
            json!(member(object, &["allowVolumeExpansion"])
                .and_then(Value::as_bool)
                .unwrap_or(false)),
            age(object, now),
        ],
        "Deployment" => vec![
            name,
            json!(ready_of(object, &["status", "readyReplicas"], &["spec", "replicas"])),
            json!(number(object, &["status", "updatedReplicas"])),
            json!(number(object, &["status", "availableReplicas"])),
            age(object, now),
            json!(container_names(object)),
            json!(container_images(object)),
            json!(selector(object, &["spec", "selector", "matchLabels"])),
        ],
        "ReplicaSet" => vec![
            name,
            json!(number(object, &["spec", "replicas"])),
            json!(number(object, &["status", "replicas"])),
            json!(number(object, &["status", "readyReplicas"])),
            age(object, now),
            json!(container_names(object)),
            json!(container_images(object)),
            json!(selector(object, &["spec", "selector", "matchLabels"])),
        ],
        "DaemonSet" => vec![
            name,
            json!(number(object, &["status", "desiredNumberScheduled"])),
            json!(number(object, &["status", "currentNumberScheduled"])),
            json!(number(object, &["status", "numberReady"])),
            json!(number(object, &["status", "updatedNumberScheduled"])),
            json!(number(object, &["status", "numberAvailable"])),
            json!(selector(object, &["spec", "template", "spec", "nodeSelector"])),
            age(object, now),
            json!(container_names(object)),
            json!(container_images(object)),
            json!(selector(object, &["spec", "selector", "matchLabels"])),
        ],
        "StatefulSet" => vec![
            name,
            json!(ready_of(object, &["status", "readyReplicas"], &["spec", "replicas"])),
            age(object, now),
            json!(container_names(object)),
            json!(container_images(object)),
        ],
        "Job" => vec![
            name,
            json!(job_status(object)),
            json!(ready_of(
                object,
                &["status", "succeeded"],
                &["spec", "completions"]
            )),
            json!(job_duration(object, now)),
            age(object, now),
            json!(container_names(object)),
            json!(container_images(object)),
            json!(selector(object, &["spec", "selector", "matchLabels"])),
        ],
        "CustomResourceDefinition" => vec![
            name,
            json!(text(object, &["metadata", "creationTimestamp"])),
        ],
        _ => vec![name, age(object, now)],
    }
}

/// The columns every other kind is printed with: the two members every object carries.
const FALLBACK_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Age", "string"),
];

/// A CustomResourceDefinition is printed by its name and the instant it was created,
/// which is what the apiextensions printer prints for one.
const CUSTOM_RESOURCE_DEFINITION_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Created At", "date"),
];

const NODE_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Status", "string"),
    Column::shown("Roles", "string"),
    Column::shown("Age", "string"),
    Column::shown("Version", "string"),
    Column::wide("Internal-IP", "string"),
    Column::wide("External-IP", "string"),
    Column::wide("OS-Image", "string"),
    Column::wide("Kernel-Version", "string"),
    Column::wide("Container-Runtime", "string"),
];

const POD_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Ready", "string"),
    Column::shown("Status", "string"),
    Column::shown("Restarts", "string"),
    Column::shown("Age", "string"),
    Column::wide("IP", "string"),
    Column::wide("Node", "string"),
    Column::wide("Nominated Node", "string"),
    Column::wide("Readiness Gates", "string"),
];

const NAMESPACE_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Status", "string"),
    Column::shown("Age", "string"),
];

const SERVICE_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Type", "string"),
    Column::shown("Cluster-IP", "string"),
    Column::shown("External-IP", "string"),
    Column::shown("Port(s)", "string"),
    Column::shown("Age", "string"),
    Column::wide("Selector", "string"),
];

const ENDPOINTS_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Endpoints", "string"),
    Column::shown("Age", "string"),
];

const ENDPOINT_SLICE_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("AddressType", "string"),
    Column::shown("Ports", "string"),
    Column::shown("Endpoints", "string"),
    Column::shown("Age", "string"),
];

const CONFIG_MAP_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Data", "integer"),
    Column::shown("Age", "string"),
];

const SECRET_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Type", "string"),
    Column::shown("Data", "integer"),
    Column::shown("Age", "string"),
];

const SERVICE_ACCOUNT_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Secrets", "integer"),
    Column::shown("Age", "string"),
];

const EVENT_COLUMNS: &[Column] = &[
    Column::shown("Last Seen", "string"),
    Column::shown("Type", "string"),
    Column::shown("Reason", "string"),
    Column::shown("Object", "string"),
    Column::shown("Message", "string"),
    Column::wide("Subobject", "string"),
    Column::wide("Source", "string"),
    Column::wide("First Seen", "string"),
    Column::wide("Count", "integer"),
    Column::wide("Name", "string"),
];

const PERSISTENT_VOLUME_CLAIM_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Status", "string"),
    Column::shown("Volume", "string"),
    Column::shown("Capacity", "string"),
    Column::shown("Access Modes", "string"),
    Column::shown("Storageclass", "string"),
    Column::shown("Age", "string"),
    Column::wide("Volumemode", "string"),
];

const PERSISTENT_VOLUME_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Capacity", "string"),
    Column::shown("Access Modes", "string"),
    Column::shown("Reclaim Policy", "string"),
    Column::shown("Status", "string"),
    Column::shown("Claim", "string"),
    Column::shown("Storageclass", "string"),
    Column::shown("Reason", "string"),
    Column::shown("Age", "string"),
    Column::wide("Volumemode", "string"),
];

const STORAGE_CLASS_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Provisioner", "string"),
    Column::shown("Reclaimpolicy", "string"),
    Column::shown("Volumebindingmode", "string"),
    Column::shown("Allowvolumeexpansion", "boolean"),
    Column::shown("Age", "string"),
];

const DEPLOYMENT_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Ready", "string"),
    Column::shown("Up-to-date", "string"),
    Column::shown("Available", "string"),
    Column::shown("Age", "string"),
    Column::wide("Containers", "string"),
    Column::wide("Images", "string"),
    Column::wide("Selector", "string"),
];

const REPLICA_SET_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Desired", "string"),
    Column::shown("Current", "string"),
    Column::shown("Ready", "string"),
    Column::shown("Age", "string"),
    Column::wide("Containers", "string"),
    Column::wide("Images", "string"),
    Column::wide("Selector", "string"),
];

const DAEMON_SET_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Desired", "string"),
    Column::shown("Current", "string"),
    Column::shown("Ready", "string"),
    Column::shown("Up-to-date", "string"),
    Column::shown("Available", "string"),
    Column::shown("Node Selector", "string"),
    Column::shown("Age", "string"),
    Column::wide("Containers", "string"),
    Column::wide("Images", "string"),
    Column::wide("Selector", "string"),
];

const STATEFUL_SET_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Ready", "string"),
    Column::shown("Age", "string"),
    Column::wide("Containers", "string"),
    Column::wide("Images", "string"),
];

const JOB_COLUMNS: &[Column] = &[
    Column::shown("Name", "string"),
    Column::shown("Status", "string"),
    Column::shown("Completions", "string"),
    Column::shown("Duration", "string"),
    Column::shown("Age", "string"),
    Column::wide("Containers", "string"),
    Column::wide("Images", "string"),
    Column::wide("Selector", "string"),
];

/// A node's `STATUS`: whether its kubelet posts a `Ready` condition, and whether the
/// node was marked as taking no new pods.
fn node_status(object: &Value) -> String {
    let conditions = list(object, &["status", "conditions"]);
    let ready = conditions
        .iter()
        .find(|condition| text(condition, &["type"]) == "Ready");
    let mut status = match ready {
        Some(condition) if text(condition, &["status"]) == "True" => "Ready",
        Some(_) => "NotReady",
        None => "Unknown",
    }
    .to_string();
    if member(object, &["spec", "unschedulable"])
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        status.push_str(",SchedulingDisabled");
    }
    status
}

/// A node's `ROLES`: the roles its labels give it, which is where a client reads what a
/// node is for.
fn node_roles(object: &Value) -> String {
    /// The label prefix a node's role is written under, and the single label an older
    /// client writes one under.
    const ROLE_PREFIX: &str = "node-role.kubernetes.io/";
    const ROLE_LABEL: &str = "kubernetes.io/role";

    let Some(labels) = member(object, &["metadata", "labels"]).and_then(Value::as_object) else {
        return NONE.to_string();
    };
    let mut roles: Vec<String> = labels
        .iter()
        .filter_map(|(key, value)| {
            if let Some(role) = key.strip_prefix(ROLE_PREFIX) {
                return (!role.is_empty()).then(|| role.to_string());
            }
            (key == ROLE_LABEL)
                .then(|| value.as_str().map(str::to_string))
                .flatten()
        })
        .collect();
    roles.sort_unstable();
    roles.dedup();
    if roles.is_empty() {
        return NONE.to_string();
    }
    roles.join(",")
}

/// One address of a node, by the type it is published under.
fn node_address(object: &Value, kind: &str) -> String {
    list(object, &["status", "addresses"])
        .iter()
        .find(|address| text(address, &["type"]) == kind)
        .map(|address| text(address, &["address"]).to_string())
        .filter(|address| !address.is_empty())
        .unwrap_or_else(|| NONE.to_string())
}

/// A pod's `READY`: how many of its containers report themselves ready, out of how many
/// it declares.
fn pod_ready(object: &Value) -> String {
    let statuses = list(object, &["status", "containerStatuses"]);
    let ready = statuses
        .iter()
        .filter(|status| {
            member(status, &["ready"])
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .count();
    let declared = list(object, &["spec", "containers"]).len();
    format!("{ready}/{declared}")
}

/// A pod's `STATUS`: what the pod itself reports, overridden by what its containers are
/// doing — a container waiting on something reports what it is waiting on, and one that
/// has finished reports why it finished, which is how `Completed` and an image-pull
/// failure reach this column.
fn pod_status(object: &Value) -> String {
    let mut reason = text(object, &["status", "phase"]).to_string();
    let stated = text(object, &["status", "reason"]);
    if !stated.is_empty() {
        reason = stated.to_string();
    }
    let mut running = false;
    for status in list(object, &["status", "containerStatuses"]) {
        let waiting = text(status, &["state", "waiting", "reason"]);
        let terminated = text(status, &["state", "terminated", "reason"]);
        if !waiting.is_empty() {
            reason = waiting.to_string();
        } else if !terminated.is_empty() {
            reason = terminated.to_string();
        } else if member(status, &["state", "running"]).is_some() {
            running = member(status, &["ready"])
                .and_then(Value::as_bool)
                .unwrap_or(false);
        }
    }
    // A container that has finished and been started again leaves `Completed` behind
    // while the pod is running, which the server reports as what the pod IS.
    if reason == "Completed" && running {
        reason = "Running".to_string();
    }
    // An object with a deletion timestamp is on its way out, which is what the server
    // reports for it until it is gone — unless it has already reached a phase it cannot
    // leave.
    let terminal = reason == "Succeeded" || reason == "Failed" || reason == "Completed";
    if member(object, &["metadata", "deletionTimestamp"]).is_some() && !terminal {
        reason = "Terminating".to_string();
    }
    if reason.is_empty() {
        reason = "Unknown".to_string();
    }
    reason
}

/// A pod's `RESTARTS`: how many times its containers have been started again.
///
/// Counted with a saturating sum: the counts come out of an object a client supplied, so
/// absurd ones print as a number rather than overflowing the cell.
fn pod_restarts(object: &Value) -> String {
    let restarts = list(object, &["status", "containerStatuses"])
        .iter()
        .fold(0_i64, |total, status| {
            total.saturating_add(number(status, &["restartCount"]))
        });
    restarts.to_string()
}

/// The address a Service is reached at from OUTSIDE the cluster, which only some kinds of
/// Service have.
fn service_external_address(object: &Value) -> String {
    let kind = text(object, &["spec", "type"]);
    if kind == "ExternalName" {
        return text_or_none(object, &["spec", "externalName"]).to_string();
    }
    let mut addresses: Vec<String> = list(object, &["status", "loadBalancer", "ingress"])
        .iter()
        .map(|ingress| {
            let ip = text(ingress, &["ip"]);
            if ip.is_empty() {
                text(ingress, &["hostname"]).to_string()
            } else {
                ip.to_string()
            }
        })
        .filter(|address| !address.is_empty())
        .collect();
    addresses.extend(
        list(object, &["spec", "externalIPs"])
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string),
    );
    if addresses.is_empty() {
        // A load balancer that has not been given an address yet is still waiting for
        // one, which is what the server reports until it has it.
        return if kind == "LoadBalancer" {
            "<pending>".to_string()
        } else {
            NONE.to_string()
        };
    }
    addresses.join(",")
}

/// A Service's `PORT(S)`: the port each of its ports is reached at, with the node port
/// beside it for a Service that is published on one.
fn service_ports(object: &Value) -> String {
    let kind = text(object, &["spec", "type"]);
    let published = kind == "NodePort" || kind == "LoadBalancer";
    let ports: Vec<String> = list(object, &["spec", "ports"])
        .iter()
        .map(|port| {
            let number = number(port, &["port"]);
            let protocol = text(port, &["protocol"]);
            let node_port = self::number(port, &["nodePort"]);
            if published && node_port != 0 {
                format!("{number}:{node_port}/{protocol}")
            } else {
                format!("{number}/{protocol}")
            }
        })
        .collect();
    if ports.is_empty() {
        return NONE.to_string();
    }
    ports.join(",")
}

/// How many addresses one cell of a collection of them names before the rest are counted
/// rather than listed, as the API server prints them.
const ADDRESSES_PRINTED: usize = 3;

/// A collection of addresses as one cell: the `shown` few of the `total` there are, and
/// how many more that leaves.
///
/// `shown` is what a cell NAMES and `total` how many there are, counted rather than
/// collected: the remainder is arithmetic, so nothing is built for an address the cell
/// does not print ([`endpoint_addresses`]).
fn listed_addresses(shown: &[String], total: usize) -> String {
    if total == 0 {
        return NONE.to_string();
    }
    let mut cell = shown.join(",");
    let more = total.saturating_sub(shown.len());
    if more > 0 {
        cell.push_str(&format!(" + {more} more..."));
    }
    cell
}

/// An `Endpoints` object's `ENDPOINTS`: the `address:port` pairs behind the Service.
///
/// A subset's pairs are its addresses TIMES its ports, so only the few the cell names are
/// ever built and the rest are counted: an object naming many of each is a cell, not a
/// cross-product in memory.
fn endpoint_addresses(object: &Value) -> String {
    let mut shown: Vec<String> = Vec::new();
    let mut total: usize = 0;
    for subset in list(object, &["subsets"]) {
        let addresses = list(subset, &["addresses"]);
        let ports = list(subset, &["ports"]);
        total = total.saturating_add(addresses.len().saturating_mul(ports.len()));
        for address in addresses {
            if shown.len() >= ADDRESSES_PRINTED {
                break;
            }
            let ip = text(address, &["ip"]);
            for port in ports {
                if shown.len() >= ADDRESSES_PRINTED {
                    break;
                }
                shown.push(format!("{ip}:{}", number(port, &["port"])));
            }
        }
    }
    listed_addresses(&shown, total)
}

/// An `EndpointSlice`'s `PORTS`.
fn slice_ports(object: &Value) -> String {
    let ports: Vec<String> = list(object, &["ports"])
        .iter()
        .map(|port| {
            member(port, &["port"])
                .and_then(Value::as_i64)
                .map_or_else(|| "<unset>".to_string(), |number| number.to_string())
        })
        .collect();
    if ports.is_empty() {
        return NONE.to_string();
    }
    ports.join(",")
}

/// An `EndpointSlice`'s `ENDPOINTS`, the few it names and the rest counted for the same
/// reason ([`endpoint_addresses`]).
fn slice_endpoints(object: &Value) -> String {
    let mut shown: Vec<String> = Vec::new();
    let mut total: usize = 0;
    for endpoint in list(object, &["endpoints"]) {
        let addresses = list(endpoint, &["addresses"]);
        total = total.saturating_add(addresses.iter().filter(|address| address.is_string()).count());
        for address in addresses.iter().filter_map(Value::as_str) {
            if shown.len() >= ADDRESSES_PRINTED {
                break;
            }
            shown.push(address.to_string());
        }
    }
    listed_addresses(&shown, total)
}

/// The `LAST SEEN` of an event: how long ago it last happened.
fn event_last_seen(object: &Value, now: SystemTime) -> String {
    let last = text(object, &["lastTimestamp"]);
    if last.is_empty() {
        let seen = text(object, &["eventTime"]);
        let stamped = if seen.is_empty() {
            text(object, &["firstTimestamp"])
        } else {
            seen
        };
        return since(stamped, now);
    }
    since(last, now)
}

/// The `OBJECT` an event is about: its kind and name, as the server prints the pair.
fn event_object(object: &Value) -> String {
    let kind = text(object, &["involvedObject", "kind"]).to_ascii_lowercase();
    let name = text(object, &["involvedObject", "name"]);
    if kind.is_empty() {
        return name.to_string();
    }
    format!("{kind}/{name}")
}

/// The `SOURCE` of an event: the component that recorded it, and the node it ran on.
fn event_source(object: &Value) -> String {
    let component = text(object, &["source", "component"]);
    let host = text(object, &["source", "host"]);
    match (component.is_empty(), host.is_empty()) {
        (true, true) => text(object, &["reportingComponent"]).to_string(),
        (false, true) => component.to_string(),
        (true, false) => host.to_string(),
        (false, false) => format!("{component}, {host}"),
    }
}

/// The access modes at `path`, in the short form the API server prints them in.
fn access_modes(object: &Value, path: &[&str]) -> String {
    /// The short form of each access mode, as the server prints it.
    const SHORT_FORMS: &[(&str, &str)] = &[
        ("ReadWriteOnce", "RWO"),
        ("ReadOnlyMany", "ROX"),
        ("ReadWriteMany", "RWX"),
        ("ReadWriteOncePod", "RWOP"),
    ];

    let modes: Vec<String> = list(object, path)
        .iter()
        .filter_map(Value::as_str)
        .map(|mode| {
            SHORT_FORMS
                .iter()
                .find(|(long, _)| *long == mode)
                .map_or_else(|| mode.to_string(), |(_, short)| (*short).to_string())
        })
        .collect();
    if modes.is_empty() {
        return NONE.to_string();
    }
    modes.join(",")
}

/// The claim a persistent volume is bound to, as `namespace/name`.
fn claim_reference(object: &Value) -> String {
    let namespace = text(object, &["spec", "claimRef", "namespace"]);
    let name = text(object, &["spec", "claimRef", "name"]);
    if name.is_empty() {
        return String::new();
    }
    format!("{namespace}/{name}")
}

/// A `READY`-style cell: how many of the declared replicas are there.
fn ready_of(object: &Value, ready: &[&str], declared: &[&str]) -> String {
    format!("{}/{}", number(object, ready), number(object, declared))
}

/// The containers a workload's template declares, named.
fn container_names(object: &Value) -> String {
    joined(object, "name")
}

/// The images those containers run.
fn container_images(object: &Value) -> String {
    joined(object, "image")
}

/// One member of every container of a workload's template, joined as the server prints
/// them.
fn joined(object: &Value, name: &str) -> String {
    let values: Vec<String> = list(object, &["spec", "template", "spec", "containers"])
        .iter()
        .map(|container| text(container, &[name]).to_string())
        .filter(|value| !value.is_empty())
        .collect();
    if values.is_empty() {
        return NONE.to_string();
    }
    values.join(",")
}

/// A label set as one cell, in the `key=value` form the server prints a selector in.
fn selector(object: &Value, path: &[&str]) -> String {
    let Some(labels) = member(object, path).and_then(Value::as_object) else {
        return NONE.to_string();
    };
    if labels.is_empty() {
        return NONE.to_string();
    }
    labels
        .iter()
        .map(|(key, value)| format!("{key}={}", value.as_str().unwrap_or_default()))
        .collect::<Vec<_>>()
        .join(",")
}

/// A job's `STATUS`: whether it has completed, failed, been suspended, or is still
/// running.
fn job_status(object: &Value) -> String {
    for condition in list(object, &["status", "conditions"]) {
        if text(condition, &["status"]) != "True" {
            continue;
        }
        match text(condition, &["type"]) {
            "Complete" => return "Complete".to_string(),
            "Failed" => return "Failed".to_string(),
            "Suspended" => return "Suspended".to_string(),
            _ => {}
        }
    }
    "Running".to_string()
}

/// A job's `DURATION`: how long it has been running, or how long it ran for.
fn job_duration(object: &Value, now: SystemTime) -> String {
    let Some(started) = instant(text(object, &["status", "startTime"])) else {
        return NONE.to_string();
    };
    let ended = instant(text(object, &["status", "completionTime"])).unwrap_or(now);
    human_duration(ended.duration_since(started).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a client asks for the table representation as a parameter on a media type it
    /// can read, and only the group and version this server serves one under is such an
    /// ask.
    #[test]
    fn the_accept_header_decides_whether_a_table_was_asked_for() {
        let rows: &[(&str, bool)] = &[
            (
                "application/json;as=Table;v=v1;g=meta.k8s.io,application/json",
                true,
            ),
            (
                "application/json;as=Table;v=v1;g=meta.k8s.io;q=1.0",
                true,
            ),
            ("application/json;as=table;v=v1;g=meta.k8s.io", true),
            ("application/json", false),
            ("", false),
            ("application/json;as=Table;v=v1;g=example.com", false),
            ("application/json;as=Table;v=v2;g=meta.k8s.io", false),
            (
                "application/json;as=PartialObjectMetadata;v=v1;g=meta.k8s.io",
                false,
            ),
            ("application/json;as=Table;v=v1;g=meta.k8s.io;q=0", false),
        ];
        for (accept, expected) in rows {
            let actual = asked_for_table(Some(accept));
            assert_eq!(
                actual, *expected,
                "case {accept:?}: expected asked_for_table to be {expected}, got {actual}"
            );
        }
        assert!(
            !asked_for_table(None),
            "case None: a request that states no Accept asks for no table"
        );
    }

    /// RULE: a span is printed to the precision it deserves, at the thresholds the API
    /// server's own duration formatting uses — each bound and one past it.
    #[test]
    fn a_span_is_printed_the_way_the_api_server_prints_one() {
        let rows: &[(u64, &str)] = &[
            (0, "0s"),
            (3, "3s"),
            (59, "59s"),
            (60, "1m"),
            (61, "1m1s"),
            (9 * 60 + 59, "9m59s"),
            (10 * 60, "10m"),
            (179 * 60, "179m"),
            (180 * 60, "3h"),
            (3 * 3_600 + 61, "3h1m"),
            (8 * 3_600, "8h"),
            (47 * 3_600, "47h"),
            (48 * 3_600, "2d"),
            (49 * 3_600, "2d1h"),
            (8 * 24 * 3_600, "8d"),
            (365 * 2 * 24 * 3_600, "2y"),
            ((365 * 2 + 1) * 24 * 3_600, "2y1d"),
            (365 * 8 * 24 * 3_600, "8y"),
        ];
        for (seconds, expected) in rows {
            let actual = human_duration(Duration::from_secs(*seconds));
            assert_eq!(
                actual, *expected,
                "case {seconds}s: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a kind with no printer of its own is printed with the two members every
    /// object carries, and a kind with one is printed with its own columns.
    #[test]
    fn each_kind_is_printed_with_its_own_columns() {
        let rows: &[(&str, &[&str])] = &[
            ("Node", &["Name", "Status", "Roles", "Age", "Version"]),
            ("Pod", &["Name", "Ready", "Status", "Restarts", "Age"]),
            ("Namespace", &["Name", "Status", "Age"]),
            ("ConfigMap", &["Name", "Data", "Age"]),
            ("ResourceQuota", &["Name", "Age"]),
            ("TokenRequest", &["Name", "Age"]),
        ];
        for (kind, expected) in rows {
            let actual: Vec<&str> = columns_for(kind)
                .iter()
                .filter(|column| column.priority == 0)
                .map(|column| column.name)
                .collect();
            assert_eq!(
                &actual.as_slice(),
                expected,
                "case {kind:?}: expected the default columns {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a cell naming a collection of addresses names the first few of them and
    /// COUNTS the rest, so what it builds does not grow with what the object holds —
    /// including an `Endpoints` subset, whose pairs are its addresses times its ports.
    #[test]
    fn an_address_cell_names_a_few_and_counts_the_rest() {
        let addresses: Vec<Value> = (0..40)
            .map(|index| json!({ "ip": format!("10.0.0.{index}") }))
            .collect();
        let ports: Vec<Value> = (0..30)
            .map(|index| json!({ "port": 8_000 + index }))
            .collect();
        let endpoints = json!({
            "kind": "Endpoints",
            "metadata": { "name": "wide" },
            "subsets": [{ "addresses": addresses, "ports": ports }],
        });
        let actual = endpoint_addresses(&endpoints);
        assert_eq!(
            actual,
            "10.0.0.0:8000,10.0.0.0:8001,10.0.0.0:8002 + 1197 more...",
            "case {:?}: expected the first three pairs and the rest counted, got {actual:?}",
            "40 addresses on 30 ports"
        );

        let rows: &[(&str, Value, &str)] = &[
            (
                "no subset at all",
                json!({ "kind": "Endpoints", "metadata": { "name": "empty" } }),
                NONE,
            ),
            (
                "one pair",
                json!({
                    "kind": "Endpoints",
                    "metadata": { "name": "one" },
                    "subsets": [{ "addresses": [{ "ip": "10.0.0.1" }], "ports": [{ "port": 80 }] }],
                }),
                "10.0.0.1:80",
            ),
        ];
        for (case, object, expected) in rows {
            let actual = endpoint_addresses(object);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // An endpoint slice names its addresses the same way.
        let slice = json!({
            "kind": "EndpointSlice",
            "metadata": { "name": "wide" },
            "endpoints": (0..10)
                .map(|index| json!({ "addresses": [format!("10.1.0.{index}")] }))
                .collect::<Vec<_>>(),
        });
        let actual = slice_endpoints(&slice);
        assert_eq!(
            actual, "10.1.0.0,10.1.0.1,10.1.0.2 + 7 more...",
            "case {:?}: expected the first three addresses and the rest counted, got {actual:?}",
            "ten endpoints"
        );
    }

    /// RULE: a document that is not an object of the cluster is not printed at all.
    #[test]
    fn a_document_that_is_not_an_object_has_no_table() {
        let rows: &[(&str, Value)] = &[
            (
                "a refusal",
                json!({ "kind": "Status", "apiVersion": "v1", "status": "Failure" }),
            ),
            (
                "a discovery document",
                json!({ "kind": "APIResourceList", "resources": [] }),
            ),
            ("a document with no kind", json!({ "metadata": {} })),
            (
                "an object with no metadata",
                json!({ "kind": "Node", "status": {} }),
            ),
        ];
        for (case, document) in rows {
            let actual = table_of(document, None, SystemTime::UNIX_EPOCH);
            assert!(
                actual.is_none(),
                "case {case:?}: expected no table, got {actual:?}"
            );
        }
    }
}
