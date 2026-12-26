// SPDX-License-Identifier: CC0-1.0

//! The STUDIO LIFECYCLE CONFIGURATION slice of this service's state: the record
//! `CreateStudioLifecycleConfig` writes, `DescribeStudioLifecycleConfig` replays,
//! `ListStudioLifecycleConfigs` pages over and `DeleteStudioLifecycleConfig` releases,
//! with the ARN kind the family mints and matches, the bound on the store, the sentence a
//! name nothing is stored under is refused with, and what still USES a configuration a
//! delete would drop.
//!
//! Its own file, like the other resource slices here, so the parent module stays inside
//! the project's file-length limit. Every name is re-exported from [`super`], so a handler
//! keeps naming `crate::state::…`.

use super::*;
use crate::ops::types::UserSettings;

/// The ARN resource kind a Studio Lifecycle Configuration carries, i.e. the `<kind>` in
/// [`resource_arn`]. Fixed by `StudioLifecycleConfigArn`'s modelled pattern
/// (`^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:studio-lifecycle-config/.*|None)$`),
/// and named once here so the create, the readers and the delete mint and match the same
/// ARN.
pub const STUDIO_LIFECYCLE_CONFIG_ARN_KIND: &str = "studio-lifecycle-config";

/// See [`MODEL_QUOTA`]. Bounds the Studio Lifecycle Configuration store the same way, so a
/// caller varying `StudioLifecycleConfigName` cannot grow it without end.
pub const STUDIO_LIFECYCLE_CONFIG_QUOTA: usize = 1_000;

/// The entity label this service's refusals name a Studio Lifecycle Configuration by —
/// the resource TYPE name, one word, as the service spells it in those sentences (the same
/// way [`MODEL_PACKAGE_GROUP_ENTITY`] spells its kind).
pub const STUDIO_LIFECYCLE_CONFIG_ENTITY: &str = "StudioLifecycleConfig";

/// The entity label the NOT-FOUND sentence of this resource names it by, which is the kind
/// WITHOUT the `Studio` prefix: the service words that one sentence about the lifecycle
/// configuration itself, not about the Studio family member it belongs to, where the
/// in-use refusal keeps the full [`STUDIO_LIFECYCLE_CONFIG_ENTITY`].
pub const LIFECYCLE_CONFIG_ENTITY: &str = "LifecycleConfig";

/// How this service states a `StudioLifecycleConfigName` no record is stored under: the
/// entity, then the ARN the requested name resolves to in the Region the request signed
/// for IN SQUARE BRACKETS, then `does not exist.` — the sentence the Studio family of
/// resources words this fact with ([`domain_not_found`], [`user_profile_not_found`]),
/// closing period included.
///
/// Stated once so the reader, the delete and the tag path that resolve the same name word
/// the one fact the same way.
pub fn studio_lifecycle_config_not_found(region: &str, name: &str) -> String {
    format!(
        "{LIFECYCLE_CONFIG_ENTITY} [{}] does not exist.",
        resource_arn(region, STUDIO_LIFECYCLE_CONFIG_ARN_KIND, name)
    )
}

/// How `DeleteStudioLifecycleConfig` states that the configuration is still attached to
/// something: the ARN whose deletion was asked for, then what has to be released first —
/// the two preconditions the operation documents ("there must be no running apps using the
/// Lifecycle Configuration. You must also remove the Lifecycle Configuration from
/// UserSettings in all Domains and UserProfiles").
pub fn studio_lifecycle_config_in_use(arn: &str) -> String {
    format!(
        "{STUDIO_LIFECYCLE_CONFIG_ENTITY} [{arn}] is in use. There must be no running apps \
         using the Lifecycle Configuration, and it must be removed from UserSettings in all \
         Domains and UserProfiles before it can be deleted."
    )
}

