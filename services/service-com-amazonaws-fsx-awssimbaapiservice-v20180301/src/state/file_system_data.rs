// SPDX-License-Identifier: CC0-1.0

//! What a file system HOLDS: the files a client that has mounted it reads and writes.
//!
//! # The rule this module implements
//!
//! An Amazon FSx file system is storage: what makes it one is that a client which mounts it
//! reads and writes files in it, and that every client mounting the same file system sees the
//! SAME files. So the file data is the file system's own state, held here beside the record
//! that names it, and a mount is a handle onto that one tree rather than a copy of it — what
//! one client writes, the next client to mount it reads.
//!
//! The API this service models carries no operation that reads or writes a file: the data
//! plane of a file system is the mount (Lustre, NFS or SMB), not this API, so nothing here is
//! reported in a response. What reaches the tree is a component that MOUNTS the file system —
//! an AWS DataSync transfer location on it, whose task executions enumerate and write the
//! entries under the location's own subdirectory.
//!
//! # Bounds
//!
//! The tree is in memory and bounded by [`FILE_SYSTEM_LIMITS`]: how many files and
//! directories it holds and how many bytes they come to. A write past one does not happen and
//! is reported to the writing client as the failure it is. No host path is opened, created or
//! read: every entry is one this process holds.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ::service_common::posix_shell_volume::{ShellVolume, VolumeLimits};

use super::*;

/// How much ONE file system holds. Every field is the EMULATOR'S number, not a quota of the
/// service — an FSx file system's capacity is its `StorageCapacity`, which is measured in
/// gibibytes — because the tree is this process's memory: far above what a scenario stages
/// through a file system and far below what would cost this process anything noticeable.
pub const FILE_SYSTEM_LIMITS: VolumeLimits = VolumeLimits {
    files: 1024,
    bytes: 4 * 1024 * 1024,
    path_bytes: 4096,
    directories: 1024,
    device_lines: 0,
    device_line_bytes: 0,
};

/// A handle onto the files ONE file system holds, shared by every client that has mounted it:
/// what one writes through its handle, another reads through its own.
#[derive(Debug, Clone)]
pub struct MountedFileSystem {
    /// The one tree the file system holds.
    files: Arc<Mutex<ShellVolume>>,
}

impl MountedFileSystem {
    /// An empty file system — one nothing has written to yet.
    fn new() -> Self {
        Self {
            files: Arc::new(Mutex::new(ShellVolume::new(FILE_SYSTEM_LIMITS))),
        }
    }

    /// The tree, with a lock poisoned by an earlier panic taken rather than propagated: a
    /// file system outlives the client that was writing to it, so one failed write does not
    /// take the file system's data with it.
    pub fn files(&self) -> MutexGuard<'_, ShellVolume> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An empty file system with NO record of this store beside it, for the tests of a
    /// component that MOUNTS one.
    ///
    /// A caller serving a request reaches a file system's files through [`mount_file_system`],
    /// which answers only for a file system this store really holds — that is what makes a
    /// mount one backed by a file system that exists, and nothing here changes it. This hands
    /// out the same empty tree without a record, so the component doing the mounting can be
    /// driven over a file system directly.
    #[must_use]
    pub fn empty_for_tests() -> Self {
        Self::new()
    }
}

impl ComAmazonawsFsxAwssimbaapiserviceV20180301State {
    /// A handle onto the files the file system `file_system_id` holds, for a client that has
    /// MOUNTED it — and `None` when this store holds no such file system, which is a mount
    /// of nothing.
    ///
    /// The handle is MINTED on the first mount and kept with the store from then on, so the
    /// second client to mount the same file system is handed the same tree. Handles whose
    /// file system is gone are dropped as one is handed out, so a deleted file system takes
    /// its data with it and this map is bounded by the file systems the store holds.
    pub fn mounted_file_system(&mut self, file_system_id: &str) -> Option<MountedFileSystem> {
        if !self.file_systems.contains_key(file_system_id) {
            return None;
        }
        let held = &self.file_systems;
        self.file_system_data
            .retain(|id, _| held.contains_key(id.as_str()));
        Some(
            self.file_system_data
                .entry(file_system_id.to_string())
                .or_insert_with(MountedFileSystem::new)
                .clone(),
        )
    }

