// SPDX-License-Identifier: CC0-1.0

//! The two graph-minting requests as the request boundary reads them: the modelled shapes
//! with `computeConfiguration` read as the OPTIONAL member a caller may omit.
//!
//! WHY THESE DECLARATIONS EXIST. The published snapshot marks
//! `CreateGraphInput$computeConfiguration` and
//! `RestoreGraphFromSnapshotInput$computeConfiguration` `@required` AND `@clientOptional`
//! (`smithy_query(query="shape",shape="CreateGraphInput")`), while the member beside it,
//! `provisionedMemory`, is `@deprecated` rather than removed and still documents the memory
//! "to use for the graph". A request may therefore name the compute through EITHER member —
//! which is what `@clientOptional` on the required one says: no generated client may force a
//! caller to send it, so the deprecated spelling stays reachable. Read against the snapshot's
//! `@required` alone, the boundary would refuse every such request before any handler ran,
//! with the framework's absent-member envelope, and the rule that pairs the two members
//! (`crate::state::compute_member_clauses`, `crate::state::compute_not_named_clause`) would
//! never be reached.
//!
//! So these two requests are declared from this crate's overlay model
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`), which
//! restates them without that one trait and is otherwise the snapshot's own declaration —
//! the same members, the same targets, the same constraint traits, the same HTTP bindings.
//! Nothing about the wire is hand-written here: the shape ids, the member names, every
//! bound and pattern come from that model file, and
//! `tests/all/compute_configuration_overlay.rs` pins the one difference between the two
//! models against what the service answers.
//!
//! WHERE THEY ARE DECLARED. In a HAND-WRITTEN module (a file at a generated path without the
//! `@generated` marker, loaded through `src/ops/types_local/mod.rs`), because every file
//! under `types/` that carries `@generated` is rewritten from the snapshot by a model update,
//! which would take this declaration back off. The generated `create_graph_types.rs` and
//! `restore_graph_from_snapshot_types.rs` keep the operations' OUTPUT shapes, which the
//! snapshot declares as this service answers them: every stored graph HAS a compute
//! configuration, so the member is reported on every graph record.
#![allow(unused_imports)]

// The shapes these requests' members target are the ones rendered from the snapshot beside
// the other generated types. Reached by their absolute path rather than through `super`,
// because this module is loaded through `src/ops/types_local/mod.rs` rather than as a child
// of the generated `types/mod.rs`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The input of `CreateGraph`, read against the overlay model's restatement of
/// `CreateGraphInput` (see the module docs): `computeConfiguration` is the member a request
/// may name the new graph's compute through, beside the deprecated `provisionedMemory`, and
/// a request naming NEITHER is refused by the handler — in this service's own
/// `ValidationException` — rather than by the boundary.
#[smithy_macros::smithy(shape = "com.amazonaws.neptunegraph#CreateGraphInput")]
#[derive(Debug, Clone)]
pub struct BoundaryCreateGraphInput {
    pub graph_name: String,
    pub tags: Option<std::collections::HashMap<String, String>>,
    pub public_connectivity: Option<bool>,
    pub kms_key_identifier: Option<String>,
    pub vector_search_configuration: Option<VectorSearchConfiguration>,
    pub replica_count: Option<i32>,
    pub deletion_protection: Option<bool>,
    pub provisioned_memory: Option<i32>,
    pub compute_configuration: Option<ComputeConfiguration>,
}

/// The input of `RestoreGraphFromSnapshot`, read against the overlay model's restatement of
/// `RestoreGraphFromSnapshotInput` (see the module docs): a restore that names neither
/// compute member keeps the compute the snapshot captured, so neither is required of it.
#[smithy_macros::smithy(shape = "com.amazonaws.neptunegraph#RestoreGraphFromSnapshotInput")]
#[derive(Debug, Clone)]
pub struct BoundaryRestoreGraphFromSnapshotInput {
    pub snapshot_identifier: String,
    pub graph_name: String,
    pub provisioned_memory: Option<i32>,
    pub compute_configuration: Option<ComputeConfiguration>,
    pub deletion_protection: Option<bool>,
    pub tags: Option<std::collections::HashMap<String, String>>,
    pub replica_count: Option<i32>,
    pub public_connectivity: Option<bool>,
}
