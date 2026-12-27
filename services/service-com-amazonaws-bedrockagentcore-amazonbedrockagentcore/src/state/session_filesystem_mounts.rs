// SPDX-License-Identifier: CC0-1.0

//! The FILESYSTEMS a tools session mounts: what `filesystemConfigurations` names, and
//! whether what it names exists.
//!
//! `StartCodeInterpreterSession` and `StartBrowserSession` both carry
//! `filesystemConfigurations` — "the file system configurations for the session" — and each
//! entry of it is a `ToolsFileSystemConfiguration`: an `efsConfiguration` naming an Amazon EFS
//! access point, or an `s3FilesConfiguration` naming an S3 access point, each with the
//! `mountPath` the session mounts it at (source: `smithy_query(query="shape",
//! shape="ToolsFileSystemConfiguration,EfsConfiguration,S3FilesConfiguration")`).
//!
//! A mount is a claim about ANOTHER component's resource, so this plane does not take it on
//! trust: an EFS access point is created, reported and deleted through Amazon EFS
//! (`CreateAccessPoint` / `DescribeAccessPoints` / `DeleteAccessPoint`) and nothing this
//! plane serves creates one, so a configuration naming an access point that service holds
//! none of names a filesystem that cannot be mounted — and a session that cannot mount the
//! filesystem it was asked for is not started at all. This is the idiom the sibling planes
//! already use for a resource another component owns ([`super::browser::browser_availability`],
//! [`super::payment_manager_availability`]): a request naming what the owner's own read does
//! not return is refused rather than served.
//!
//! An `s3FilesConfiguration` names an access point in the `s3files` ARN namespace, which no
//! component of this emulator owns a record of, so nothing is resolved for one: this module
//! reports what each entry names and judges only the mounts whose owner is here.

use service_com_amazonaws_efs_magnolioapiservice_v20150201 as efs;

use crate::ops::types::ToolsFileSystemConfiguration;

/// The wire name of the member a session's filesystems arrive in, as a `fieldList` entry
/// names one.
pub const FILESYSTEM_CONFIGURATIONS_MEMBER: &str = "filesystemConfigurations";

/// Which service owns the access point one configured mount names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MountOwner {
    /// Amazon EFS, which this emulator holds the access points of.
    Efs,
    /// The `s3files` access point namespace, which no component of this emulator owns.
    S3Files,
}

/// One entry of `filesystemConfigurations`, whichever member of the union carried it: what it
/// mounts, where it mounts it, and who owns the access point it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredMount {
    pub owner: MountOwner,
    pub access_point_arn: String,
    pub mount_path: String,
    pub file_system_arn: String,
}

/// What each entry of `configurations` mounts, in the order the request listed them.
///
/// One reading of the union for every caller — the resolution below, and the comparison a
/// replayed `clientToken` is judged by — so no two of them can read a configured mount
/// differently.
#[must_use]
pub fn configured_mounts(
    configurations: Option<&Vec<ToolsFileSystemConfiguration>>,
) -> Vec<ConfiguredMount> {
    configurations
        .map(|entries| entries.iter().map(configured_mount).collect())
        .unwrap_or_default()
}

/// One entry as [`ConfiguredMount`].
fn configured_mount(configuration: &ToolsFileSystemConfiguration) -> ConfiguredMount {
    match configuration {
        ToolsFileSystemConfiguration::efsConfiguration(efs_configuration) => ConfiguredMount {
            owner: MountOwner::Efs,
            access_point_arn: efs_configuration.access_point_arn.clone(),
            mount_path: efs_configuration.mount_path.clone(),
            file_system_arn: efs_configuration.file_system_arn.clone(),
        },
        ToolsFileSystemConfiguration::s3FilesConfiguration(s3_configuration) => ConfiguredMount {
            owner: MountOwner::S3Files,
            access_point_arn: s3_configuration.access_point_arn.clone(),
            mount_path: s3_configuration.mount_path.clone(),
            file_system_arn: s3_configuration.file_system_arn.clone(),
        },
    }
}