    /// Drop the files `file_system_id` held: the file system is gone, so its tree goes with
    /// it rather than outliving it.
    ///
    /// Called from
    /// [`ComAmazonawsFsxAwssimbaapiserviceV20180301State::settle_due_transitions`] as the
    /// record is removed, which is what makes this map bounded by the file systems the store
    /// holds AT ALL TIMES rather than from the next mount onwards: the tree holds the bytes a
    /// client wrote, so a caller looping create, mount, write and delete would otherwise leave
    /// one orphaned tree of its own choosing behind per iteration — memory nothing in the
    /// process frees. [`ComAmazonawsFsxAwssimbaapiserviceV20180301State::mounted_file_system`]
    /// still prunes as it hands a handle out, so a tree can be reached only while its file
    /// system is held either way.
    pub(super) fn remove_file_system_data(&mut self, file_system_id: &str) {
        self.file_system_data.remove(file_system_id);
    }
}

/// A handle onto the files `file_system_id` holds, read out of THIS service's own store
/// through the one shared engine — so a client that mounts a file system reaches the data of
/// the file system this service holds, with no second copy of it kept anywhere else.
///
/// `None` when that store is unreachable (the engine is not the shared in-memory one) or
/// holds no such file system: a mount of a file system that does not exist reaches nothing,
/// and nothing is invented for it.
///
/// LOCK ORDER: this takes THIS store's lock, holds no other while it does, and hands back an
/// owned handle rather than a guard, so a caller may call it with no guard of its own store
/// held.
#[must_use]
pub fn mount_file_system<Eng: Send + Sync + 'static>(
    engine: &Eng,
    file_system_id: &str,
) -> Option<MountedFileSystem> {
    let state = service_state(engine)?;
    // Bound to its own statement, so this store's lock is released before the handle is
    // handed back rather than held across the return.
    let mounted = state.lock().mounted_file_system(file_system_id);
    mounted
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the files are the FILE SYSTEM's, so every mount of one file system reaches the
    /// same tree — what one client writes another reads — while two different file systems
    /// hold trees of their own.
    #[test]
    fn every_mount_of_one_file_system_reaches_the_same_tree() {
        let mut store = ComAmazonawsFsxAwssimbaapiserviceV20180301State::default();
        let mut created = Vec::new();
        // Two file systems, so the rule is not keyed to one id, with the records this store
        // really holds rather than ids made up here.
        for _ in 0..2 {
            let id = store.mint_file_system_id();
            store.file_systems.insert(
                id.clone(),
                FileSystemRecord {
                    file_system_id: id.clone(),
                    owner_id: ::engine::emulator_account_id().to_string(),
                    creation_time: SystemTime::UNIX_EPOCH,
                    file_system_type: "LUSTRE".to_string(),
                    lifecycle: "AVAILABLE".to_string(),
                    storage_capacity: Some(1200),
                    storage_type: "SSD".to_string(),
                    vpc_id: None,
                    subnet_ids: Vec::new(),
                    security_group_ids: Vec::new(),
                    network_interface_ids: Vec::new(),
                    dns_name: String::new(),
                    kms_key_id: None,
                    resource_arn: String::new(),
                    file_system_type_version: None,
                    network_type: "IPV4".to_string(),
                    windows_configuration: None,
                    lustre_configuration: None,
                    ontap_configuration: None,
                    open_zfs_configuration: None,
                    tags: BTreeMap::new(),
                    administrative_actions: Vec::new(),
                    pending: None,
                },
            );
            created.push(id);
        }

        let first = store
            .mounted_file_system(&created[0])
            .expect("case \"a file system this store holds\": it must be mountable");
        assert!(
            first.files().write("/held.txt", "the bytes", false),
            "case \"a write through one mount\": the file must be written"
        );
        let again = store
            .mounted_file_system(&created[0])
            .expect("case \"a second mount of the same file system\": it must be mountable");
        assert_eq!(
            again.files().read("/held.txt").as_deref(),
            Some("the bytes"),
            "case \"a second mount of the same file system\": expected the bytes the first \
             mount wrote"
        );
        let other = store
            .mounted_file_system(&created[1])
            .expect("case \"another file system\": it must be mountable");
        assert_eq!(
            other.files().read("/held.txt"),
            None,
            "case \"another file system\": expected a tree of its own, not the first one's"
        );

        // A file system this store does not hold is a mount of nothing, and a deleted one
        // takes its data with it.
        assert!(
            store.mounted_file_system("fs-00000000000000000").is_none(),
            "case \"a file system this store does not hold\": expected no mount"
        );
        store.file_systems.remove(&created[0]);
        assert!(
            store.mounted_file_system(&created[0]).is_none(),
            "case \"a deleted file system\": expected no mount"
        );
        let remounted = store
            .mounted_file_system(&created[1])
            .expect("case \"after a deletion\": the other file system must still be mountable");
        assert!(
            remounted.files().read("/held.txt").is_none(),
            "case \"after a deletion\": the surviving file system keeps its own tree"
        );
    }

    /// One stored file system, owing the clock `pending`.
    fn stored_file_system(file_system_id: &str, pending: Option<PendingTransition>) -> FileSystemRecord {
        FileSystemRecord {
            file_system_id: file_system_id.to_string(),
            owner_id: ::engine::emulator_account_id().to_string(),
            creation_time: SystemTime::UNIX_EPOCH,
            file_system_type: "LUSTRE".to_string(),
            lifecycle: "AVAILABLE".to_string(),
            storage_capacity: Some(1200),
            storage_type: "SSD".to_string(),
            vpc_id: None,
            subnet_ids: Vec::new(),
            security_group_ids: Vec::new(),
            network_interface_ids: Vec::new(),
            dns_name: String::new(),
            kms_key_id: None,
            resource_arn: String::new(),
            file_system_type_version: None,
            network_type: "IPV4".to_string(),
            windows_configuration: None,
            lustre_configuration: None,
            ontap_configuration: None,
            open_zfs_configuration: None,
            tags: BTreeMap::new(),
            administrative_actions: Vec::new(),
            pending,
        }
    }

    /// RULE: the tree a file system holds is the FILE SYSTEM's, so it is released WITH the
    /// record — the moment the clock-owed deletion settles, not on some later mount — while
    /// every surviving file system keeps the bytes written to it.
    ///
    /// Two rows: the file system that was written to and deleted, and the one beside it that
    /// was not, so the release is not "every tree goes". The deletion is driven through the
    /// real path a `DeleteFileSystem` leaves behind (a transition the clock already owes),
    /// never by reaching into the map, and the instant is stored rather than waited for.
    #[test]
    fn a_deleted_file_systems_tree_is_released_with_the_record() {
        let mut store = ComAmazonawsFsxAwssimbaapiserviceV20180301State::default();
        let deleted = store.mint_file_system_id();
        let kept = store.mint_file_system_id();
        store.file_systems.insert(
            deleted.clone(),
            stored_file_system(
                &deleted,
                // Already due, so the next call settles it without anything being slept for.
                Some(PendingTransition {
                    due: Instant::now(),
                    target: TransitionTarget::Removed,
                }),
            ),
        );
        store
            .file_systems
            .insert(kept.clone(), stored_file_system(&kept, None));

        for id in [&deleted, &kept] {
            let mounted = store
                .mounted_file_system(id)
                .unwrap_or_else(|| panic!("case {id:?}: a stored file system must be mountable"));
            assert!(
                mounted.files().write("/held.txt", "the bytes", false),
                "case {id:?}: the file must be written"
            );
        }

        store.settle_due_transitions();

        assert!(
            !store.file_systems.contains_key(&deleted),
            "case \"the deleted file system\": expected the record to be gone, got {:?}",
            store.file_systems.keys().collect::<Vec<&String>>()
        );
        assert_eq!(
            store.file_system_data.keys().collect::<Vec<&String>>(),
            vec![&kept],
            "case \"the deleted file system\": expected only the surviving file system's tree \
             to be held, got {:?}",
            store.file_system_data.keys().collect::<Vec<&String>>()
        );
        let survivor = store
            .mounted_file_system(&kept)
            .expect("case \"the surviving file system\": it must still be mountable");
        assert_eq!(
            survivor.files().read("/held.txt").as_deref(),
            Some("the bytes"),
            "case \"the surviving file system\": expected it to keep the bytes written to it"
        );
    }
}
