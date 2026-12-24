// SPDX-License-Identifier: CC0-1.0

//! Applying the records ONE bulk put read into the table it addresses, record by record.
//!
//! A staged record is a WRITE REQUEST: the item, and the condition that write is made under
//! where the record states one ([`RecordCondition`]). So the records are applied in the order
//! they were read, each against the table as the records before it left it, through the one
//! write seam this service stores an item through
//! ([`ComAmazonawsDynamodbDynamodb20120810State::put_item`]) — which is what makes a bulk
//! put's writes reach `GetItem`, every index and the table's stream exactly as a `PutItem`'s
//! do.
//!
//! WHAT EACH RECORD COMES TO, and how the operation counts it. The model states the
//! accounting in the three members a reader reports it through: "the number of input items
//! that DynamoDB has processed. This count includes successful writes, parsing or validation
//! failures, and condition-check failures"
//! (`BulkOperationDescription$ProcessedItemCount`), "the number of processed input items that
//! failed because of parsing or validation errors … condition-check failures do not increase
//! this count" (`$FailedItemCount`), and the status a run settles into — "the bulk operation
//! finished without parsing or validation errors. Condition-check failures do not cause the
//! operation to complete with errors" (`BulkOperationStatus`, `COMPLETED`). So the three
//! outcomes one record can have are kept apart here:
//!
//! * it is WRITTEN — the table holds the item the record carried;
//! * it FAILED to parse or validate — an item the table's key schema cannot key, a value the
//!   store does not hold, one past the documented item size, or a condition this service
//!   cannot read — which is counted among the operation's failed items and reported under its
//!   `ERROR` output;
//! * it was SKIPPED because the condition it states is not met by the item its key holds —
//!   which writes NOTHING, leaves that item exactly as it was, emits no stream record for it,
//!   and is reported under the operation's `CONDITION_CHECK_FAILURE` output instead: "reports
//!   the attempted item and, when present, the existing item for a write whose condition
//!   expression evaluates to false" (`OutputS3Configuration$OutputType`).

use super::*;

/// ONE record a bulk put did not write because the condition it states was not met: what the
/// operation reports under its `CONDITION_CHECK_FAILURE` output.
///
/// It carries what that output reports — the attempted item and, where the key holds one, the
/// existing item — beside the record it was read from, which is how every per-record output
/// of a bulk operation locates itself ([`ImportRecordLocation`]).
#[derive(Debug, Clone)]
pub struct ConditionCheckFailure {
    /// Where the record came from.
    pub location: ImportRecordLocation,
    /// The item the record asked to write, which was not written.
    pub attempted: Item,
    /// The item the record's key holds, where it holds one — the state the condition was
    /// read against.
    pub existing: Option<Item>,
}

/// What applying one bulk put's records came to.
#[derive(Debug, Clone, Default)]
pub struct AppliedBulkPut {
    /// How many records LANDED in the table.
    pub written_item_count: i64,
    /// The item bytes those writes added to the table, which is what the operation meters as
    /// its bulk put bytes (`BulkOperationUsage$BulkPutBytes`).
    pub stored_bytes: i64,
    /// How many records failed to parse or validate, the ONE tally that moves a run off
    /// `COMPLETED` (`BulkOperationDescription$FailedItemCount`).
    pub failed_item_count: i64,
    /// Why each of those failed, for the first [`MAX_LOGGED_IMPORT_ERRORS`] of them.
    pub errors: Vec<ImportItemError>,
    /// The records SKIPPED because their condition was not met, for as many of them as this
    /// task may hold: at most [`MAX_LOGGED_IMPORT_ERRORS`] of them, as for the errors beside
    /// them, and at most [`MAX_IMPORT_SOURCE_BYTES`] of item data across them — the volume one
    /// staged source is itself bounded to, since each of these records carries the item a
    /// record asked to write and the one the table holds under its key
    /// ([`Self::skipped`]).
    pub condition_check_failures: Vec<ConditionCheckFailure>,
    /// The item bytes those records already carry, which is what that second bound is
    /// measured against.
    reported_bytes: i64,
}

