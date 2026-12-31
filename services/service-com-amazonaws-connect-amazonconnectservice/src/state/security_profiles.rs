// SPDX-License-Identifier: CC0-1.0

//! The security profiles of an instance: the record `CreateSecurityProfile` writes and the
//! projection `DescribeSecurityProfile` reports.
//!
//! One concern, so one file. The store hangs off the instance the security profiles belong
//! to, the same way every other resource inside an instance is kept, so an instance's delete
//! drops its security profiles with it.
//!
//! A security profile names the permissions the agents holding it are granted and the
//! restrictions their access is narrowed by. A profile a caller mints is
//! [`SECURITY_PROFILE_TYPE_CUSTOMER_MANAGED`]: the model's `SecurityProfileType`
//! (`smithy_query(query="shape",shape="SecurityProfileType")` -> AWS_MANAGED,
//! CUSTOMER_MANAGED) tells the profiles an instance is provisioned with from the ones a
//! caller created, and a create answers for the latter.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use crate::ops::types::{AIAgent, Application, DataClassificationAccessControlConfiguration,
    FlowModule, GranularAccessControlConfiguration, SecurityProfile, SecurityProfileItem,
    SecurityProfileSummary};

use super::{map_out, tags_out, to_date_time, InstanceRecord};

/// How many security profiles one instance holds before `CreateSecurityProfile` refuses with
/// the modelled `LimitExceededException`. The emulator's own bound on the store, for the
/// reason [`super::INSTANCE_QUOTA`] gives; released by deleting a profile.
pub const SECURITY_PROFILES_PER_INSTANCE_QUOTA: usize = 500;

/// The segment a security profile's ARN adds to its instance's own: AWS publishes a security
/// profile as `arn:…:instance/<InstanceId>/security-profile/<SecurityProfileId>`.
pub const SECURITY_PROFILE_SEGMENT: &str = "security-profile";

/// The `SecurityProfileType` of a profile a caller created, from
/// `com.amazonaws.connect#SecurityProfileType` (see this module's header): the other value of
/// that enum belongs to the profiles the instance itself is provisioned with.
pub const SECURITY_PROFILE_TYPE_CUSTOMER_MANAGED: &str = "CUSTOMER_MANAGED";

/// The `SecurityProfileType` of a profile the INSTANCE itself is provisioned with: the other
/// member of the enum named in this module's header, and what tells one of AWS's own profiles
/// from one a caller minted.
pub const SECURITY_PROFILE_TYPE_AWS_MANAGED: &str = "AWS_MANAGED";

/// The names of the security profiles every new Connect instance is born with.
///
/// AWS stands a new instance up with its own managed security profiles, so a listing answers
/// with that set on an instance nobody has created a profile in — which is what lets a client
/// discover the profile to grant a new agent before it has created one of its own. The Amazon
/// Connect Administrator Guide ("Security profiles", the default security profiles a new
/// instance is provisioned with) is the source of every name below; the Smithy model states
/// the operations and not the inventory, so the requirement this encodes is those names and
/// the [`SECURITY_PROFILE_TYPE_AWS_MANAGED`] type they carry, while the identifiers are minted
/// per instance and are no part of it.
pub const DEFAULT_SECURITY_PROFILE_NAMES: [&str; 4] =
    ["Admin", "Agent", "CallCenterManager", "QualityAnalyst"];

/// The page size `ListSecurityProfiles` cuts when the caller sends no `MaxResults`: the value
/// its own page-size member documents
/// (`smithy_query(query="operation",operation="ListSecurityProfiles")` -> `MaxResults` — "The
/// maximum number of results to return per page. The default MaxResult size is 100.").
pub const LIST_SECURITY_PROFILES_DEFAULT_PAGE_SIZE: usize = 100;

/// The resource names a security profile may apply hierarchy restrictions to, as the model
/// documents them on the member
/// (`smithy_query(query="doc",shape="SecurityProfile",member="HierarchyRestrictedResources")`
/// -> "Following are acceptable ResourceNames: User."): a name outside this set describes a
/// restriction on nothing Connect can restrict.
pub const HIERARCHY_RESTRICTED_RESOURCE_NAMES: [&str; 1] = ["User"];

