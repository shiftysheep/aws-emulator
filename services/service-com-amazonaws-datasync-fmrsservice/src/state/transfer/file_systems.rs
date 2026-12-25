// SPDX-License-Identifier: CC0-1.0

//! The side of a transfer that is a FILE SYSTEM this emulator holds.
//!
//! A transfer location can name storage of several kinds, and DataSync "transfers data
//! between" the two locations a task joins whichever kinds they are: an Amazon EFS location
//! is "an endpoint for an Amazon EFS file system", and an Amazon FSx location "an endpoint
//! for an Amazon FSx ... file system". So a location of either kind is read and written as
//! the FILES of the file system it names, under the directory the location is mounted at —
//! `Subdirectory` is "a subdirectory in the location's path", defaulting to the file
//! system's root directory (`/`) — and the entries a transfer matches the two sides on are
//! relative to that directory, exactly as an Amazon S3 location's are relative to its own
//! key prefix.
//!
//! The file system itself belongs to the service that OWNS it, not to this one: its files
//! are reached through that service's own store over the one shared engine
//! (`…efs…::state::mount_file_system`, `…fsx…::state::mount_file_system`), the same handle
//! every other component that mounts one is given. So a transfer writes into the file system
//! this emulator really holds — not a second copy of it kept here — and a file system that
//! service does not hold is a side with nothing to mount.
//!
//! What that mount ANSWERS is what a phase reports, exactly as for a bucket: a file system
//! no mount reached establishes nothing, so that side reads as holding no entries rather
//! than as a failure of the transfer (`super`'s module documentation states the rule).

use std::sync::MutexGuard;
use std::time::{SystemTime, UNIX_EPOCH};

use ::md5::{Digest, Md5};
use ::service_common::posix_shell_volume::{parent_path, resolved_path, ShellVolume};

use super::{ListedObject, Listing, SourceObject, SourceUnreadable, MAX_OBJECTS_PER_SIDE};
use crate::state::{Location, LocationConfig};

/// The root directory of a file system, which is where a location that names no
/// `Subdirectory` is mounted ("If you don't include this parameter, DataSync uses the file
/// system's root directory (/)").
const ROOT_DIRECTORY: &str = "/";

/// The resource type the file system ARN of either owner names, as both members' own
/// `@pattern` spells it (`…:file-system/fs-…`).
const FILE_SYSTEM_RESOURCE_TYPE: &str = "file-system";

/// Which service holds the file system a transfer location addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSystemOwner {
    /// Amazon EFS. An EFS location may read and write the file system THROUGH an access
    /// point, which "applies ... a file system path[ ] to any file system request made
    /// through the access point", so the location is mounted under that path.
    Efs { access_point_arn: Option<String> },
    /// Amazon FSx.
    Fsx,
}

/// One side of a transfer that is a file system, as a phase addresses it.
#[derive(Debug, Clone)]
pub struct FileSystemEndpoint {
    /// The service holding the file system.
    owner: FileSystemOwner,
    /// The file system's own id, as the location's file system ARN names it.
    file_system_id: String,
    /// The location's `Subdirectory`, as the request spelled it.
    subdirectory: String,
    /// The directory of the file system this location is mounted at: an absolute, resolved
    /// path ending in `/`, so an entry's path is this followed by its key relative to the
    /// location.
    directory: String,
    /// The one tree the file system holds, once this side has been mounted — and `None`
    /// for a side nothing was mounted at, which holds no entries.
    files: Option<MountedFiles>,
}

/// A handle onto the files of one file system, as the service that owns it hands them over.
#[derive(Debug, Clone)]
enum MountedFiles {
    Efs(::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::MountedFileSystem),
    Fsx(::service_com_amazonaws_fsx_awssimbaapiservice_v20180301::state::MountedFileSystem),
}

impl MountedFiles {
    /// The tree itself, for the one read or write about to be made on it.
    fn files(&self) -> MutexGuard<'_, ShellVolume> {
        match self {
            Self::Efs(mounted) => mounted.files(),
            Self::Fsx(mounted) => mounted.files(),
        }
    }
}