/// Why no session may be started for a request: a filesystem it asked to mount cannot be
/// mounted.
///
/// Carries the member that named it and the whole sentence, so the start operation only
/// decides which of its own modelled errors it travels in — the shape the sibling
/// session-resource resolutions already hand a start
/// ([`super::UnresolvedSessionObject`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmountableFilesystem {
    /// The request member the unmountable configuration arrived in.
    pub member: String,
    pub message: String,
}

/// How this plane words a configuration whose filesystem cannot be mounted because the
/// resources it names are not there.
///
/// RECORDED, and the whole sentence is FIXED text, quotation marks included: the refusal names
/// NEITHER the file system NOR the access point — it states the class of failure (a mount that
/// did not happen), what the caller is to verify (that both resources exist) and where the
/// troubleshooting guidance for this runtime is. Nothing of the request is interpolated, so a
/// caller keyed on the sentence reads the same one whichever resource of the pair is missing.
#[must_use]
pub fn mount_resource_not_found_message() -> String {
    MOUNT_RESOURCE_NOT_FOUND_MESSAGE.to_string()
}

/// See [`mount_resource_not_found_message`]: the sentence itself, as AWS serializes it — the
/// enclosing quotation marks are part of the message.
pub const MOUNT_RESOURCE_NOT_FOUND_MESSAGE: &str = "\"EFS mount failed: resource not found. \
     Verify the file system and access point exist. For troubleshooting, see \
     https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/runtime-troubleshooting.html\"";

/// The sentence a start is refused with when the component that owns access points could not
/// be reached, which is this emulator's fault and not the request's.
pub const EFS_STORE_UNAVAILABLE: &str =
    "the shared engine does not carry Amazon EFS's state, so no access point can be resolved";

/// What the resolution of a configured mount established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MountAvailability {
    /// The owner holds the access point, so a session may mount it.
    Held,
    /// The owner holds no access point of that ARN, so there is nothing to mount.
    Unknown,
    /// Nothing was established: the component that owns it could not be reached.
    StoreUnavailable,
}

/// Whether the access point `access_point_arn` names is one Amazon EFS holds, read off the
/// component that OWNS access points.
///
/// An access point whose deletion the CLOCK has already made due is gone whether or not EFS
/// has reclaimed the record yet: the removal was owed at this instant even if nobody had
/// called, so this read answers for the access point as of now and writes nothing to another
/// component's store. The ARN is matched WHOLE, as EFS minted it: it carries the partition,
/// the region and the account the access point lives in, so an ARN that agrees only on the id
/// names an access point somewhere else.
pub fn efs_access_point_availability<Eng: Send + Sync + 'static>(
    engine: &Eng,
    access_point_arn: &str,
) -> MountAvailability {
    let Some(state) = efs::state::service_state(engine) else {
        return MountAvailability::StoreUnavailable;
    };
    let now = std::time::SystemTime::now();
    let store = state.lock();
    if store.access_points.values().any(|held| {
        held.access_point_arn == access_point_arn
            && !held.deleted_at.is_some_and(|due| due <= now)
    }) {
        MountAvailability::Held
    } else {
        MountAvailability::Unknown
    }
}

