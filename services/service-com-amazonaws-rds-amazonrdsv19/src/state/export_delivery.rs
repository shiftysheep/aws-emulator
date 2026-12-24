// SPDX-License-Identifier: CC0-1.0

//! WHEN an export's objects reach the destination bucket: the export itself writes them,
//! off the response path of the call that accepted it.
//!
//! "You can export DB snapshot data to an Amazon S3 bucket ... The export process runs in the
//! background" (Exporting DB snapshot data to Amazon S3, Amazon RDS User Guide), and
//! `StartExportTask` answers with a task still under way — `STARTING`, nothing extracted yet.
//! So the objects are what the EXPORT produces while it runs, not what the start call leaves
//! behind: nothing is at the destination before the export was owed the write, and an export
//! stopped before it got that far leaves the bucket exactly as it found it, which is the other
//! half of "any data that has already been written to the S3 bucket isn't removed"
//! (`CancelExportTask`) — the data an export never wrote is not there to keep.
//!
//! The objects the export will write are therefore recorded as still OWED, with the instant
//! the export writes them ([`ExportDelivery`]), and the write is MATERIALISED when the clock
//! has made it due — the same way every other change this service answers before performing
//! it is materialised ([`super::ComAmazonawsRdsAmazonrdsv19State::settle_due_transitions`]).
//! Two things bring that about, and both run [`deliver_due_export_objects`], which takes each
//! due delivery out of the store under its guard and so does the write once however many of
//! them arrive:
//!
//! * the next call about this Region's export tasks, so a client that polls
//!   `DescribeExportTasks` to a terminal status finds the objects at the destination by the
//!   time that status is reported — the task's own `COMPLETE` waits on the write
//!   ([`super::ExportTaskRecord::record_objects_written`]), so a status saying the export
//!   finished writing is never reported over a destination it has not written to;
//! * and a task of its own ([`drive_due_export_deliveries`]), so a client that starts an
//!   export and then only reads AMAZON S3 — making no further call to this service, which
//!   would bring no settle about — still finds what the export wrote.
//!
//! A task a caller STOPS before the write falls due writes nothing: its delivery is dropped
//! where it is found, so the destination keeps nothing of that export and its owner can empty
//! and delete the bucket.
//!
//! The destination is reached the way the start call reached it — through Amazon S3's own
//! store on this same engine ([`super::write_objects`]) — with this service's guard released,
//! which is the lock order every other write of an export's objects takes.
//!
//! The work one delivery does is BOUNDED and ends: it writes the objects the start call
//! already built — at most [`super::MAX_EXPORTED_TABLES`] of them plus the export's own two
//! files, each capped by the object store's own ceilings — records what the write did, and
//! returns. There is no loop and no retry, nothing of either store is held across the write,
//! and a Region holds at most one delivery per export task, so its export-task quota
//! ([`super::EXPORT_TASK_QUOTA_PER_REGION`]) bounds how many can be owed at once.

use ::std::sync::Arc;
use ::std::time::{Duration, Instant};

use super::export_objects::ExportedObject;
use super::RegionalKey;

/// How long after the call that accepted the export its objects land: the span of the whole
/// progression ([`super::EXPORT_PROGRESSION_SPAN`]), so the data is written when the export
/// has finished writing it rather than while the task is still being set up, and a client that
/// reads the task on its way — and cancels it there — finds the destination untouched, exactly
/// as it would against a real export that had not got to it yet.
const WRITE_DUE_IN: Duration = super::EXPORT_PROGRESSION_SPAN;

/// The objects one export still owes its destination, and when it writes them.
#[derive(Debug)]
pub struct ExportDelivery {
    /// `S3Bucket` — the destination the objects are written into.
    pub bucket: String,
    /// The objects themselves: one Parquet part per exported table, and the two JSON files
    /// the export writes about itself.
    pub objects: Vec<ExportedObject>,
    /// The KMS key the exported data is encrypted under, as KMS resolved the request's
    /// `KmsKeyId` ([`super::export_key_arn`]).
    pub encryption_key: String,
    /// When the export writes them.
    pub due_at: Instant,
}

impl ExportDelivery {
    /// The objects `bucket` is owed, due one progression span from now ([`WRITE_DUE_IN`]) —
    /// the instant the export has finished writing them.
    #[must_use]
    pub fn due_in_a_progression(
        bucket: String,
        objects: Vec<ExportedObject>,
        encryption_key: String,
    ) -> Self {
        Self {
            bucket,
            objects,
            encryption_key,
            due_at: Instant::now() + WRITE_DUE_IN,
        }
    }
}