/// The first entry of `resource_names` that is not one of
/// [`HIERARCHY_RESTRICTED_RESOURCE_NAMES`], or `None` when every entry is one of them — the
/// one rule every operation that takes a security profile's hierarchy restrictions applies.
#[must_use]
pub fn unsupported_hierarchy_restricted_resource(resource_names: &[String]) -> Option<&str> {
    resource_names
        .iter()
        .map(String::as_str)
        .find(|name| !HIERARCHY_RESTRICTED_RESOURCE_NAMES.contains(name))
}

/// One stored security profile, inside its instance.
#[derive(Debug, Clone)]
pub struct SecurityProfileRecord {
    /// `SecurityProfileId`: this profile's identifier, and this record's key in the instance.
    pub id: String,
    /// `SecurityProfileArn`: the instance's own ARN plus the security-profile segment and this
    /// identifier.
    pub arn: String,
    /// `SecurityProfileName`: unique within the instance, which is what makes a same-name
    /// create a duplicate.
    pub name: String,
    pub description: Option<String>,
    /// The permissions the profile grants, as created — what `ListSecurityProfilePermissions`
    /// pages over.
    pub permissions: Vec<String>,
    /// The tags a resource must carry for this profile to reach it, as created.
    pub allowed_access_control_tags: BTreeMap<String, String>,
    /// The resource names those tag restrictions apply to, as created.
    pub tag_restricted_resources: Vec<String>,
    /// The resource names the hierarchy restriction applies to, as created.
    pub hierarchy_restricted_resources: Vec<String>,
    /// The hierarchy group the profile's access is narrowed to, when it names one.
    pub allowed_access_control_hierarchy_group_id: Option<String>,
    /// The granular access control in force on the profile: what the create or update named,
    /// with the sub-structures it left out filled in by the service's own defaults
    /// ([`applied_granular_access_control`]). Every profile carries one, so a read reports the
    /// configuration in force rather than nothing at all.
    pub granular_access_control_configuration: GranularAccessControlConfiguration,
    /// The third-party applications the profile gives access to, as created — what
    /// `ListSecurityProfileApplications` reports.
    pub applications: Vec<Application>,
    /// The flow modules an AI agent holding this profile may invoke, as created.
    pub allowed_flow_modules: Vec<FlowModule>,
    /// The AI agents the profile gives access to, as created.
    pub allowed_ai_agents: Vec<AIAgent>,
    /// `Type`: [`SECURITY_PROFILE_TYPE_CUSTOMER_MANAGED`] for a profile a caller minted.
    pub profile_type: String,
    pub tags: BTreeMap<String, String>,
    pub last_modified_time: SystemTime,
    pub last_modified_region: String,
}

/// The granular access control the service puts in force for a security profile the request
/// described with `requested`.
///
/// The sub-structures the request named are kept as it named them, and each one it left out is
/// filled in by the service's own default: a profile is always under a data-classification
/// configuration, which defaults to allowing no classification at all, while the data-table
/// sub-structure has no default and stays absent until a request names one. One function, so a
/// create and an update apply the one rule and a read never has to decide what an absent
/// sub-structure meant.
///
/// Grounded in a recorded read of a security profile created WITHOUT any granular access
/// control, which carries the data-classification sub-structure with an empty
/// allowed-classification list and no data-table sub-structure.
#[must_use]
pub fn applied_granular_access_control(
    requested: Option<GranularAccessControlConfiguration>,
) -> GranularAccessControlConfiguration {
    let mut applied = requested.unwrap_or_default();
    let classifications = applied
        .data_classification_access_control_configuration
        .get_or_insert_with(DataClassificationAccessControlConfiguration::default);
    classifications
        .allowed_data_classifications
        .get_or_insert_with(Vec::new);
    applied
}

impl SecurityProfileRecord {
    /// The record one of the profiles an instance is PROVISIONED with is stored as
    /// ([`DEFAULT_SECURITY_PROFILE_NAMES`]): the profile `name`, under the identifier `id` and
    /// the instance-scoped `arn` built from it, modified at `now` in `region`.
    ///
    /// Stored exactly like a profile a caller created, so every reader answers for it out of
    /// the instance's own records and a delete drops it; reported as AWS managed, which is what
    /// tells it from one a caller minted.
    ///
    /// It carries no permission of its own: which permissions AWS grants each managed profile
    /// is published in the Administrator Guide rather than stated by this service's model, so
    /// the record claims none rather than inventing a set.
    #[must_use]
    pub fn aws_managed(
        id: String,
        arn: String,
        name: &str,
        now: SystemTime,
        region: String,
    ) -> Self {
        Self {
            id,
            arn,
            name: name.to_string(),
            description: None,
            permissions: Vec::new(),
            allowed_access_control_tags: BTreeMap::new(),
            tag_restricted_resources: Vec::new(),
            hierarchy_restricted_resources: Vec::new(),
            allowed_access_control_hierarchy_group_id: None,
            granular_access_control_configuration: applied_granular_access_control(None),
            applications: Vec::new(),
            allowed_flow_modules: Vec::new(),
            allowed_ai_agents: Vec::new(),
            profile_type: SECURITY_PROFILE_TYPE_AWS_MANAGED.to_string(),
            tags: BTreeMap::new(),
            last_modified_time: now,
            last_modified_region: region,
        }
    }

