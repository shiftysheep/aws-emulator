// SPDX-License-Identifier: CC0-1.0

//! Which replication group may FOUND a Global datastore.
//!
//! `CreateGlobalReplicationGroup` builds a datastore around an existing group —
//! "the name of the primary cluster that accepts writes and associated cluster
//! name" — and the datastore then replicates that group's configuration into
//! every secondary region. Two facts of the primary's configuration decide
//! whether it can be replicated that way at all: the node type its nodes run on
//! and the engine version they run. Both are read off the STORED group, so a
//! group created on an ineligible shape is refused here rather than founding a
//! datastore AWS would never create.

use super::*;

/// The engine version a Global datastore needs of its primary.
///
/// "Global Datastore for Redis requires Redis engine version 5.0.6 or higher"
/// (<https://docs.aws.amazon.com/AmazonElastiCache/latest/dg/Redis-Global-Datastores-Console.html>);
/// Valkey forked from a later Redis OSS line, so every Valkey version is past
/// this floor and the comparison below answers for both engines.
pub const GLOBAL_DATASTORE_MIN_ENGINE_VERSION: &str = "5.0.6";

/// How ElastiCache refuses a Global datastore whose primary runs a node type it
/// is not offered on: wholly fixed text, naming neither the node type the
/// primary runs nor the ones that would do.
pub const GLOBAL_DATASTORE_NODE_TYPE_MESSAGE: &str =
    "Global replication group is not supported for the node type.";

/// How ElastiCache refuses a Global datastore whose primary runs an engine
/// version below the floor: fixed text whose one variable part is the floor
/// itself ([`GLOBAL_DATASTORE_MIN_ENGINE_VERSION`]), named twice.
pub fn global_datastore_min_version_message() -> String {
    format!(
        "Global Replication Group requires minimum {version} version. Please upgrade to \
         {version} or higher before retrying.",
        version = GLOBAL_DATASTORE_MIN_ENGINE_VERSION
    )
}

/// `None` when a replication group running `engine_version` on `node_type` may
/// found a Global datastore, else the sentence the request is refused with.
///
/// A datastore replicates its primary's whole configuration across regions, so
/// the shapes it is offered on are the ones whose capacity is the node's own:
/// the burstable families share it
/// ([`crate::ops::list_allowed_node_type_modifications::is_burstable_node_type`]),
/// which is the node-type refusal, and a version below the documented floor
/// cannot replicate across regions at all, which is the version refusal. A group
/// whose node type this service holds none for is not judged on the node type.
pub fn global_datastore_eligibility_refusal(
    node_type: Option<&str>,
    engine_version: &str,
) -> Option<String> {
    if node_type.is_some_and(|node_type| {
        crate::ops::list_allowed_node_type_modifications::is_burstable_node_type(node_type)
    }) {
        return Some(GLOBAL_DATASTORE_NODE_TYPE_MESSAGE.to_string());
    }
    if version_sort_key(engine_version) < version_sort_key(GLOBAL_DATASTORE_MIN_ENGINE_VERSION) {
        return Some(global_datastore_min_version_message());
    }
    None
}