/// The file-system side of a transfer the location `location` names, when it names a
/// location whose data is the files of a file system — and `None` for every other kind,
/// whose data is held by something outside this emulator (an agent-mounted file server, a
/// third-party object store) and which therefore has no files here to read or write.
///
/// Nothing is mounted yet: resolving the file system against the service that owns it needs
/// the engine, which [`FileSystemEndpoint::mount`] is called with once this service's own
/// store is no longer locked.
pub(super) fn file_system_endpoint(location: &Location) -> Option<FileSystemEndpoint> {
    let (owner, filesystem_arn) = match &location.config {
        LocationConfig::Efs(config) => (
            FileSystemOwner::Efs {
                access_point_arn: config.access_point_arn.clone(),
            },
            config.filesystem_arn.as_str(),
        ),
        LocationConfig::FsxLustre(config) => (FileSystemOwner::Fsx, config.filesystem_arn.as_str()),
        _ => return None,
    };
    let file_system_id =
        ::service_common::arn::resource_id_of_type(filesystem_arn, FILE_SYSTEM_RESOURCE_TYPE)
            .filter(|id| !id.is_empty())?;
    let subdirectory = location
        .subdirectory
        .clone()
        .unwrap_or_else(|| ROOT_DIRECTORY.to_string());
    Some(FileSystemEndpoint {
        owner,
        file_system_id: file_system_id.to_string(),
        directory: directory_under(ROOT_DIRECTORY, &subdirectory),
        subdirectory,
        files: None,
    })
}

/// The directory a location mounted at `subdirectory` of a tree rooted at `root` addresses:
/// an absolute, resolved path ending in `/`.
///
/// `root` is the file system's own root for a location that reaches it directly, and the
/// path an access point enforces for one that reaches it through one. A `Subdirectory`
/// spelled with any number of leading or trailing slashes names the same directory, which is
/// how every other reading of that member in this service treats it.
fn directory_under(root: &str, subdirectory: &str) -> String {
    let under = subdirectory.trim_matches('/');
    let joined = format!("{}/{under}", root.trim_end_matches('/'));
    let resolved = resolved_path(&joined).unwrap_or_else(|| ROOT_DIRECTORY.to_string());
    if resolved == ROOT_DIRECTORY {
        return ROOT_DIRECTORY.to_string();
    }
    format!("{resolved}/")
}

