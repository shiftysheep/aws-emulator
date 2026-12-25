// SPDX-License-Identifier: CC0-1.0

//! Environment blueprint CONFIGURATIONS: what a domain has been configured to provision one
//! of its environment blueprints with, and the views the operations that report one render
//! it with.
//!
//! A configuration is written for one blueprint of one domain
//! (`/v2/domains/{domainIdentifier}/environment-blueprint-configurations
//! /{environmentBlueprintIdentifier}`, smithy_query
//! operation="PutEnvironmentBlueprintConfiguration"), so the records are kept in one
//! per-domain map keyed by that `EnvironmentBlueprintId` and go with the domain when it is
//! deleted. The write is a PUT: it states the whole configuration of that blueprint, so a
//! second write replaces what the first one stated rather than merging into it, and the
//! record keeps the instant the FIRST write created it beside the instant the latest one
//! changed it.
//!
//! The configuration carries no status member at all
//! (smithy_query(query="shape",shape="EnvironmentBlueprintConfigurationItem")), so a written
//! configuration is settled at once and owes the clock no transition.
//!
//! The resource configurations a write carries arrive WITHOUT an identifier
//! (`PutResourceConfiguration`) and are reported WITH one (`ResourceConfiguration$identifier`
//! is required, smithy_query(query="shape",shape="ResourceConfiguration")), so the service
//! mints that identifier. A rewrite that still names a resource configuration keeps the
//! identifier already minted for it ([`resource_configurations_after_write`]), so an
//! identifier a caller has been handed goes on resolving to the same resource configuration.

use super::{date_time, ComAmazonawsDatazoneDatazoneState};