    /// The modelled `SecurityProfileSummary` shape a LISTING of this instance's security
    /// profiles reports for this record.
    ///
    /// Projected off the same stored record [`SecurityProfileRecord::to_security_profile`]
    /// reports, so a summary and a read of the same profile can never disagree: the summary
    /// carries the members the shape declares
    /// (`smithy_query(query="shape",shape="SecurityProfileSummary")` -> Id, Arn, Name,
    /// LastModifiedTime, LastModifiedRegion, Type) and every one of them is stored.
    #[must_use]
    pub fn to_summary(&self) -> SecurityProfileSummary {
        SecurityProfileSummary {
            id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
            r#type: Some(self.profile_type.clone()),
        }
    }

    /// The modelled `SecurityProfile` shape `DescribeSecurityProfile` returns for this
    /// record, inside the instance `instance_id` holding it.
    ///
    /// `OrganizationResourceId` is that instance's own identifier — the model targets
    /// `InstanceId` with it (`smithy_query(query="shape",shape="SecurityProfile")`) — so the
    /// read names the instance the profile lives in rather than keeping a second copy of it
    /// beside the record.
    ///
    /// The restriction members carry a modelled `@length` minimum of 0, so a profile created
    /// without any reports them empty rather than omitting them; `Tags` targets `TagMap`,
    /// whose minimum is 1, so an untagged profile reports no `Tags` member at all
    /// ([`tags_out`]). `GranularAccessControlConfiguration` is reported on EVERY profile: the
    /// service applies its own defaults to a profile created without one
    /// ([`applied_granular_access_control`]), so the stored configuration is always the one in
    /// force and the read states it.
    #[must_use]
    pub fn to_security_profile(&self, instance_id: &str) -> SecurityProfile {
        SecurityProfile {
            id: Some(self.id.clone()),
            organization_resource_id: Some(instance_id.to_string()),
            arn: Some(self.arn.clone()),
            security_profile_name: Some(self.name.clone()),
            description: self.description.clone(),
            tags: tags_out(&self.tags),
            allowed_access_control_tags: Some(
                map_out(&self.allowed_access_control_tags).unwrap_or_default(),
            ),
            tag_restricted_resources: Some(self.tag_restricted_resources.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
            hierarchy_restricted_resources: Some(self.hierarchy_restricted_resources.clone()),
            allowed_access_control_hierarchy_group_id: self
                .allowed_access_control_hierarchy_group_id
                .clone(),
            granular_access_control_configuration: Some(
                self.granular_access_control_configuration.clone(),
            ),
            r#type: Some(self.profile_type.clone()),
        }
    }
}

/// How many distinct ENTITIES of one instance may hold security-profile associations before
/// `AssociateSecurityProfiles` refuses another one.
///
/// The emulator's own bound on the store, for the reason [`super::INSTANCE_QUOTA`] gives: an
/// `EntityArn` is a value the CALLER chooses, so without a bound a caller could grow this map
/// without end by associating one profile with one new entity after another. Released by
/// disassociating every profile an entity holds, which drops that entity's entry. It bounds the
/// AI-agent entities only: a USER entity's association is kept on that user's own record, which
/// [`super::USERS_PER_INSTANCE_QUOTA`] already bounds.
pub const AI_AGENT_ASSOCIATIONS_PER_INSTANCE_QUOTA: usize = 500;

/// The security-profile identifiers a request's `SecurityProfiles` list names, in the order it
/// listed them and without the repeats a caller may have sent.
///
/// `SecurityProfileItem` carries one optional member, `Id`
/// (`smithy_query(query="shape",shape="SecurityProfileItem")`), so an entry naming no identifier
/// names no profile and is nothing to associate; one function, so the association and the
/// disassociation read that list the same way.
///
/// The walk is linear in the entries the request carried: the identifiers already taken are held
/// in a set rather than rescanned per entry. The list is bounded by its member either way
/// (`smithy_query(query="operation",operation="AssociateSecurityProfiles")` -> `SecurityProfiles`
/// `@length` min 1 max 10, refused at the request boundary), so neither the work nor the result
/// grows with anything a caller chooses.
#[must_use]
pub fn associated_security_profile_ids(security_profiles: &[SecurityProfileItem]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut taken: BTreeSet<&str> = BTreeSet::new();
    for item in security_profiles {
        if let Some(id) = item.id.as_ref() {
            if taken.insert(id.as_str()) {
                ids.push(id.clone());
            }
        }
    }
    ids
}

/// Whether the ARN `entity_arn` names a resource of the KIND `entity_type` declares — the one
/// rule both the association and the disassociation hold a request's two entity members to.
///
/// The two members describe ONE entity, so they have to agree: a `USER` entity is a user
/// account of a Connect instance, whose ARN is that instance's own plus the agent segment
/// ([`super::USER_SEGMENT`]), and an `AI_AGENT` entity is a resource of ANOTHER service, so its
/// ARN is any resource name that is not one of this service's users. A value that is no ARN at
/// all names no entity of either kind.
#[must_use]
pub fn entity_arn_is_of_type(entity_type: &str, entity_arn: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse(entity_arn) else {
        return false;
    };
    let names_a_user = arn.vendor == CONNECT_ARN_VENDOR && user_of_instance_arn(arn.resource);
    if entity_type == ENTITY_TYPE_USER {
        names_a_user
    } else {
        !names_a_user
    }
}

/// The service namespace an Amazon Connect ARN carries in its vendor field.
const CONNECT_ARN_VENDOR: &str = "connect";

/// The resource element an instance's own ARN carries before the identifier of the instance.
const INSTANCE_RESOURCE_TYPE: &str = "instance";

/// Whether the resource field `resource` of an Amazon Connect ARN names a USER of an instance
/// (`instance/<instanceId>/agent/<userId>`).
///
/// Which instance the user belongs to is not compared here: which instance a call acts on is
/// the request's own `InstanceId`, and the entity is resolved against that instance's records.
fn user_of_instance_arn(resource: &str) -> bool {
    let mut elements = resource.split('/');
    elements.next() == Some(INSTANCE_RESOURCE_TYPE)
        && elements.next().is_some_and(|id| !id.is_empty())
        && elements.next() == Some(super::USER_SEGMENT)
        && elements.next().is_some_and(|id| !id.is_empty())
        && elements.next().is_none()
}

/// The members of the modelled `EntityType`, the kinds of entity a security profile is
/// associated with (`smithy_query(query="shape",shape="EntityType")` -> USER, AI_AGENT): a USER
/// of the instance, and an AI AGENT of another service named by its ARN.
pub const ENTITY_TYPE_USER: &str = "USER";
/// See [`ENTITY_TYPE_USER`].
pub const ENTITY_TYPE_AI_AGENT: &str = "AI_AGENT";

impl InstanceRecord {
    /// The ARNs of the entities this instance still associates with the security profile
    /// `security_profile_id`, in the order the model's `EntityType` declares the kinds
    /// (`smithy_query(query="shape",shape="EntityType")` -> USER, AI_AGENT): every user of this
    /// instance the profile is granted to, by that user's own ARN, then every AI agent the
    /// profile is associated with, by the ARN the association carried.
    ///
    /// Derived from the records the instance holds rather than counted beside the profile, so
    /// the entities a delete reports and the ones the associations themselves hold can never
    /// disagree. A profile nothing is associated with yields none, which is what makes it
    /// deletable.
    #[must_use]
    pub fn security_profile_entity_arns(&self, security_profile_id: &str) -> Vec<String> {
        let users = self
            .users
            .values()
            .filter(|user| {
                user.security_profile_ids
                    .iter()
                    .any(|granted| granted == security_profile_id)
            })
            .map(|user| user.arn.clone());
        let ai_agents = self
            .ai_agent_security_profiles
            .iter()
            .filter(|(_, profiles)| profiles.contains(security_profile_id))
            .map(|(entity_arn, _)| entity_arn.clone());
        users.chain(ai_agents).collect()
    }