/// Write the objects every export of `region` is now due to have written, and record on each
/// task what its write did.
///
/// Called by the operations about export tasks before they read or act on one, and by the
/// task [`drive_due_export_deliveries`] starts; it is the one place the write happens, and it
/// is IDEMPOTENT because each delivery is taken out of the store under the guard that reads
/// it, so whichever of them gets there first performs that write and the other finds nothing
/// owed.
pub fn deliver_due_export_objects<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
) {
    // The deliveries live in this very store, so a store that is not there holds nothing owed.
    let Some(state) = super::service_state(engine) else {
        return;
    };

    // Everything the write needs is taken under the guard, which is then released: the objects
    // below are written with no lock of this service held.
    let now = Instant::now();
    let due: Vec<(RegionalKey, ExportDelivery)> = {
        let mut store = state.lock();
        // The statuses the clock already owes are materialised first, so a cancellation that
        // came due while nobody was reading is seen here as the stopped task it is.
        store.settle_due_transitions(region);
        let owed: Vec<RegionalKey> = store
            .export_object_deliveries
            .range((region.to_string(), String::new())..)
            .take_while(|((stored, _), _)| stored == region)
            .map(|(key, _)| key.clone())
            .collect();
        let mut taken: Vec<(RegionalKey, ExportDelivery)> = Vec::new();
        for key in owed {
            // A task a caller STOPPED writes nothing: the export was stopped before it got to
            // its data, so the destination keeps nothing of it. A task this store no longer
            // holds has been dropped, which leaves no export to perform and nothing to record
            // it on.
            let still_running = store.export_tasks.get(&key).is_some_and(|task| {
                !task.is_terminal() && task.status != super::EXPORT_TASK_STATUS_CANCELING
            });
            if !still_running {
                store.export_object_deliveries.remove(&key);
                continue;
            }
            if store
                .export_object_deliveries
                .get(&key)
                .is_some_and(|delivery| now >= delivery.due_at)
            {
                if let Some(delivery) = store.export_object_deliveries.remove(&key) {
                    taken.push((key, delivery));
                }
            }
        }
        taken
    };

    for (key, delivery) in due {
        let written = super::write_objects(
            engine,
            &delivery.bucket,
            &delivery.objects,
            Some(&delivery.encryption_key),
        );
        let mut store = state.lock();
        let Some(record) = store.export_tasks.get_mut(&key) else {
            continue;
        };
        // "The total amount of data exported, in gigabytes": the size of the objects the
        // object store really TOOK, so a write it refused is not reported as exported. Zero
        // for a source smaller than a gigabyte, exactly as the real service reports for a
        // small snapshot.
        record.total_extracted_data_in_gb = super::gigabytes(written.bytes);
        // An object the store would not take is data this export did not write, which is what
        // `WarningMessage` — "a warning about the snapshot or cluster export task" — reports,
        // rather than letting the task claim the whole of it.
        if written.objects < delivery.objects.len() {
            record.warning_message = Some(super::partial_export_warning(
                delivery.objects.len() - written.objects,
                &delivery.bucket,
            ));
        }
        // And the data is now where the task says it is, so the clock may finish the task.
        record.record_objects_written();
    }
}

/// Start the one task that performs `region`'s due export writes with no call of its own.
///
/// Every other change this service answers before performing is materialised by the next call
/// that reads the resource, which is enough for a client polling this service. The objects an
/// export writes are read through AMAZON S3, and a client reading them makes no call here at
/// all: without this, an export whose client never polls the task again would leave its
/// destination empty. So the call that accepts an export starts a task that waits out the
/// span the write is owed in and then performs it ([`deliver_due_export_objects`]), which is
/// what a client that lists the destination and nothing else then finds.
///
/// It WAITS once, delivers once and ends; it holds no guard across the wait, and it stands
/// down with the runtime it was started on. With no async runtime to start it on there is no
/// task, and the write is then performed by the next call about this Region's export tasks,
/// which is where it is materialised in any case.
pub fn drive_due_export_deliveries<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Arc<Eng>,
    region: &str,
) {
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let engine = Arc::clone(engine);
    let region = region.to_string();
    runtime.spawn(async move {
        ::tokio::time::sleep(WRITE_DUE_IN).await;
        deliver_due_export_objects(&*engine, &region);
    });
}