impl ComAmazonawsDynamodbDynamodb20120810State {
    /// Apply `records` to `name`, in the order they were read, and answer what that came to.
    ///
    /// Each record is held to exactly what a single-item write holds one to — its numbers
    /// canonicalized and its values held to the documented domain ([`canonicalize_item`]), the
    /// documented maximum item size ([`MAX_ITEM_SIZE_BYTES`]) and the table's own key schema
    /// ([`Table::key_of_item`]) — so a bulk put lands only items a `PutItem` could have
    /// written, and a record that fails any of those is counted among the failures with the
    /// sentence this service states for that defect.
    ///
    /// The CONDITION a record states is read last, against the item its key holds at the
    /// moment the record is applied, because that is the only state it can speak about. A
    /// condition that is not met skips the write; one this service cannot read at all is a
    /// record that could not be validated.
    ///
    /// The one refusal is the store's own ([`Self::put_item`]): a table or a store that cannot
    /// hold what the record asked to write is not a per-record outcome.
    pub fn apply_bulk_put_records(
        &mut self,
        region: &str,
        name: &str,
        now: SystemTime,
        records: Vec<ImportedItem>,
    ) -> Result<AppliedBulkPut, RequestError> {
        let mut applied = AppliedBulkPut::default();
        for ImportedItem {
            location,
            mut item,
            condition,
        } in records
        {
            if let Err(defect) = canonicalize_item(&mut item) {
                applied.failed(location, defect.message().to_string());
                continue;
            }
            let size = item_size(&item);
            let table = self.active_table_named(region, name, now)?;
            let key = match table.key_of_item(&item) {
                Ok(key) => key,
                Err(defect) => {
                    applied.failed(location, defect.message().to_string());
                    continue;
                }
            };
            if size > MAX_ITEM_SIZE_BYTES {
                applied.failed(location, ITEM_SIZE_EXCEEDED_MESSAGE.to_string());
                continue;
            }
            if let Some(condition) = condition {
                // The state the condition speaks about: the item this write would replace,
                // read at the moment this record is applied.
                let existing = table.items.get(&key).cloned();
                match condition.satisfied(existing.as_ref()) {
                    Ok(true) => {}
                    Ok(false) => {
                        applied.skipped(location, item, existing);
                        continue;
                    }
                    // A condition this service cannot read is a record it could not
                    // VALIDATE, which is what that tally counts.
                    Err(defect) => {
                        applied.failed(location, defect.message().to_string());
                        continue;
                    }
                }
            }
            self.put_item(region, name, now, key, item)?;
            applied.written_item_count = applied.written_item_count.saturating_add(1);
            applied.stored_bytes = applied.stored_bytes.saturating_add(size);
        }
        Ok(applied)
    }
}

impl AppliedBulkPut {
    /// Count one record that failed to parse or validate, and keep WHY where this task still
    /// has room for a reason — counted through the one site a per-record error of a staged
    /// source is counted at, so the figure reported and the records explained cannot disagree.
    fn failed(&mut self, location: ImportRecordLocation, reason: String) {
        super::import_objects::failed_record(
            &mut self.failed_item_count,
            &mut self.errors,
            location,
            reason,
        );
    }

    /// Record one write SKIPPED because its condition was not met. It is counted by nothing:
    /// a processed record is counted where the source was read, and a skipped record increases
    /// no other tally.
    ///
    /// What is KEPT of the skipped records is bounded in both terms a report could grow in —
    /// how many there are, and how much item data each carries — so no source and no stored
    /// item can grow what this process holds while the output is rendered.
    fn skipped(&mut self, location: ImportRecordLocation, attempted: Item, existing: Option<Item>) {
        let bytes = item_size(&attempted)
            .saturating_add(existing.as_ref().map_or(0, item_size));
        if self.condition_check_failures.len() >= MAX_LOGGED_IMPORT_ERRORS
            || self.reported_bytes.saturating_add(bytes) > MAX_IMPORT_SOURCE_BYTES
        {
            return;
        }
        self.reported_bytes = self.reported_bytes.saturating_add(bytes);
        self.condition_check_failures.push(ConditionCheckFailure {
            location,
            attempted,
            existing,
        });
    }
}
