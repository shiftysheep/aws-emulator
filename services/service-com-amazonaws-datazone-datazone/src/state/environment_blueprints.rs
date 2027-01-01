// SPDX-License-Identifier: CC0-1.0

//! Environment blueprints: the blueprints a domain holds, the catalog Amazon DataZone
//! itself defines, and the views the operations that report one render it with.
//!
//! A blueprint is what an environment is created FROM — an environment profile names one
//! (`environmentBlueprintIdentifier`, smithy_query operation="CreateEnvironmentProfile") —
//! and the blueprints Amazon DataZone provides are "managed by Amazon DataZone"
//! (smithy_query(query="doc", shape="ListEnvironmentBlueprintsInput", member="managed")).
//! Such a blueprint is not created by any call: it is registered in a domain as part of
//! creating the domain, which is why `ListEnvironmentBlueprints` answers from a domain
//! nothing has written to and why a caller discovers a blueprint's id by listing rather
//! than by remembering one. A blueprint a CALLER creates (`CreateEnvironmentBlueprint`,
//! still a scaffold) is stored in the same per-domain map beside them, with
//! [`EnvironmentBlueprint::managed`] false, so one map answers both halves of the
//! `managed` filter.
//!
//! SOURCE for the catalog: the service model declares no shape for the blueprints the
//! service ships — it models the blueprint API, not the catalog behind it — so the names
//! and what each one enables are the ones the Amazon DataZone user guide documents for the
//! custom AWS service, the data lake and the data warehouse blueprint
//! (<https://docs.aws.amazon.com/datazone/latest/userguide/datazone-blueprints.html>).
//! Every domain holds exactly these, so nothing here is keyed to one request, and each
//! name satisfies `EnvironmentBlueprintName`'s modelled `^[\w -]+$` over 1..64 characters
//! (smithy_query shape="EnvironmentBlueprintName").

use std::collections::BTreeMap;

use super::{date_time, ComAmazonawsDatazoneDatazoneState};

/// The `provider` of a blueprint Amazon DataZone defines: "The provider of the blueprint"
/// (smithy_query(query="doc", shape="EnvironmentBlueprintSummary", member="provider")) is
/// the service itself for every blueprint it manages.
pub const BLUEPRINT_PROVIDER_AMAZON_DATAZONE: &str = "Amazon DataZone";

/// How many environment blueprints this emulator stores in ONE domain.
///
/// AWS publishes no quota for them, so this is a CHOSEN bound, the size the other
/// per-domain collections of this store take. The managed catalog below is a fixed handful;
/// the bound is what a `CreateEnvironmentBlueprint` handler has to apply to the
/// caller-created blueprints it adds beside them, refusing past it with that operation's
/// own `ServiceQuotaExceededException` rather than letting a create loop grow the
/// emulator's heap without limit. That handler is still a scaffold with an issue of its
/// own, so nothing on the wire grows this map today.
pub const MAX_ENVIRONMENT_BLUEPRINTS_PER_DOMAIN: usize = 50;

/// One environment blueprint the SERVICE defines: the name it is published under, and what
/// the user guide documents it enables.
#[derive(Debug, Clone, Copy)]
pub struct ManagedEnvironmentBlueprint {
    /// The `EnvironmentBlueprintName` it is listed under.
    pub name: &'static str,
    /// The blueprint's `description` — what publishing through it gets you.
    pub description: &'static str,
}

/// Every environment blueprint Amazon DataZone manages, in name order.
///
/// See this module's own documentation for where the catalog comes from. A blueprint is
/// listed here exactly when the service owns it, so this one list decides both what a new
/// domain holds and what the `managed` filter reports.
pub const MANAGED_ENVIRONMENT_BLUEPRINTS: &[ManagedEnvironmentBlueprint] = &[
    ManagedEnvironmentBlueprint {
        // The blueprint an environment that brings EXISTING AWS resources into a project
        // is created from — the one a client resolves before it configures a subscription
        // target or publishes from a resource it already owns.
        name: "CustomAwsService",
        description: "Enables you to bring your own AWS resources into an environment, so \
                      that data held in them can be published and subscription targets \
                      configured for it.",
    },
    ManagedEnvironmentBlueprint {
        name: "DefaultDataLake",
        description: "Enables you to publish data from the AWS Glue Data Catalog and \
                      Amazon S3 and to query it with Amazon Athena.",
    },
    ManagedEnvironmentBlueprint {
        name: "DefaultDataWarehouse",
        description: "Enables you to publish data from Amazon Redshift and to query it \
                      with the Amazon Redshift query editor.",
    },
];