    /// Whether associating a profile with the entity `entity_arn` of kind `entity_type` would
    /// take this instance past the entities it keeps associations for
    /// ([`AI_AGENT_ASSOCIATIONS_PER_INSTANCE_QUOTA`]).
    ///
    /// Only a NEW entity grows the store, so associating another profile with an entity that
    /// already holds one is never past the bound; a USER entity is kept on its own record and is
    /// bounded with the users ([`super::USERS_PER_INSTANCE_QUOTA`]), so it is not bounded here.
    #[must_use]
    pub fn security_profile_association_is_past_quota(
        &self,
        entity_type: &str,
        entity_arn: &str,
    ) -> bool {
        entity_type != ENTITY_TYPE_USER
            && !self.ai_agent_security_profiles.contains_key(entity_arn)
            && self.ai_agent_security_profiles.len() >= AI_AGENT_ASSOCIATIONS_PER_INSTANCE_QUOTA
    }

    /// Associate the security profiles `security_profile_ids` with the entity `entity_arn` of
    /// kind `entity_type`, reporting whether that entity resolved.
    ///
    /// Where the association is kept follows the KIND of entity, so the service keeps one copy
    /// of it: a USER's profiles are the ones on that user's own record, which is what a read of
    /// the user reports, and an AI AGENT's are kept beside the instance
    /// ([`InstanceRecord::ai_agent_security_profiles`]) because this service holds no record of
    /// an agent of its own. Associating a profile an entity already holds adds nothing — the
    /// association is a SET — so a repeated call leaves the same state.
    ///
    /// A USER this instance does not hold resolves to nothing and the call reports it; an AI
    /// agent is a resource of ANOTHER service, which this service's model gives it no way to
    /// resolve, so every agent ARN is one an association may be written for.
    pub fn associate_security_profiles<'ids>(
        &mut self,
        entity_type: &str,
        entity_arn: &str,
        security_profile_ids: impl IntoIterator<Item = &'ids str>,
    ) -> bool {
        if entity_type == ENTITY_TYPE_USER {
            let Some(user) = self
                .users
                .values_mut()
                .find(|user| user.arn == entity_arn)
            else {
                return false;
            };
            for id in security_profile_ids {
                if !user.security_profile_ids.iter().any(|held| held == id) {
                    user.security_profile_ids.push(id.to_string());
                }
            }
            return true;
        }
        let associated = self
            .ai_agent_security_profiles
            .entry(entity_arn.to_string())
            .or_default();
        associated.extend(security_profile_ids.into_iter().map(str::to_string));
        true
    }

