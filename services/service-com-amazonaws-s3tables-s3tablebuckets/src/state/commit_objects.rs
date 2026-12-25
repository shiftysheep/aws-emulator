// SPDX-License-Identifier: CC0-1.0

//! The two Avro objects ONE commit of a table writes: the manifest naming the
//! data objects that commit adds, and the manifest list naming every manifest
//! the table then consists of.
//!
//! An Iceberg snapshot reaches its data through those two containers, so what a
//! commit has to produce is them and their keys together
//! ([`super::warehouse_files`]) — which is this module's concern, kept apart
//! from the commits that store them and advance the table
//! ([`super::channel_commit`], [`super::migration_commit`]).
//!
//! The counts in both are the OBJECTS' own: a manifest entry states the records
//! and the bytes of the data object it names, and the manifest-list entry states
//! what the manifest it names added — never a figure made up here. The list is
//! the whole of the table's state rather than the delta of one commit, so it
//! carries every manifest the table already held beside the one this commit
//! wrote, and a later commit therefore leaves every earlier data object
//! reachable from the table.

use super::*;

/// The objects one commit writes, each with the key it stands at under the
/// table's warehouse location.
pub struct CommittedObjects {
    /// The manifest naming this commit's data objects.
    pub manifest: (String, Vec<u8>),
    /// The manifest list naming every manifest the table consists of.
    pub manifest_list: (String, Vec<u8>),
    /// The manifests that list names, which the table holds from this commit on.
    pub manifests: Vec<::service_common::iceberg_manifest::ManifestFileEntry>,
}

/// The objects a commit of `pending` writes for a table whose manifests are
/// `held`, at the sequence number and snapshot the commit reaches, and `None`
/// when the Avro implementation refused to write either container.
#[must_use]
pub fn committed_objects(
    warehouse_location: &str,
    held: &[::service_common::iceberg_manifest::ManifestFileEntry],
    pending: &[PendingDataFile],
    snapshot_id: i64,
    sequence_number: i64,
) -> Option<CommittedObjects> {
    containers(
        warehouse_location,
        held,
        pending,
        snapshot_id,
        sequence_number,
        &snapshot_manifest_id(snapshot_id, sequence_number),
    )
}

/// The objects a commit of the data a MIGRATION migrated writes: the same two
/// containers, named for the id that commit minted for them
/// ([`super::ComAmazonawsS3tablesS3tablebucketsState::commit_migrated_data`]).
///
/// The list holds ONE manifest, naming every data object the destination table
/// consists of: a migration commits the source as it stands when it runs — "for a
/// sync, the counts can include objects that earlier migrations migrated"
/// (`MigrationStats`) — so the manifest this commit writes states the whole of
/// the migrated table rather than the delta of one run, and a table a migration
/// is filling takes no other commit until that migration is complete.
#[must_use]
pub fn migrated_objects(
    warehouse_location: &str,
    migrated: &[PendingDataFile],
    snapshot_id: i64,
    sequence_number: i64,
    manifest_id: &str,
) -> Option<CommittedObjects> {
    containers(
        warehouse_location,
        &[],
        migrated,
        snapshot_id,
        sequence_number,
        manifest_id,
    )
}

/// The two containers of one commit, written under the keys `manifest_id` names
/// them with: the one place either is produced, so every commit of this service
/// writes the same entries.
#[must_use]
fn containers(
    warehouse_location: &str,
    held: &[::service_common::iceberg_manifest::ManifestFileEntry],
    pending: &[PendingDataFile],
    snapshot_id: i64,
    sequence_number: i64,
    manifest_id: &str,
) -> Option<CommittedObjects> {
    let rows = pending
        .iter()
        .map(|file| file.records)
        .fold(0u64, u64::saturating_add);
    let entries: Vec<::service_common::iceberg_manifest::DataFileEntry> = pending
        .iter()
        .map(|file| ::service_common::iceberg_manifest::DataFileEntry {
            file_path: file.location.clone(),
            record_count: i64::try_from(file.records).unwrap_or(i64::MAX),
            file_size_in_bytes: i64::try_from(file.size_bytes).unwrap_or(i64::MAX),
            snapshot_id,
            sequence_number,
        })
        .collect();
    let manifest = ::service_common::iceberg_manifest::manifest(&entries)?;
    let manifest_key = manifest_key(manifest_id);
    let mut manifests = held.to_vec();
    manifests.push(::service_common::iceberg_manifest::ManifestFileEntry {
        manifest_path: warehouse_object_location(warehouse_location, &manifest_key),
        manifest_length: i64::try_from(manifest.len()).unwrap_or(i64::MAX),
        added_files_count: i32::try_from(pending.len()).unwrap_or(i32::MAX),
        added_rows_count: i64::try_from(rows).unwrap_or(i64::MAX),
        added_snapshot_id: snapshot_id,
        sequence_number,
    });
    let manifest_list = ::service_common::iceberg_manifest::manifest_list(&manifests)?;
    let manifest_list_key = manifest_list_key(snapshot_id, manifest_id);
    Some(CommittedObjects {
        manifest: (manifest_key, manifest),
        manifest_list: (manifest_list_key, manifest_list),
        manifests,
    })
}

/// The id the two objects of ONE commit are named for: the commit is identified
/// by the snapshot it makes and the sequence number it reaches, so its objects
/// are named from those rather than from a value minted beside them — two
/// commits of a table therefore never write the same key.
fn snapshot_manifest_id(snapshot_id: i64, sequence_number: i64) -> String {
    format!("{snapshot_id}-{sequence_number}")
}
