// SPDX-License-Identifier: CC0-1.0

//! What a task-definition volume that mounts an AMAZON EFS FILE SYSTEM declares: the member
//! Amazon ECS resolves when the registration leaves it out, the principal such a mount is made
//! as, and the readings the rest of this crate asks of such a volume.
//!
//! Two rules, both read off `EFSVolumeConfiguration`'s own documentation:
//!
//! * `rootDirectory` is "the directory within the Amazon EFS file system to mount as the root
//!   directory inside the host. If this parameter is omitted, the root of the Amazon EFS volume
//!   will be used. Specifying `/` will have the same effect as omitting this parameter" — the
//!   two spellings name ONE directory, so the registration stores the resolved one
//!   ([`defaulted_efs_volume_configuration`]) and every later read of the revision reports that
//!   directory rather than leaving each client to apply the default itself.
//! * `EFSAuthorizationConfig$iam` "determines whether to use the Amazon ECS task role defined in
//!   a task definition when mounting the Amazon EFS file system", so a mount that turns it on is
//!   made AS that role ([`super::efs_volume_authorization`]). A revision that turns it on and
//!   defines no task role names no principal the mount could be made as, and the registration is
//!   refused before any revision exists
//!   ([`efs_volume_authorization_violation`]).
//!
//! The readings here are the ones the derived members of a stored revision are read through: the
//! capabilities such a mount needs of the container instance it is placed on
//! ([`TaskDefinitionRecord::requires_attributes`]) and the launch types the revision was
//! validated against ([`TaskDefinitionRecord::compatibilities`]).

use super::*;
use crate::ops::types::EFSVolumeConfiguration;

/// The directory of the file system a volume mounts as its root when the registration named
/// none — "the root of the Amazon EFS volume", as the service that HOLDS the file system spells
/// that path. The same constant the mount itself is set up with
/// ([`super::container_volumes`]), so the resolved member and the mount cannot disagree.
pub const DEFAULT_EFS_ROOT_DIRECTORY: &str =
    ::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::ROOT_DIRECTORY;

/// `ClientException$message` for a registration whose Amazon EFS volume is mounted AS the task
/// role while the revision defines none.
///
/// RECORDED behaviour of `RegisterTaskDefinition`: one fixed sentence, naming neither the volume
/// it came from nor the member that turned the authorization on — the role the revision as a
/// whole is missing is the one thing the caller has to add.
pub const EFS_IAM_AUTHORIZATION_TASK_ROLE_MESSAGE: &str =
    "EFS IAM authorization requires a task role.";

/// The value a member of an Amazon EFS volume configuration carries when the feature it names is
/// TURNED ON, and the value it carries when it is not: the two members that are features of the
/// mount publish ONE pair of values between them — `EFSTransitEncryption` and
/// `EFSAuthorizationConfigIAM` are each `ENABLED` and `DISABLED`
/// (`smithy_query(query="shape", shape="com.amazonaws.ecs#EFSTransitEncryption")`,
/// `smithy_query(query="shape", shape="com.amazonaws.ecs#EFSAuthorizationConfigIAM")`), declared
/// in that order — so the pair is spelled once and read by every rule about either member.
pub const EFS_FEATURE_ENABLED: &str = "ENABLED";
/// See [`EFS_FEATURE_ENABLED`]: the value either member carries when the feature is off, which is
/// also the value each of them documents as its default ("If this parameter is omitted, the
/// default value of `DISABLED` is used").
pub const EFS_FEATURE_DISABLED: &str = "DISABLED";

/// Those two values in the order the enums DECLARE them, which is the order a refusal of a value
/// outside them states the supported values in.
pub const EFS_FEATURE_VALUES: [&str; 2] = [EFS_FEATURE_ENABLED, EFS_FEATURE_DISABLED];

/// Whether `configuration` has its mount made AS the task role — `EFSAuthorizationConfig$iam`
/// turned on, read the one way this crate reads that member
/// ([`super::efs_volume_authorization::iam_authorization_enabled`]), so the mount a launch
/// makes and the registration's own rule weigh the same value.
pub fn efs_mount_uses_task_role(configuration: &EFSVolumeConfiguration) -> bool {
    configuration
        .authorization_config
        .as_ref()
        .is_some_and(|authorization| {
            super::efs_volume_authorization::iam_authorization_enabled(authorization.iam.as_deref())
        })
}

