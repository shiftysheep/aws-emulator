// SPDX-License-Identifier: CC0-1.0

//! The ITEMS a change set carries: the entity one `ChangeSetOperation` names, and
//! the rules every item of a write has to satisfy.
//!
//! `ChangeSetOperation` is "One operation of a change set … `CreateChangeSet` takes
//! it as the operation to write, `ListChangeSetOperations` returns it, and
//! `UpdateChangeSet` takes it to name an operation to remove", so the rules live
//! beside the record rather than in the file of the one operation that writes them:
//! the operations that write items and the operations that read them back are not
//! the same ones.

use std::collections::{BTreeSet, HashMap};

use super::*;
use crate::ops::types::{
    AnyValue, ChangeSetOperation, DeleteOperation, EdgeIdentifier, Entity, PutOperation,
    UpdateOperation,
};

/// The `properties` key that carries a node's type: "A node requires `nodeType`."
pub const NODE_TYPE_PROPERTY: &str = "nodeType";

/// The `properties` key a node's name can be written under, which `PutOperation`
/// names beside `nodeType` as a key AWS Context "refuses … on an edge".
pub const NODE_NAME_PROPERTY: &str = "nodeName";

/// The `properties` key that carries an edge's type: "An edge requires `edgeType`",
/// which "with the two node IDs names the edge".
pub const EDGE_TYPE_PROPERTY: &str = "edgeType";

/// The one `edgeType` a caller may not write: "`edgeType` can't be `MAPPED_TO`,
/// which is reserved for the ontology links that AWS Context writes.
/// `CreateChangeSet` refuses it with `ValidationException`."
pub const RESERVED_EDGE_TYPE: &str = "MAPPED_TO";

/// The input member a refusal about one item names, which is the list the item came
/// in: `CreateChangeSet`'s `operations`.
const OPERATIONS_MEMBER: &str = "operations";

/// Why the operations a change set would carry cannot be written, or `None` when
/// they can.
///
/// `operations`' own doc: "The operations to write, each a `ChangeSetOperation`,
/// from 1 to 1,000. If the list is empty or names the same entity twice, the request
/// fails with `ValidationException`." The per-item rules are the ones the operation
/// shapes themselves state, so a request this admits is one every documented rule of
/// an item admits.
pub fn change_set_operations_rejection(
    operations: &[ChangeSetOperation],
) -> Option<ValidationException> {
    if operations.is_empty() {
        return Some(minimum_entries(OPERATIONS_MEMBER, 1, "CreateChangeSet"));
    }
    let mut named = BTreeSet::new();
    for (index, operation) in operations.iter().enumerate() {
        if let Some(refusal) = operation_rejection(index, operation) {
            return Some(refusal);
        }
        if !named.insert(operation_entity(index, operation)) {
            let path = item_path(index);
            return Some(field_validation(
                &path,
                format!(
                    "{path} names an entity that an earlier operation of this change set \
                     already names. A change set can name each node or edge once."
                ),
            ));
        }
    }
    None
}

/// The entity one operation of a change set names, as a value two items of the same
/// write can be compared by — which is what "names the same entity twice" is about.
///
/// A node and an edge are told apart by the member of `Entity` the item sets
/// ("exactly one of `nodeId` or `edgeId`"), and an edge by its endpoints together
/// with its type, because "An edge delete requires `edgeType`, which with the two
/// node IDs names the edge" — two edges between the same pair of nodes are two
/// entities when their types differ.
///
/// A put of a NODE names no entity at all: "A node needs no `entity`, and … AWS
/// Context builds a node's ID from its `nodeType` and identity properties … and
/// ignores any `entity.nodeId` that you send", which `ListChangeSetOperations`
/// reports as "a placeholder of the form `~operations/<index>`, which isn't the
/// node's ID in the agent context". A placeholder is per ITEM, so no two node puts
/// of one write name one entity.
pub fn operation_entity(index: usize, operation: &ChangeSetOperation) -> String {
    match operation {
        ChangeSetOperation::Put(put) => match put.entity.as_ref() {
            Some(Entity::edgeId(edge)) => edge_entity(edge, Some(&put.properties)),
            _ => format!("put#{index}"),
        },
        ChangeSetOperation::Update(update) => {
            entity_of(&update.entity, Some(&update.properties))
        }
        ChangeSetOperation::Delete(delete) => {
            entity_of(&delete.entity, delete.properties.as_ref())
        }
    }
}

/// The entity an item's `Entity` names, read with the properties that complete it.
fn entity_of(entity: &Entity, properties: Option<&HashMap<String, AnyValue>>) -> String {
    match entity {
        Entity::nodeId(node_id) => format!("node:{node_id}"),
        Entity::edgeId(edge) => edge_entity(edge, properties),
    }
}

/// An edge, by the pair of nodes it runs between and the type that names it with
/// them.
fn edge_entity(edge: &EdgeIdentifier, properties: Option<&HashMap<String, AnyValue>>) -> String {
    let edge_type = properties
        .and_then(|properties| property_text(properties, EDGE_TYPE_PROPERTY))
        .unwrap_or_default();
    format!("edge:{edge_type}:{}->{}", edge.from, edge.to)
}

/// Why ONE item of the write cannot be written, or `None` when it can.
fn operation_rejection(
    index: usize,
    operation: &ChangeSetOperation,
) -> Option<ValidationException> {
    match operation {
        ChangeSetOperation::Put(put) => put_rejection(index, put),
        ChangeSetOperation::Update(update) => update_rejection(index, update),
        ChangeSetOperation::Delete(delete) => delete_rejection(index, delete),
    }
}