/// A Studio Lifecycle Configuration created by `CreateStudioLifecycleConfig`, as
/// `DescribeStudioLifecycleConfig` replays it and `ListStudioLifecycleConfigs` summarises
/// it.
///
/// AWS returns a lifecycle configuration ready the moment it is created — the resource
/// carries no status member at all (`smithy_query` shape=StudioLifecycleConfigDetails) —
/// so there is no clock-owed transition to settle here, only the two timestamps. The
/// script is held exactly as the create sent it (`StudioLifecycleConfigContent` is
/// base64-encoded by the caller), because the reader replays that content byte for byte.
#[derive(Debug, Clone)]
pub struct StudioLifecycleConfig {
    pub name: String,
    pub arn: String,
    pub content: String,
    pub app_type: String,
    pub tags: Vec<Tag>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another Studio Lifecycle Configuration fits, i.e. the store is below
    /// [`STUDIO_LIFECYCLE_CONFIG_QUOTA`].
    pub fn studio_lifecycle_configs_below_quota(&self) -> bool {
        self.studio_lifecycle_configs.len() < STUDIO_LIFECYCLE_CONFIG_QUOTA
    }

    /// Whether anything this account holds still USES the lifecycle configuration `arn`
    /// names — what `DeleteStudioLifecycleConfig` weighs before dropping the record.
    ///
    /// A configuration is in use while an app that still RUNS was launched with it in its
    /// resource spec (an app whose teardown has been asked for stands in nothing's way,
    /// [`App::is_released`]), and while a domain's default user settings or a user
    /// profile's user settings still list it for one of the app types that take a
    /// lifecycle configuration.
    pub fn studio_lifecycle_config_is_in_use(&self, arn: &str) -> bool {
        let used_by_a_running_app = self.apps.values().any(|app| {
            !app.is_released()
                && app
                    .resource_spec
                    .as_ref()
                    .and_then(|spec| spec.lifecycle_config_arn.as_deref())
                    == Some(arn)
        });
        used_by_a_running_app
            || self
                .domains
                .values()
                .any(|domain| user_settings_name_lifecycle_config(&domain.default_user_settings, arn))
            || self.user_profiles.values().any(|profile| {
                profile.user_settings.as_ref().is_some_and(|settings| {
                    user_settings_name_lifecycle_config(settings, arn)
                })
            })
    }
}

/// Whether `settings` attach the lifecycle configuration `arn` names to any app type.
///
/// The app settings that take one are the four whose shapes carry `LifecycleConfigArns`
/// (`smithy_query` shape=UserSettings: `JupyterServerAppSettings`,
/// `KernelGatewayAppSettings`, `CodeEditorAppSettings`, `JupyterLabAppSettings`) — the
/// same four app types `StudioLifecycleConfigAppType` names — plus the built-in lifecycle
/// configuration the two Studio app settings single one out as.
fn user_settings_name_lifecycle_config(settings: &UserSettings, arn: &str) -> bool {
    let attached = |arns: Option<&Vec<String>>| {
        arns.is_some_and(|attached| attached.iter().any(|attached| attached == arn))
    };
    attached(
        settings
            .jupyter_server_app_settings
            .as_ref()
            .and_then(|app| app.lifecycle_config_arns.as_ref()),
    ) || attached(
        settings
            .kernel_gateway_app_settings
            .as_ref()
            .and_then(|app| app.lifecycle_config_arns.as_ref()),
    ) || attached(
        settings
            .code_editor_app_settings
            .as_ref()
            .and_then(|app| app.lifecycle_config_arns.as_ref()),
    ) || attached(
        settings
            .jupyter_lab_app_settings
            .as_ref()
            .and_then(|app| app.lifecycle_config_arns.as_ref()),
    ) || settings
        .code_editor_app_settings
        .as_ref()
        .and_then(|app| app.built_in_lifecycle_config_arn.as_deref())
        == Some(arn)
        || settings
            .jupyter_lab_app_settings
            .as_ref()
            .and_then(|app| app.built_in_lifecycle_config_arn.as_deref())
            == Some(arn)
}