/// Whether `configuration` states an AUTHORIZATION of its own: an access point the mount is made
/// through (`EFSAuthorizationConfig$accessPointId`, "the Amazon EFS access point ID to use") or
/// the task role it is made as.
///
/// A blank access point id names no access point, the reading every other member a derived
/// answer is read off is given.
pub fn efs_mount_states_authorization(configuration: &EFSVolumeConfiguration) -> bool {
    let names_an_access_point = configuration
        .authorization_config
        .as_ref()
        .and_then(|authorization| authorization.access_point_id.as_deref())
        .is_some_and(|access_point| !access_point.trim().is_empty());
    names_an_access_point || efs_mount_uses_task_role(configuration)
}

/// Whether the mount `configuration` describes is more than a plain NFS mount of the file system:
/// its data is encrypted in transit (`EFSVolumeConfiguration$transitEncryption`, "whether to use
/// encryption for Amazon EFS data in transit between the Amazon ECS host and the Amazon EFS
/// server"), or the mount is made under an authorization of its own
/// ([`efs_mount_states_authorization`]) — the two an access point and IAM authorization each
/// require ("If an access point is used, transit encryption must be on").
///
/// Such a mount is set up by the agent's own Amazon EFS utilities rather than mounted straight,
/// which is a capability of its own ([`super::ATTRIBUTE_EFS_AUTH`]). `transitEncryption` is read
/// against the pair above without regard to ASCII case, as every enum value this store reads back
/// is, and a member the registration left out turns nothing on ("If this parameter is omitted,
/// the default value of `DISABLED` is used").
pub fn efs_mount_needs_authorization_support(configuration: &EFSVolumeConfiguration) -> bool {
    let encrypted_in_transit = configuration
        .transit_encryption
        .as_deref()
        .is_some_and(|value| value.trim().eq_ignore_ascii_case(EFS_FEATURE_ENABLED));
    encrypted_in_transit || efs_mount_states_authorization(configuration)
}

/// Every Amazon EFS file system `volumes` mounts, in the order the volumes were declared.
pub fn efs_volume_configurations(
    volumes: &[Volume],
) -> impl Iterator<Item = &EFSVolumeConfiguration> {
    volumes
        .iter()
        .filter_map(|volume| volume.efs_volume_configuration.as_ref())
}

/// Whether any volume of the list mounts an Amazon EFS file system.
pub fn mounts_an_efs_file_system(volumes: &[Volume]) -> bool {
    efs_volume_configurations(volumes).next().is_some()
}

/// The refusal a registration earns for an Amazon EFS volume mounted AS the task role while the
/// revision defines none, or `None` when every such mount has a role to be made as.
///
/// Weighed over the WHOLE volume list, whichever position the volume sits at, and against the
/// task role the revision as a whole declares — a member that names nothing at all declares no
/// role ([`declared_task_role_arn`] is the same reading the role reference itself is resolved
/// through).
pub fn efs_volume_authorization_violation(
    volumes: &[Volume],
    task_role_arn: Option<&str>,
) -> Option<String> {
    let defines_a_task_role = declared_task_role_arn(task_role_arn).is_some();
    let mounted_as_the_task_role = efs_volume_configurations(volumes).any(efs_mount_uses_task_role);
    (!defines_a_task_role && mounted_as_the_task_role)
        .then(|| EFS_IAM_AUTHORIZATION_TASK_ROLE_MESSAGE.to_string())
}

/// ONE Amazon EFS volume configuration as a registration STORES it: the caller's own, with the
/// root directory resolved to the directory the mount is rooted at.
///
/// Nothing else is filled in: every other member of the configuration either carries its own
/// value or is absent because the caller declared none, and the member's documented default is
/// read where that member is used ([`super::container_volumes`]).
pub fn defaulted_efs_volume_configuration(
    configuration: &EFSVolumeConfiguration,
) -> EFSVolumeConfiguration {
    EFSVolumeConfiguration {
        root_directory: Some(match configuration.root_directory.as_deref() {
            Some(declared) if !declared.trim().is_empty() => declared.to_string(),
            _ => DEFAULT_EFS_ROOT_DIRECTORY.to_string(),
        }),
        ..configuration.clone()
    }
}