/// A `put` "writes a node or edge in full", so the type that identifies what it
/// writes is required: "A node requires `nodeType`. An edge requires `edgeType`."
fn put_rejection(index: usize, put: &PutOperation) -> Option<ValidationException> {
    let field = format!("{}.put.properties", item_path(index));
    match put.entity.as_ref() {
        // "Names the edge to write in `entity.edgeId`. Required for an edge."
        Some(Entity::edgeId(_)) => {
            edge_properties_rejection(&field, Some(&put.properties), true)
        }
        _ => node_properties_rejection(&field, &put.properties, true),
    }
}

/// An `update` "Changes the properties of a node or edge", merging into what is
/// stored — "only the properties that you include change" — so neither type is
/// required of it. The keys it does carry "mean what they mean on `PutOperation`".
fn update_rejection(index: usize, update: &UpdateOperation) -> Option<ValidationException> {
    let field = format!("{}.update.properties", item_path(index));
    match &update.entity {
        Entity::edgeId(_) => {
            edge_properties_rejection(&field, Some(&update.properties), false)
        }
        Entity::nodeId(_) => node_properties_rejection(&field, &update.properties, false),
    }
}

/// A `delete` "Removes a node or edge": "An edge delete requires `edgeType`, which
/// with the two node IDs names the edge. A node delete ignores `properties` on
/// input", so a node delete is held to nothing its properties carry.
fn delete_rejection(index: usize, delete: &DeleteOperation) -> Option<ValidationException> {
    let field = format!("{}.delete.properties", item_path(index));
    match &delete.entity {
        Entity::edgeId(_) => {
            edge_properties_rejection(&field, delete.properties.as_ref(), true)
        }
        Entity::nodeId(_) => None,
    }
}

/// Why the properties written on an EDGE cannot be written, or `None`.
///
/// `PutOperation`'s own list: "An edge names its endpoints in `entity.edgeId` and
/// its type in `properties.edgeType` … AWS Context refuses `nodeType` and `nodeName`
/// on an edge", and `edgeType` "can't be `MAPPED_TO`".
fn edge_properties_rejection(
    field: &str,
    properties: Option<&HashMap<String, AnyValue>>,
    type_required: bool,
) -> Option<ValidationException> {
    for key in [NODE_TYPE_PROPERTY, NODE_NAME_PROPERTY] {
        if properties.is_some_and(|properties| properties.contains_key(key)) {
            return Some(field_validation(
                field,
                format!("An edge cannot carry the properties entry {key}."),
            ));
        }
    }
    if properties.and_then(|properties| property_text(properties, EDGE_TYPE_PROPERTY))
        == Some(RESERVED_EDGE_TYPE)
    {
        return Some(field_validation(
            field,
            format!(
                "The edgeType {RESERVED_EDGE_TYPE} is reserved for the ontology links that \
                 AWS Context writes."
            ),
        ));
    }
    let typed = properties.is_some_and(|properties| properties.contains_key(EDGE_TYPE_PROPERTY));
    (type_required && !typed).then(|| {
        field_validation(
            field,
            format!("An edge requires the properties entry {EDGE_TYPE_PROPERTY}."),
        )
    })
}

/// Why the properties written on a NODE cannot be written, or `None`.
///
/// From the same list: "A node needs no `entity`, and AWS Context refuses
/// `edgeType` on a node", while a node "requires `nodeType`".
fn node_properties_rejection(
    field: &str,
    properties: &HashMap<String, AnyValue>,
    type_required: bool,
) -> Option<ValidationException> {
    if properties.contains_key(EDGE_TYPE_PROPERTY) {
        return Some(field_validation(
            field,
            format!("A node cannot carry the properties entry {EDGE_TYPE_PROPERTY}."),
        ));
    }
    (type_required && !properties.contains_key(NODE_TYPE_PROPERTY)).then(|| {
        field_validation(
            field,
            format!("A node requires the properties entry {NODE_TYPE_PROPERTY}."),
        )
    })
}

/// The text a property carries, or `None` when the property is absent or holds a
/// value of another of `AnyValue`'s types ("the member that is set determines the
/// value's type").
fn property_text<'a>(properties: &'a HashMap<String, AnyValue>, key: &str) -> Option<&'a str> {
    match properties.get(key) {
        Some(AnyValue::stringValue(text)) => Some(text.as_str()),
        _ => None,
    }
}

/// How a refusal addresses one item of the write, so a client reads back WHICH
/// operation of its list the service refused.
fn item_path(index: usize) -> String {
    format!("{OPERATIONS_MEMBER}[{index}]")
}

/// The items of a write as ONE stable text, for the fingerprint a `clientToken`
/// retry is compared against.
///
/// An item's `properties` is a MAP, whose own iteration order says nothing about the
/// request that carried it, so each item is rendered with its properties in key
/// order: two requests that carry the same items render alike however the maps they
/// arrived in happen to iterate.
pub fn operations_fingerprint(operations: &[ChangeSetOperation]) -> String {
    let mut rendered = String::new();
    for (index, operation) in operations.iter().enumerate() {
        let properties = match operation {
            ChangeSetOperation::Put(put) => Some(&put.properties),
            ChangeSetOperation::Update(update) => Some(&update.properties),
            ChangeSetOperation::Delete(delete) => delete.properties.as_ref(),
        };
        let kind = match operation {
            ChangeSetOperation::Put(_) => "put",
            ChangeSetOperation::Update(_) => "update",
            ChangeSetOperation::Delete(_) => "delete",
        };
        let ordered: BTreeSet<String> = properties
            .map(|properties| {
                properties
                    .iter()
                    .map(|(key, value)| format!("{key}={value:?}"))
                    .collect()
            })
            .unwrap_or_default();
        rendered.push_str(&format!(
            "{index}:{kind}:{}:{ordered:?};",
            operation_entity(index, operation)
        ));
    }
    rendered
}