    /// Take back the association of `security_profile_ids` with the entity `entity_arn` of kind
    /// `entity_type`, reporting whether that entity resolved.
    ///
    /// The inverse of [`InstanceRecord::associate_security_profiles`], from the same place that
    /// wrote it: a profile the entity does not hold is nothing to take back, so a repeated call
    /// leaves the same state, and an AI agent left associated with no profile at all is dropped
    /// rather than kept as an empty association.
    pub fn disassociate_security_profiles<'ids>(
        &mut self,
        entity_type: &str,
        entity_arn: &str,
        security_profile_ids: impl IntoIterator<Item = &'ids str>,
    ) -> bool {
        let dropped: Vec<String> = security_profile_ids
            .into_iter()
            .map(str::to_string)
            .collect();
        if entity_type == ENTITY_TYPE_USER {
            let Some(user) = self
                .users
                .values_mut()
                .find(|user| user.arn == entity_arn)
            else {
                return false;
            };
            user.security_profile_ids
                .retain(|held| !dropped.iter().any(|id| id == held));
            return true;
        }
        if let Some(associated) = self.ai_agent_security_profiles.get_mut(entity_arn) {
            associated.retain(|held| !dropped.iter().any(|id| id == held));
            if associated.is_empty() {
                self.ai_agent_security_profiles.remove(entity_arn);
            }
        }
        true
    }

    /// The id of this instance's security profile called `name`, if it has one. A security
    /// profile's name is unique within its instance, which is what makes a same-name create a
    /// duplicate.
    #[must_use]
    pub fn security_profile_id_named(&self, name: &str) -> Option<&str> {
        self.security_profiles
            .values()
            .find(|profile| profile.name == name)
            .map(|profile| profile.id.as_str())
    }

    /// The ARN a security profile of this instance carries: the instance's own ARN plus the
    /// security-profile segment and the profile's identifier.
    #[must_use]
    pub fn security_profile_arn(&self, security_profile_id: &str) -> String {
        format!("{}/{SECURITY_PROFILE_SEGMENT}/{security_profile_id}", self.arn)
    }
}