/// One stored environment blueprint configuration of one domain.
#[derive(Debug, Clone)]
pub struct EnvironmentBlueprintConfiguration {
    /// The domain the configuration is written in.
    pub domain_id: String,
    /// The blueprint it configures — the `EnvironmentBlueprintId` of a blueprint the domain
    /// holds, which the handler resolves against those blueprints before storing anything.
    pub environment_blueprint_id: String,
    /// The Regions the blueprint is enabled in, as the write stated them: the one member
    /// the write marks required, so a configuration always carries the list (which may be
    /// empty, `EnabledRegionList`'s modelled length being 0..).
    pub enabled_regions: Vec<String>,
    /// The role the provisioning of an environment made from this blueprint assumes, absent
    /// while no write named one: a member the caller did not send is not an empty one, and
    /// a report of the configuration reproduces that difference.
    pub provisioning_role_arn: Option<String>,
    pub manage_access_role_arn: Option<String>,
    pub environment_role_permission_boundary: Option<String>,
    /// The Region-keyed parameters the write carried, stored exactly as they were sent.
    pub regional_parameters: Option<std::collections::HashMap<String, std::collections::HashMap<String, String>>>,
    /// The Region-agnostic parameters the write carried. The write takes them
    /// (`globalParameters`) and no report of a configuration declares a member for them, so
    /// they are stored as written and reported by nothing: the store holds what the service
    /// was told rather than dropping it.
    pub global_parameters: Option<std::collections::HashMap<String, String>>,
    /// The resource configurations of the blueprint, each carrying the identifier this
    /// service minted for it ([`resource_configurations_after_write`]).
    pub resource_configurations: Option<Vec<crate::ops::types::ResourceConfiguration>>,
    pub provisioning_configurations: Option<Vec<crate::ops::types::ProvisioningConfiguration>>,
    pub allow_user_provided_configurations: Option<bool>,
    /// When the FIRST write of this blueprint's configuration created it; kept by every
    /// later write, which changes [`Self::updated_at_ms`] alone.
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl EnvironmentBlueprintConfiguration {
    /// When the configuration was first written, as the modelled `createdAt` timestamp.
    #[must_use]
    pub fn created_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.created_at_ms)
    }

    /// When it was last written, as the modelled `updatedAt` timestamp — its creation until
    /// a second write changes it.
    #[must_use]
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.updated_at_ms)
    }

    /// This configuration as the answer `PutEnvironmentBlueprintConfiguration` reports the
    /// write with.
    ///
    /// Built from the STORED record rather than from the request, so the write reports
    /// exactly what the read below then answers.
    #[must_use]
    pub fn put_output(&self) -> crate::ops::types::PutEnvironmentBlueprintConfigurationOutput {
        crate::ops::types::PutEnvironmentBlueprintConfigurationOutput {
            domain_id: self.domain_id.clone(),
            environment_blueprint_id: self.environment_blueprint_id.clone(),
            provisioning_role_arn: self.provisioning_role_arn.clone(),
            environment_role_permission_boundary: self.environment_role_permission_boundary.clone(),
            manage_access_role_arn: self.manage_access_role_arn.clone(),
            enabled_regions: Some(self.enabled_regions.clone()),
            regional_parameters: self.regional_parameters.clone(),
            allow_user_provided_configurations: self.allow_user_provided_configurations,
            created_at: Some(self.created_at()),
            updated_at: Some(self.updated_at()),
            resource_configurations: self.resource_configurations.clone(),
            provisioning_configurations: self.provisioning_configurations.clone(),
        }
    }

    /// This configuration as the answer `GetEnvironmentBlueprintConfiguration` reports it
    /// with: the same members the write answered, read off the same stored record, so the
    /// two cannot describe one configuration differently.
    #[must_use]
    pub fn get_output(&self) -> crate::ops::types::GetEnvironmentBlueprintConfigurationOutput {
        let written = self.put_output();
        crate::ops::types::GetEnvironmentBlueprintConfigurationOutput {
            domain_id: written.domain_id,
            environment_blueprint_id: written.environment_blueprint_id,
            provisioning_role_arn: written.provisioning_role_arn,
            environment_role_permission_boundary: written.environment_role_permission_boundary,
            manage_access_role_arn: written.manage_access_role_arn,
            enabled_regions: written.enabled_regions,
            regional_parameters: written.regional_parameters,
            allow_user_provided_configurations: written.allow_user_provided_configurations,
            created_at: written.created_at,
            updated_at: written.updated_at,
            resource_configurations: written.resource_configurations,
            provisioning_configurations: written.provisioning_configurations,
        }
    }

    /// This configuration as ONE entry of the page
    /// `ListEnvironmentBlueprintConfigurations` serves.
    ///
    /// `EnvironmentBlueprintConfigurationItem` declares the same members the single-resource
    /// report does (smithy_query(query="shape",shape="EnvironmentBlueprintConfigurationItem")),
    /// and the entry is built from the SAME stored record through [`Self::put_output`], so a
    /// configuration listed and the same configuration read one by one cannot be described
    /// differently.
    #[must_use]
    pub fn item(&self) -> crate::ops::types::EnvironmentBlueprintConfigurationItem {
        let written = self.put_output();
        crate::ops::types::EnvironmentBlueprintConfigurationItem {
            domain_id: written.domain_id,
            environment_blueprint_id: written.environment_blueprint_id,
            provisioning_role_arn: written.provisioning_role_arn,
            environment_role_permission_boundary: written.environment_role_permission_boundary,
            manage_access_role_arn: written.manage_access_role_arn,
            enabled_regions: written.enabled_regions,
            regional_parameters: written.regional_parameters,
            allow_user_provided_configurations: written.allow_user_provided_configurations,
            created_at: written.created_at,
            updated_at: written.updated_at,
            resource_configurations: written.resource_configurations,
            provisioning_configurations: written.provisioning_configurations,
        }
    }
}

/// The resource configurations a write leaves the configuration holding: one
/// `ResourceConfiguration` per `PutResourceConfiguration` the write carried, in the order it
/// carried them, each with an identifier.
///
/// A resource configuration is named within its blueprint's configuration
/// (`PutResourceConfiguration$name` is required), so a rewrite that names one the
/// configuration already holds is the SAME resource configuration and keeps the identifier
/// already minted for it; one the stored configuration does not hold gets a fresh identifier
/// from `store`. `None` for a write that carried no `resourceConfigurations` member at all,
/// so an absent member stays absent rather than being reported as an empty list.
#[must_use]
pub fn resource_configurations_after_write(
    store: &mut ComAmazonawsDatazoneDatazoneState,
    stored: Option<&[crate::ops::types::ResourceConfiguration]>,
    requested: Option<&[crate::ops::types::PutResourceConfiguration]>,
    now: i64,
) -> Option<Vec<crate::ops::types::ResourceConfiguration>> {
    let requested = requested?;
    Some(
        requested
            .iter()
            .map(|configuration| crate::ops::types::ResourceConfiguration {
                identifier: stored
                    .unwrap_or_default()
                    .iter()
                    .find(|held| held.name == configuration.name)
                    .map_or_else(|| store.mint_id(now), |held| held.identifier.clone()),
                name: configuration.name.clone(),
                description: configuration.description.clone(),
                region: configuration.region.clone(),
                parameters: configuration.parameters.clone(),
            })
            .collect(),
    )
}
