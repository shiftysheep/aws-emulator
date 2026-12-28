// SPDX-License-Identifier: CC0-1.0

//! Whether the S3 Files file system a sandbox is asked to MOUNT can be mounted at all.
//!
//! A `filesystemConfigurations` entry naming an `s3FilesConfiguration` asks the session to
//! mount an access point of one Amazon S3 Files file system
//! (`smithy_query(query="shape",shape="S3FilesConfiguration")`). A file system is mounted
//! through a MOUNT TARGET — the endpoint its clients mount it at — so a file system that
//! has none cannot be mounted by anything, and a sandbox configured against one would be
//! created promising a mount that can never happen. AWS refuses such a create at the
//! write, with the operation's modelled `ValidationException` (HTTP 400), and this
//! emulator does the same: the client fixes the file system first rather than discovering
//! the misconfiguration when a session starts.
//!
//! The file system is NOT this service's resource: it belongs to Amazon S3 Files, which
//! owns its mount targets too. So the question is answered out of THAT service's own store
//! on the one engine every service of this emulator shares — the store
//! `s3files:CreateMountTarget` writes and `s3files:ListMountTargets` answers from — exactly
//! as this crate resolves a memory's Kinesis stream
//! ([`super::memory_stream_delivery`]). Nothing here opens a socket and nothing leaves the
//! process.
//!
//! GROUNDED in what that store holds: a `fileSystemArn` it has no file system for is
//! evidence of nothing — naming a file system that does not exist is a different condition
//! from naming one with no mount target — so nothing is refused for it here, and an
//! emulator with no S3 Files beside this service refuses nothing.
//!
//! One reading for both sandbox families that take the member (`CreateBrowser`,
//! `CreateCodeInterpreter`), so neither can admit a mount the other refuses.

use ::service_com_amazonaws_s3files_s3files::state as s3_files_store;

use crate::ops::types::{
    S3FilesConfiguration, ToolsFileSystemConfiguration, ValidationException,
    ValidationExceptionField,
};

use super::{sandbox_filesystems::FILESYSTEM_CONFIGURATIONS_MEMBER, VALIDATION_REASON_FIELD_VALIDATION_FAILED};

/// What AWS answers a sandbox create whose S3 Files file system has no mount target. The
/// whole sentence is fixed text: it states the condition and the resource class it holds
/// of, and carries nothing of the request.
pub const S3_FILES_WITHOUT_A_MOUNT_TARGET: &str =
    "No mount targets found for the S3 Files file system associated with the access point";

/// The modelled refusal of a sandbox whose S3 Files file system cannot be mounted.
///
/// The member that failed is named in the `fieldList` the shape declares for exactly that,
/// the way every other refusal of this member is reported
/// ([`super::refusal_for_filesystem_configurations`]).
fn file_system_has_no_mount_target() -> ValidationException {
    ValidationException {
        message: S3_FILES_WITHOUT_A_MOUNT_TARGET.to_string(),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: FILESYSTEM_CONFIGURATIONS_MEMBER.to_string(),
            message: S3_FILES_WITHOUT_A_MOUNT_TARGET.to_string(),
        }]),
    }
}

/// The S3 Files configurations of a `filesystemConfigurations` list, in the order the
/// request carried them: the EFS entries beside them name a file system of another
/// service, which this reading says nothing about.
fn s3_files_entries(
    requested: &[ToolsFileSystemConfiguration],
) -> impl Iterator<Item = &S3FilesConfiguration> {
    requested.iter().filter_map(|one| match one {
        ToolsFileSystemConfiguration::s3FilesConfiguration(configuration) => Some(configuration),
        ToolsFileSystemConfiguration::efsConfiguration(_) => None,
    })
}

/// The modelled refusal a `filesystemConfigurations` list earns because one of the S3
/// Files file systems it names has no mount target, or `None` when every file system the
/// owning service holds for it has one.
///
/// Called with no guard of this service's own store held: it reads another service's
/// store.
pub fn refusal_for_unmountable_s3_files<Eng: Send + Sync + 'static>(
    engine: &Eng,
    requested: Option<&[ToolsFileSystemConfiguration]>,
) -> Option<ValidationException> {
    let requested = requested?;
    let s3_files = s3_files_store::service_state(engine)?;
    let store = s3_files.lock();
    let unmountable = s3_files_entries(requested).any(|configuration| {
        // The file system the access point belongs to, as the service that owns it holds
        // it — looked up by the ARN the request carried, which is the identifier that
        // service minted for it.
        let Some(file_system) = store
            .file_systems
            .values()
            .find(|held| held.file_system_arn == configuration.file_system_arn)
        else {
            return false;
        };
        // A mount target is the file system's ENDPOINT: one of them is all it takes for
        // the file system to be mountable, so the read asks only whether the owner holds
        // one for it.
        !store
            .mount_targets
            .values()
            .any(|mount_target| mount_target.file_system_id == file_system.file_system_id)
    });
    unmountable.then(file_system_has_no_mount_target)
}