/// The member of an `efsVolumeConfiguration` whose value is a closed set, as the refusal below
/// NAMES it: the segment a validation path ends with, and the name the sentence states — a member
/// of the nested authorization configuration is named by that structure and its own name
/// together, so a caller is pointed at the member rather than at a name two structures share.
type EfsVolumeEnumMember = (&'static str, &'static str);

/// The members of an Amazon EFS volume configuration whose values are a closed set: whether the
/// mount is made as the task role (`EFSAuthorizationConfig$iam`) and whether its data is
/// encrypted in transit (`EFSVolumeConfiguration$transitEncryption`), each publishing
/// [`EFS_FEATURE_VALUES`].
const EFS_VOLUME_ENUM_MEMBERS: [EfsVolumeEnumMember; 2] = [
    (
        "iam",
        // The sentence names the nested structure and the member together.
        "authorizationConfig.iam",
    ),
    ("transitEncryption", "transitEncryption"),
];

/// The member a validation path steps into an Amazon EFS volume configuration at.
const EFS_VOLUME_CONFIGURATION_MEMBER: &str = "efsVolumeConfiguration";

/// `ClientException$message` for a member of an Amazon EFS volume configuration whose value is
/// outside that member's own value set, or `None` when `member_path` names no such member.
///
/// RECORDED behaviour of `RegisterTaskDefinition`: Amazon ECS words that condition about the
/// MEMBER rather than in the model's generic clause ([`enum_value_message`]) — the member as the
/// sentence names it and the values it supports, in the order the member's own enum declares them
/// — and answers it as the client error it is rather than as one bad parameter. The variable
/// parts are the member the path named and that member's own value set; nothing of the value the
/// request carried is quoted back.
pub fn efs_volume_enum_value_message(member_path: &str) -> Option<String> {
    let steps: Vec<&str> = member_path.split('.').collect();
    if !steps.contains(&EFS_VOLUME_CONFIGURATION_MEMBER) {
        return None;
    }
    let member = member_named(member_path);
    EFS_VOLUME_ENUM_MEMBERS
        .into_iter()
        // The row applies where the path named that member AND really stepped through every
        // structure the sentence names it under, so a member of one structure is never stated
        // under another's name.
        .find(|(segment, named)| {
            *segment == member && named.split('.').all(|step| steps.contains(&step))
        })
        .map(|(_, named)| {
            format!(
                "The {named} value is not valid. Supported values are {}.",
                stated_values(&EFS_FEATURE_VALUES)
            )
        })
}