/// One stored environment blueprint of one domain.
#[derive(Debug, Clone)]
pub struct EnvironmentBlueprint {
    /// The blueprint's own `EnvironmentBlueprintId` — the identifier
    /// `GetEnvironmentBlueprint` addresses one by and an environment profile names —
    /// minted by [`ComAmazonawsDatazoneDatazoneState::mint_id`], so the blueprints of two
    /// domains never share an id even where they share a name.
    pub id: String,
    /// The domain this blueprint is registered in.
    pub domain_id: String,
    pub name: String,
    pub description: Option<String>,
    /// "The provider of the blueprint", which is
    /// [`BLUEPRINT_PROVIDER_AMAZON_DATAZONE`] for every blueprint the service manages.
    pub provider: String,
    /// Whether Amazon DataZone manages this blueprint, which is what the `managed` filter
    /// of a listing narrows by: true for the catalog above, false for a blueprint a
    /// caller created.
    pub managed: bool,
    /// Where the CloudFormation template this blueprint provisions its environments from
    /// is addressed ([`environment_blueprint_template_url`]).
    pub template_url: String,
    /// The `BlueprintCategory` the blueprint carries, when it has one: the only member the
    /// model declares is `TOOLING` (smithy_query shape="BlueprintCategory"), which is the
    /// category a caller may ask `CreateEnvironmentBlueprint` for. Nothing documents the
    /// managed data lake or data warehouse blueprint as being in it, so each of them
    /// carries none and a read reports the member absent rather than inventing a category.
    pub blueprint_category: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl EnvironmentBlueprint {
    /// When this blueprint was registered, as the modelled `createdAt` timestamp.
    #[must_use]
    pub fn created_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.created_at_ms)
    }

    /// When it last changed, as the modelled `updatedAt` timestamp.
    #[must_use]
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.updated_at_ms)
    }

    /// The blueprint's `provisioningProperties`, the member every report of a blueprint
    /// marks REQUIRED (smithy_query shape="EnvironmentBlueprintSummary").
    ///
    /// `ProvisioningProperties` is a union whose one member is `cloudFormation`
    /// (smithy_query shape="ProvisioningProperties"), carrying the template URL the
    /// provisioning reads the blueprint's template from, so what a blueprint of this store
    /// reports there is the address its own template is served at HERE
    /// ([`environment_blueprint_template_url`]) — an address on the endpoint the caller is
    /// already talking to, never a location of AWS's own that this process does not answer
    /// on.
    #[must_use]
    pub fn provisioning_properties(&self) -> crate::ops::types::ProvisioningProperties {
        crate::ops::types::ProvisioningProperties::cloudFormation(
            crate::ops::types::CloudFormationProperties {
                template_url: self.template_url.clone(),
            },
        )
    }

    /// This blueprint as the modelled `EnvironmentBlueprintSummary` a listing reports it
    /// with.
    ///
    /// Every member is read off the stored record, so a listing cannot describe a
    /// blueprint differently from the read that resolves the same id.
    #[must_use]
    pub fn summary(&self) -> crate::ops::types::EnvironmentBlueprintSummary {
        crate::ops::types::EnvironmentBlueprintSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            provider: self.provider.clone(),
            provisioning_properties: self.provisioning_properties(),
            created_at: Some(self.created_at()),
            updated_at: Some(self.updated_at()),
            blueprint_category: self.blueprint_category.clone(),
        }
    }
}

/// The request path the blueprint `blueprint_id` of the domain `domain_id` is served at:
/// the one the model binds for a read of it (`/v2/domains/{domainIdentifier}
/// /environment-blueprints/{identifier}`, smithy_query
/// operation="GetEnvironmentBlueprint").
///
/// Both identifiers are constrained by the model at the request boundary (`DomainId`
/// `^dzd[-_][a-zA-Z0-9_-]{1,36}$`, `EnvironmentBlueprintId` `^[a-zA-Z0-9_-]{1,36}$`), so
/// every character either can carry is already a path character and neither needs
/// escaping.
#[must_use]
pub fn environment_blueprint_path(domain_id: &str, blueprint_id: &str) -> String {
    format!("/v2/domains/{domain_id}/environment-blueprints/{blueprint_id}")
}

/// Where a client reaches the template of the blueprint `blueprint_id` of `domain_id`: the
/// endpoint THIS emulator is served at (`endpoint_base`) followed by that blueprint's own
/// path.
///
/// A blueprint's `provisioningProperties` has to report a template location
/// ([`EnvironmentBlueprint::provisioning_properties`]), and a URL a response hands out for a
/// caller to FETCH out of this emulator has to lead back to where the caller is already
/// talking rather than to a host this emulator does not answer on. This emulator provisions
/// from the blueprint record it stores rather than from an object in storage, so the location
/// reported is that record's own address, which this service serves.
#[must_use]
pub fn environment_blueprint_template_url(
    endpoint_base: &str,
    domain_id: &str,
    blueprint_id: &str,
) -> String {
    format!(
        "{}{}",
        endpoint_base.trim_end_matches('/'),
        environment_blueprint_path(domain_id, blueprint_id)
    )
}

/// The environment blueprints a NEW domain is created holding: one stored record per
/// blueprint Amazon DataZone manages ([`MANAGED_ENVIRONMENT_BLUEPRINTS`]), keyed by the id
/// minted for it.
///
/// Each is registered at the instant the domain was — the service registered it as part of
/// creating the domain — and its id is minted from `store`, so no two blueprints in this
/// process share one and the blueprints of two domains of the same name are still distinct
/// resources. `endpoint_base` is the endpoint this emulator answers on, which is what the
/// blueprint's template address names.
#[must_use]
pub fn managed_environment_blueprints(
    store: &mut ComAmazonawsDatazoneDatazoneState,
    domain_id: &str,
    endpoint_base: &str,
    now: i64,
) -> BTreeMap<String, EnvironmentBlueprint> {
    MANAGED_ENVIRONMENT_BLUEPRINTS
        .iter()
        .map(|managed| {
            let id = store.mint_id(now);
            (
                id.clone(),
                EnvironmentBlueprint {
                    template_url: environment_blueprint_template_url(
                        endpoint_base,
                        domain_id,
                        &id,
                    ),
                    id,
                    domain_id: domain_id.to_string(),
                    name: managed.name.to_string(),
                    description: Some(managed.description.to_string()),
                    provider: BLUEPRINT_PROVIDER_AMAZON_DATAZONE.to_string(),
                    managed: true,
                    blueprint_category: None,
                    created_at_ms: now,
                    updated_at_ms: now,
                },
            )
        })
        .collect()
}