impl FileSystemEndpoint {
    /// Mount this side's file system: the files the service that OWNS it hands over, and the
    /// directory this location is mounted at inside them.
    ///
    /// A file system that service does not hold — one never created, or deleted since the
    /// location was stored — and an emulator with that service not mounted at all leave this
    /// side with nothing mounted, which is a side holding no entries.
    ///
    /// Call it with NO guard of this service's store held: it takes the owning store's lock.
    pub(super) fn mount<Eng: Send + Sync + 'static>(&mut self, engine: &Eng) {
        let (root, files) = match &self.owner {
            // An access point IS the view into the file system: it "applies an operating
            // system user and group, and a file system path, to any file system request made
            // through the access point", so a location reaching the file system through one
            // is mounted under that path, and the files behind it are the file system's own.
            // Both are read off the access point the way every other component that mounts
            // one reads them.
            FileSystemOwner::Efs {
                access_point_arn: Some(access_point_arn),
            } => {
                let mounted =
                    ::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::mount_access_point(
                        engine,
                        access_point_arn,
                        SystemTime::now(),
                    );
                match mounted {
                    Some(access_point) if access_point.file_system_id == self.file_system_id => (
                        access_point.root_directory.clone(),
                        Some(MountedFiles::Efs(access_point.files)),
                    ),
                    // An access point of ANOTHER file system is not a view into this
                    // location's file system at all, and one this emulator cannot resolve
                    // establishes nothing about the files behind it.
                    _ => (ROOT_DIRECTORY.to_string(), None),
                }
            }
            FileSystemOwner::Efs {
                access_point_arn: None,
            } => (
                ROOT_DIRECTORY.to_string(),
                ::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::mount_file_system(
                    engine,
                    &self.file_system_id,
                )
                .map(MountedFiles::Efs),
            ),
            FileSystemOwner::Fsx => (
                ROOT_DIRECTORY.to_string(),
                ::service_com_amazonaws_fsx_awssimbaapiservice_v20180301::state::mount_file_system(
                    engine,
                    &self.file_system_id,
                )
                .map(MountedFiles::Fsx),
            ),
        };
        if files.is_none() {
            // Visible to an operator: a side with nothing mounted transfers nothing, which is
            // otherwise indistinguishable from a file system that holds no files.
            ::tracing::debug!(
                file_system = %self.file_system_id,
                "a transfer location's file system could not be mounted, so that side of the \
                 transfer holds no entries"
            );
        }
        self.directory = directory_under(&root, &self.subdirectory);
        self.files = files;
    }

    /// The entries this side holds under the directory it is mounted at, by path relative to
    /// that directory — what the two sides of a transfer are matched on.
    ///
    /// Only FILES are entries with bytes to move: a directory of the tree is not one, exactly
    /// as a key naming a folder in an object store is not. Bounded by
    /// [`MAX_OBJECTS_PER_SIDE`], the resource guard every side of a transfer is enumerated
    /// under.
    pub(super) fn listing(&self) -> Listing {
        let Some(mounted) = self.files.as_ref() else {
            return Listing::new();
        };
        let files = mounted.files();
        let mut found = Listing::new();
        for (path, contents) in files.stored_bytes() {
            let Some(relative) = path.strip_prefix(self.directory.as_str()) else {
                continue;
            };
            if relative.is_empty() {
                continue;
            }
            found.insert(
                relative.to_string(),
                ListedObject {
                    relative_key: relative.to_string(),
                    key: path.to_string(),
                    size: i64::try_from(contents.len()).unwrap_or(i64::MAX),
                    // The digest OF THE BYTES, so comparing two sides compares content: the
                    // same digest an object store derives an entity tag for a single write
                    // from, which is what makes a file and an object comparable at all.
                    etag: hex::encode(Md5::digest(contents)),
                    last_modified: files
                        .facts(path)
                        .map(|facts| modification_time(facts.modified)),
                },
            );
            if found.len() >= MAX_OBJECTS_PER_SIDE {
                break;
            }
        }
        found
    }

    /// The entry `object` read off this side: the bytes a transfer moves.
    ///
    /// A file system keeps no object metadata and no tag set beside a file, so what a read of
    /// one carries across is its bytes alone. A file the tree no longer holds is one this
    /// emulator got no answer about, which establishes nothing and moves nothing.
    pub(super) fn read(&self, object: &ListedObject) -> Result<SourceObject, SourceUnreadable> {
        let files = self.files.as_ref().ok_or(SourceUnreadable::NoAnswer)?;
        let body = files
            .files()
            .read_bytes(&object.key)
            .ok_or(SourceUnreadable::NoAnswer)?;
        Ok(SourceObject {
            body,
            ..SourceObject::default()
        })
    }

    /// Write `body` into this side at `relative_key`, under the directory this location is
    /// mounted at, and answer whether the file system took the write.
    ///
    /// The directories above the file are made first — a file system holds a file in a
    /// directory, so a transfer of `deep/b.txt` creates `deep/` — and a write past what the
    /// file system holds does not happen, which is a file this transfer did not move.
    pub(super) fn write(&self, relative_key: &str, body: &[u8]) -> bool {
        let Some(mounted) = self.files.as_ref() else {
            return false;
        };
        let path = format!("{}{relative_key}", self.directory);
        let mut files = mounted.files();
        if let Some(parent) = parent_path(&path) {
            if !files.make_directories(&parent) {
                return false;
            }
        }
        files.write_bytes(&path, body, false)
    }

    /// Remove the entry `object` from this side, and answer whether it is gone.
    pub(super) fn remove(&self, object: &ListedObject) -> bool {
        self.files
            .as_ref()
            .is_some_and(|mounted| mounted.files().remove_file(&object.key))
    }
}