/// The pre-condition every call that STARTS a tools session keeps: each filesystem the
/// request asks to mount is one the component that owns it holds.
///
/// `Ok(())` when every configured mount resolves. `Err(unmountable)` is the refusal, naming
/// the member the configuration arrived in and the sentence for the access point that did not
/// resolve; a mount whose owner this emulator holds no records of is not judged at all.
pub fn filesystem_mounts_resolved<Eng: Send + Sync + 'static>(
    engine: &Eng,
    configurations: Option<&Vec<ToolsFileSystemConfiguration>>,
) -> Result<(), UnmountableFilesystem> {
    for mount in configured_mounts(configurations) {
        if mount.owner != MountOwner::Efs {
            continue;
        }
        match efs_access_point_availability(engine, &mount.access_point_arn) {
            MountAvailability::Held => continue,
            MountAvailability::Unknown => {
                return Err(UnmountableFilesystem {
                    member: FILESYSTEM_CONFIGURATIONS_MEMBER.to_string(),
                    message: mount_resource_not_found_message(),
                })
            }
            MountAvailability::StoreUnavailable => {
                return Err(UnmountableFilesystem {
                    member: FILESYSTEM_CONFIGURATIONS_MEMBER.to_string(),
                    message: EFS_STORE_UNAVAILABLE.to_string(),
                })
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{EfsConfiguration, S3FilesConfiguration};

    /// RULE: every entry of `filesystemConfigurations` is read as what it mounts, where and
    /// through whose access point, whichever member of the union carried it.
    #[test]
    fn each_configuration_is_read_as_what_it_mounts() {
        let configurations = vec![
            ToolsFileSystemConfiguration::efsConfiguration(EfsConfiguration {
                access_point_arn: "arn:aws:elasticfilesystem:us-east-1:000000000000:access-point/fsap-1"
                    .to_string(),
                mount_path: "/mnt/efs".to_string(),
                file_system_arn:
                    "arn:aws:elasticfilesystem:us-east-1:000000000000:file-system/fs-1".to_string(),
            }),
            ToolsFileSystemConfiguration::s3FilesConfiguration(S3FilesConfiguration {
                access_point_arn: "arn:aws:s3files:us-east-1:000000000000:file-system/fs-2/access-point/fsap-2"
                    .to_string(),
                mount_path: "/mnt/s3".to_string(),
                file_system_arn: "arn:aws:s3files:us-east-1:000000000000:file-system/fs-2"
                    .to_string(),
            }),
        ];
        let read = configured_mounts(Some(&configurations));
        // (case, the owner, the mount path)
        let rows: [(&str, MountOwner, &str); 2] = [
            ("the EFS entry", MountOwner::Efs, "/mnt/efs"),
            ("the S3 entry", MountOwner::S3Files, "/mnt/s3"),
        ];
        assert_eq!(
            read.len(),
            rows.len(),
            "expected one reading per entry, got {read:?}"
        );
        for (index, (case, owner, mount_path)) in rows.into_iter().enumerate() {
            assert_eq!(
                (read[index].owner, read[index].mount_path.as_str()),
                (owner, mount_path),
                "case {case:?}: got {:?}",
                read[index]
            );
        }
        assert!(
            configured_mounts(None).is_empty(),
            "a request naming no filesystem mounts none"
        );
    }

    /// RULE: the refusal of a mount whose resources are not there is one fixed sentence that
    /// names neither of them, so nothing of the request reaches it.
    #[test]
    fn the_refusal_names_neither_resource_of_the_mount() {
        let stated = mount_resource_not_found_message();
        // (case, the text the sentence must carry)
        let rows: [(&str, &str); 4] = [
            ("the failure class", "EFS mount failed: resource not found."),
            (
                "what the caller is to verify",
                "Verify the file system and access point exist.",
            ),
            (
                "where the guidance is",
                "https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/runtime-troubleshooting.html",
            ),
            ("the quotation marks AWS serializes it with", "\"EFS"),
        ];
        for (case, carried) in rows {
            assert!(
                stated.contains(carried),
                "case {case:?}: expected the sentence to carry {carried:?}, got {stated:?}"
            );
        }
        for named in [
            "arn:aws:elasticfilesystem:us-east-1:000000000000:access-point/fsap-0123456789abcdef0",
            "fsap-0123456789abcdef0",
            "fs-0123456789abcdef0",
        ] {
            assert!(
                !stated.contains(named),
                "case {named:?}: expected the sentence to name no resource of the request, got \
                 {stated:?}"
            );
        }
    }
}
