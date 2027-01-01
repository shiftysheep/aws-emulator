// SPDX-License-Identifier: CC0-1.0

//! Whether the TABLE a bulk operation addresses admits one at all.
//!
//! A bulk operation is a load of staged records into an existing table, and two things about
//! that table decide — before anything is read and before an operation is recorded — that the
//! load cannot be run on it:
//!
//! * the table is a member of a GLOBAL TABLE. "Bulk operations are not supported on a global
//!   table replica" (the bulk-put considerations in the Amazon DynamoDB Developer Guide), so a
//!   table that carries a replica in another Region is refused the validation that says so
//!   ([`BulkOperationUnsupported::GlobalTableReplica`]) and nothing is written. It is the
//!   replication the table carries NOW that decides: the same request on the same table before
//!   a replica was added, and again after the last one was removed, is one such a table serves.
//! * an INDEX OPERATION is in flight on it. A bulk put fans every record it writes into the
//!   table's indexes, so a table whose index set is still being changed is one the load cannot
//!   be applied to yet, and AWS answers the in-use class for a resource a change is already
//!   running on — "you tried to update a resource that was already being updated" (the
//!   `ResourceInUseException` doc) — with the fixed sentence for an index operation
//!   ([`TABLE_INDEX_OPERATIONS_IN_FLIGHT_MESSAGE`]). Once the indexes have settled the same
//!   request is served.
//!
//! Both are facts about the STORED table at the instant of the call, so they are stated here
//! once and read under the same guard the table itself is read under; `super` re-exports this
//! module, so every caller still names them `crate::state::…`.

use ::std::time::SystemTime;

use super::{IndexStatus, Table};

/// AWS's fixed sentence for a load asked of a table whose index set is still being changed.
///
/// No variable part at all: what is wrong is that an index operation is running, which is the
/// same fact whichever index it is about and whichever action it asks for, and the caller is
/// told to wait and try again rather than to change anything.
pub const TABLE_INDEX_OPERATIONS_IN_FLIGHT_MESSAGE: &str =
    "Table has ongoing index operations, please wait and try again";

/// Why a table does not admit a bulk operation, each variant carrying the class AWS answers
/// it in: the two are DIFFERENT classes, because one is a configuration bulk operations are
/// not served for at all and the other a state that passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BulkOperationUnsupported {
    /// The table is a member of a global table, which bulk operations are not supported on:
    /// the validation class, carrying the sentence that names the table the request
    /// addressed.
    GlobalTableReplica(String),
    /// An index operation is still running on the table: the in-use class, carrying
    /// [`TABLE_INDEX_OPERATIONS_IN_FLIGHT_MESSAGE`].
    IndexOperationInFlight(String),
}

/// Why `table` does not admit a bulk operation at `now`, or `None` where it does.
///
/// The configuration is decided first and the transient state second: a table bulk operations
/// are not served for is refused that way whatever its indexes happen to be doing, while a
/// table that only has work in flight is told to wait.
pub fn bulk_operation_unsupported(
    table: &Table,
    now: SystemTime,
) -> Option<BulkOperationUnsupported> {
    if !table.replicas.is_empty() {
        return Some(BulkOperationUnsupported::GlobalTableReplica(
            bulk_operations_on_replica_message(&table.name),
        ));
    }
    if index_operation_in_flight(table, now) {
        return Some(BulkOperationUnsupported::IndexOperationInFlight(
            TABLE_INDEX_OPERATIONS_IN_FLIGHT_MESSAGE.to_string(),
        ));
    }
    None
}

/// AWS's sentence for a bulk operation asked of a replicated table: fixed text naming the
/// table the request addressed, which is the one variable part — the restriction is about the
/// table being a replica and not about which Region holds its peers.
pub fn bulk_operations_on_replica_message(table_name: &str) -> String {
    format!("Bulk operations are not supported for global table replica: {table_name}")
}

/// Whether any index of `table` is still being created, updated or torn down at `now`.
///
/// Over the indexes of every kind the table carries entries for: a global secondary index and
/// a vector index are each built, changed and removed asynchronously and each reports an
/// `IndexStatus` for that work, so an operation held off by index work in flight is held off
/// by either of them. A LOCAL secondary index is created and removed with the table itself,
/// so it never has work of its own in flight.
fn index_operation_in_flight(table: &Table, now: SystemTime) -> bool {
    table
        .global_secondary_indexes
        .iter()
        .any(|index| index.status(now) != IndexStatus::Active)
        || table
            .vector_indexes
            .iter()
            .any(|index| index.status(now) != IndexStatus::Active)
}