/// A file's modification time as a transfer carries it across: whole seconds since the epoch,
/// the unit a modification time is kept in — the same form the other side of a transfer
/// states one in ([`super::last_modified_metadata_value`]).
fn modification_time(at: SystemTime) -> String {
    at.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a location is mounted at its `Subdirectory` of the tree it reaches — the file
    /// system's root for a location that names none — however the request spelled that path,
    /// and the directory it addresses is an absolute path ending in `/`.
    ///
    /// The rows span what the rule generalises over: the root, a one-level and a nested
    /// subdirectory, each spelled with and without its surrounding slashes, and a path
    /// resolved against an access point's own root.
    #[test]
    fn a_location_is_mounted_at_its_subdirectory_of_the_tree() {
        let rows = [
            ("the file system root", "/", "/", "/"),
            ("no subdirectory at all", "/", "", "/"),
            ("a subdirectory with both slashes", "/", "/keep/", "/keep/"),
            ("a subdirectory with neither slash", "/", "keep", "/keep/"),
            ("a nested subdirectory", "/", "/keep/deep/", "/keep/deep/"),
            ("an access point's own root", "/app", "/", "/app/"),
            ("a subdirectory under one", "/app", "/keep/", "/app/keep/"),
            ("a nested access point root", "/app/data/", "keep", "/app/data/keep/"),
        ];
        for (case, root, subdirectory, expected) in rows {
            let directory = directory_under(root, subdirectory);
            assert_eq!(
                directory, expected,
                "case {case:?}: expected the location to be mounted at {expected:?}, got \
                 {directory:?}"
            );
        }
    }

    /// RULE: the entries a file-system side holds are the files under the directory it is
    /// mounted at, relativized to it — nothing above it, nothing from a sibling subtree —
    /// and a write lands under that same directory.
    #[test]
    fn a_side_holds_exactly_the_files_under_its_own_directory() {
        let mounted =
            ::service_com_amazonaws_fsx_awssimbaapiservice_v20180301::state::MountedFileSystem::empty_for_tests();
        {
            let mut files = mounted.files();
            assert!(files.make_directories("/keep/deep"), "the tree must be made");
            assert!(files.make_directories("/skip"), "the tree must be made");
            assert!(
                files.write("/keep/a.txt", "a", false)
                    && files.write("/keep/deep/b.txt", "bb", false)
                    && files.write("/skip/c.txt", "ccc", false),
                "the files must be written"
            );
        }

        let rows = [
            (
                "the whole file system",
                "/",
                vec!["keep/a.txt", "keep/deep/b.txt", "skip/c.txt"],
            ),
            ("one subtree", "/keep/", vec!["a.txt", "deep/b.txt"]),
            ("a deeper subtree", "/keep/deep/", vec!["b.txt"]),
            ("the sibling subtree", "/skip/", vec!["c.txt"]),
            ("a directory the tree does not hold", "/absent/", vec![]),
        ];
        for (case, subdirectory, expected) in rows {
            let endpoint = FileSystemEndpoint {
                owner: FileSystemOwner::Fsx,
                file_system_id: "fs-00000000000000001".to_string(),
                subdirectory: subdirectory.to_string(),
                directory: directory_under("/", subdirectory),
                files: Some(MountedFiles::Fsx(mounted.clone())),
            };
            let held: Vec<String> = endpoint.listing().into_keys().collect();
            assert_eq!(
                held, expected,
                "case {case:?}: expected the entries {expected:?}, got {held:?}"
            );
        }

        // A write lands under the side's own directory, with the directories above it made.
        let endpoint = FileSystemEndpoint {
            owner: FileSystemOwner::Fsx,
            file_system_id: "fs-00000000000000001".to_string(),
            subdirectory: "/keep/".to_string(),
            directory: directory_under("/", "/keep/"),
            files: Some(MountedFiles::Fsx(mounted.clone())),
        };
        assert!(
            endpoint.write("written/d.txt", b"dddd"),
            "case \"a write under the mounted directory\": the file system must take it"
        );
        assert_eq!(
            mounted.files().read("/keep/written/d.txt").as_deref(),
            Some("dddd"),
            "case \"a write under the mounted directory\": expected the bytes under /keep/"
        );

        // A side with nothing mounted holds no entries, takes no write and reads nothing.
        let unmounted = FileSystemEndpoint {
            owner: FileSystemOwner::Fsx,
            file_system_id: "fs-00000000000000002".to_string(),
            subdirectory: "/".to_string(),
            directory: ROOT_DIRECTORY.to_string(),
            files: None,
        };
        assert!(
            unmounted.listing().is_empty(),
            "case \"nothing mounted\": expected no entries"
        );
        assert!(
            !unmounted.write("a.txt", b"a"),
            "case \"nothing mounted\": expected no write to be taken"
        );
    }
}