/// A value set as a refusal of this kind STATES it: the values in the order they are given,
/// separated by commas and joined by `and` before the last — the form a recorded sentence lists
/// the two values of these members in.
fn stated_values(accepted: &[&str]) -> String {
    match accepted {
        [] => String::new(),
        [only] => (*only).to_string(),
        [leading @ .., last] => format!("{} and {last}", leading.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::EFSAuthorizationConfig;

    /// One Amazon EFS volume over `configuration`.
    fn efs_volume(name: &str, configuration: EFSVolumeConfiguration) -> Volume {
        Volume {
            name: Some(name.to_string()),
            efs_volume_configuration: Some(configuration),
            ..Volume::default()
        }
    }

    /// An Amazon EFS volume configuration naming the file system and nothing else.
    fn file_system(id: &str) -> EFSVolumeConfiguration {
        EFSVolumeConfiguration {
            file_system_id: id.to_string(),
            ..EFSVolumeConfiguration::default()
        }
    }

    /// The same configuration with `iam` as the registration wrote it.
    fn authorized(id: &str, iam: Option<&str>, access_point: Option<&str>) -> EFSVolumeConfiguration {
        EFSVolumeConfiguration {
            authorization_config: Some(EFSAuthorizationConfig {
                access_point_id: access_point.map(str::to_string),
                iam: iam.map(str::to_string),
            }),
            ..file_system(id)
        }
    }

    /// RULE: a stored Amazon EFS volume carries the directory the mount is rooted at — the one
    /// the registration named, else the root of the file system, the two spellings the member
    /// documents as having the same effect.
    #[test]
    fn the_root_directory_a_registration_left_out_is_resolved_to_the_file_systems_root() {
        // (case, the rootDirectory the registration declared, the one the revision stores)
        let rows: &[(&str, Option<&str>, &str)] = &[
            ("no root directory at all", None, DEFAULT_EFS_ROOT_DIRECTORY),
            ("the root named as the member allows", Some("/"), "/"),
            ("a subtree of the file system", Some("/payloads"), "/payloads"),
            ("a nested subtree", Some("/payloads/in"), "/payloads/in"),
            // A member spelling nothing names no directory, so it resolves like an absent one.
            ("an empty root directory", Some(""), DEFAULT_EFS_ROOT_DIRECTORY),
            ("a blank root directory", Some("   "), DEFAULT_EFS_ROOT_DIRECTORY),
        ];
        for (case, declared, expected) in rows {
            let configuration = EFSVolumeConfiguration {
                root_directory: declared.map(str::to_string),
                ..file_system("fs-0123456789abcdef0")
            };
            let stored = defaulted_efs_volume_configuration(&configuration);
            assert_eq!(
                stored.root_directory.as_deref(),
                Some(*expected),
                "case {case:?}: expected the stored rootDirectory to be {expected:?}, got {:?}",
                stored.root_directory
            );
            assert_eq!(
                stored.file_system_id, configuration.file_system_id,
                "case {case:?}: the file system the volume names must be stored unchanged, got \
                 {:?}",
                stored.file_system_id
            );
        }
    }

    /// RULE: a mount made as the task role needs the revision to define one, whichever volume of
    /// the list asks for it; a mount that is not made as the task role needs none.
    #[test]
    fn an_iam_authorized_mount_needs_a_task_role() {
        let role = Some("arn:aws:iam::000000000000:role/task");
        // (case, the volume list, the task role the revision declares, refused)
        let rows: &[(&str, Vec<Volume>, Option<&str>, bool)] = &[
            ("no volumes at all", vec![], None, false),
            (
                "a file system with no authorization configuration",
                vec![efs_volume("shared", file_system("fs-0"))],
                None,
                false,
            ),
            (
                "an access point with no IAM setting",
                vec![efs_volume("shared", authorized("fs-0", None, Some("fsap-0")))],
                None,
                false,
            ),
            (
                "IAM authorization turned off",
                vec![efs_volume("shared", authorized("fs-0", Some("DISABLED"), None))],
                None,
                false,
            ),
            (
                "IAM authorization turned on with no task role",
                vec![efs_volume("shared", authorized("fs-0", Some("ENABLED"), None))],
                None,
                true,
            ),
            (
                "IAM authorization turned on with a task role",
                vec![efs_volume("shared", authorized("fs-0", Some("ENABLED"), None))],
                role,
                false,
            ),
            (
                "IAM authorization turned on through an access point, with no task role",
                vec![efs_volume(
                    "shared",
                    authorized("fs-0", Some("ENABLED"), Some("fsap-0")),
                )],
                None,
                true,
            ),
            (
                "the SECOND volume of the list turns it on",
                vec![
                    Volume {
                        name: Some("scratch".to_string()),
                        host: Some(HostVolumeProperties::default()),
                        ..Volume::default()
                    },
                    efs_volume("shared", authorized("fs-1", Some("ENABLED"), None)),
                ],
                None,
                true,
            ),
            (
                "a task role member spelling nothing",
                vec![efs_volume("shared", authorized("fs-0", Some("ENABLED"), None))],
                Some("   "),
                true,
            ),
        ];
        for (case, volumes, task_role, refused) in rows {
            let answer = efs_volume_authorization_violation(volumes, *task_role);
            assert_eq!(
                answer.as_deref(),
                refused.then_some(EFS_IAM_AUTHORIZATION_TASK_ROLE_MESSAGE),
                "case {case:?}: expected refused == {refused}, got {answer:?}"
            );
        }
    }

    /// RULE: the authorization reading a derived member is taken through holds of a mount through
    /// an access point and of one made as the task role, and of nothing else.
    #[test]
    fn a_mount_states_an_authorization_through_an_access_point_or_the_task_role() {
        // (case, the configuration, states an authorization)
        let rows: &[(&str, EFSVolumeConfiguration, bool)] = &[
            ("the file system alone", file_system("fs-0"), false),
            (
                "an authorization configuration with neither member",
                authorized("fs-0", None, None),
                false,
            ),
            (
                "an access point",
                authorized("fs-0", None, Some("fsap-0")),
                true,
            ),
            (
                "a blank access point id",
                authorized("fs-0", None, Some("  ")),
                false,
            ),
            (
                "IAM authorization alone",
                authorized("fs-0", Some("ENABLED"), None),
                true,
            ),
            (
                "IAM authorization turned off",
                authorized("fs-0", Some("DISABLED"), None),
                false,
            ),
            (
                "both an access point and IAM authorization",
                authorized("fs-0", Some("ENABLED"), Some("fsap-0")),
                true,
            ),
        ];
        for (case, configuration, expected) in rows {
            let actual = efs_mount_states_authorization(configuration);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// RULE: the mount the agent has to SET UP as more than a plain NFS mount is one whose data is
    /// encrypted in transit or that states an authorization of its own, and no other.
    #[test]
    fn a_mount_needs_authorization_support_when_it_is_encrypted_or_authorized() {
        /// The same configuration with `transitEncryption` as the registration wrote it.
        fn encrypted(
            mut configuration: EFSVolumeConfiguration,
            transit_encryption: Option<&str>,
        ) -> EFSVolumeConfiguration {
            configuration.transit_encryption = transit_encryption.map(str::to_string);
            configuration
        }

        // (case, the configuration, needs the agent to set the mount up)
        let rows: &[(&str, EFSVolumeConfiguration, bool)] = &[
            ("the file system alone", file_system("fs-0"), false),
            (
                "transit encryption turned on",
                encrypted(file_system("fs-0"), Some(EFS_FEATURE_ENABLED)),
                true,
            ),
            (
                "transit encryption turned on, spelled in another case",
                encrypted(file_system("fs-0"), Some("enabled")),
                true,
            ),
            (
                "transit encryption turned off",
                encrypted(file_system("fs-0"), Some(EFS_FEATURE_DISABLED)),
                false,
            ),
            (
                "transit encryption turned off, with an access point",
                encrypted(
                    authorized("fs-0", None, Some("fsap-0")),
                    Some(EFS_FEATURE_DISABLED),
                ),
                true,
            ),
            (
                "transit encryption turned on, with IAM authorization",
                encrypted(
                    authorized("fs-0", Some(EFS_FEATURE_ENABLED), None),
                    Some(EFS_FEATURE_ENABLED),
                ),
                true,
            ),
            (
                "an authorization configuration with neither member",
                authorized("fs-0", None, None),
                false,
            ),
        ];
        for (case, configuration, expected) in rows {
            let actual = efs_mount_needs_authorization_support(configuration);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// RULE: a value outside the set a member of an Amazon EFS volume configuration admits is
    /// refused about that member, named under the structure it sits in, with the values it
    /// supports — and the sentence is this member's alone, so a path naming any other member
    /// earns none of it.
    #[test]
    fn an_efs_volume_members_own_set_is_stated_about_that_member() {
        // (case, the validation path, the sentence it earns)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the IAM setting of a volume's authorization configuration",
                "volumes.0.member.efsVolumeConfiguration.authorizationConfig.iam",
                Some(
                    "The authorizationConfig.iam value is not valid. Supported values are ENABLED \
                     and DISABLED.",
                ),
            ),
            (
                "the same member on a later volume of the list",
                "volumes.3.member.efsVolumeConfiguration.authorizationConfig.iam",
                Some(
                    "The authorizationConfig.iam value is not valid. Supported values are ENABLED \
                     and DISABLED.",
                ),
            ),
            (
                "another member of the same configuration",
                "volumes.0.member.efsVolumeConfiguration.transitEncryption",
                Some(
                    "The transitEncryption value is not valid. Supported values are ENABLED and \
                     DISABLED.",
                ),
            ),
            (
                "a member of another volume configuration",
                "volumes.0.member.dockerVolumeConfiguration.scope",
                None,
            ),
            (
                "a member named the same outside any volume",
                "authorizationConfig.iam",
                None,
            ),
            (
                "a member of the same name on another shape",
                "transitEncryption",
                None,
            ),
            ("a member of another shape entirely", "networkMode", None),
        ];
        for (case, path, expected) in rows {
            let actual = efs_volume_enum_value_message(path);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
