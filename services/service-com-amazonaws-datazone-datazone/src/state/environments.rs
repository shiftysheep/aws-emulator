// SPDX-License-Identifier: CC0-1.0

//! Environments: the stored record of one environment of a project, the status the clock
//! owes it, and the view every operation that reports one renders it with.
//!
//! An environment belongs to a PROJECT of a domain (`projectIdentifier` is required on the
//! create) while its own `EnvironmentId` is addressed with the domain alone
//! (`/v2/domains/{domainIdentifier}/environments/{identifier}`, smithy_query
//! operation="GetEnvironment"), so the records are kept in one per-domain map keyed by that
//! id, each carrying the project it belongs to, and they go with the domain when it is
//! deleted.
//!
//! An environment is PROVISIONED BY a blueprint: the create names it either through the
//! environment profile the environment is made from ([`super::EnvironmentProfile`]) or, in a
//! domain of the older version, directly. The blueprint is what decides the `provider` and
//! the `provisioningProperties` every report of the environment carries, so those are read
//! off the blueprint the create resolved rather than invented here.
//!
//! Creation is ASYNCHRONOUS: `EnvironmentStatus` has a `CREATING` member and an `ACTIVE` one
//! (smithy_query shape="EnvironmentStatus"), so the create answers the non-terminal status
//! and the record carries the instant the next one is due; [`settle_environments`] is what
//! moves it on once that instant has passed, and no handler ever sleeps for it.
//!
//! An environment is created WITHOUT an environment role and is given one afterwards, which
//! is what `AssociateEnvironmentRole` is for (smithy_query
//! operation="AssociateEnvironmentRole"), so the role is part of the stored record and
//! [`Environment::associate_role`] / [`Environment::disassociate_role`] are the one place it
//! is written. Giving an environment a role it does not already hold CHANGES it, and so does
//! taking that role away; a change to an environment is deployed the same asynchronous way
//! its creation is: the environment leaves its settled status for `UPDATING` with an UPDATE
//! deployment of its own, and the same settle moves it on again.
//!
//! WHICH status an environment settles in is decided by the environment role it holds
//! ([`Environment::settled_status`]): an environment that holds one is usable and settles
//! `ACTIVE`, and one that holds none cannot act on the account it is placed in and settles
//! `DISABLED` — so the environment of a blueprint that takes no role on its create is
//! `DISABLED` until a role is associated, and `DISABLED` again once one is taken away.

use super::{date_time, Domain};

/// The `EnvironmentStatus` members this emulator uses (model enum
/// `com.amazonaws.datazone#EnvironmentStatus`: ACTIVE | CREATING | UPDATING | DELETING |
/// CREATE_FAILED | UPDATE_FAILED | DELETE_FAILED | VALIDATION_FAILED | SUSPENDED | DISABLED |
/// EXPIRED | DELETED | INACCESSIBLE).
///
/// `CREATING` is the status an environment is accepted in and `UPDATING` the one a change
/// applied to a settled environment puts it back into while that change is deployed. It
/// settles in `ACTIVE` while it holds an environment role and in `DISABLED` while it holds
/// none ([`Environment::settled_status`]). Every other member reports a deletion or a failure
/// of an environment; nothing in this emulator puts a stored environment in any of them, so
/// none is named here.
pub const ENVIRONMENT_STATUS_CREATING: &str = "CREATING";
pub const ENVIRONMENT_STATUS_ACTIVE: &str = "ACTIVE";
pub const ENVIRONMENT_STATUS_UPDATING: &str = "UPDATING";
pub const ENVIRONMENT_STATUS_DISABLED: &str = "DISABLED";

/// The `DeploymentType` of the deployment a create starts, the one a change to a settled
/// environment starts, and the `DeploymentStatus` members either deployment passes through
/// (model enums `com.amazonaws.datazone#DeploymentType`: CREATE | UPDATE | DELETE, and
/// `com.amazonaws.datazone#DeploymentStatus`: IN_PROGRESS | SUCCESSFUL | FAILED |
/// PENDING_DEPLOYMENT).
///
/// The deployment an environment's create starts is the CREATE one and the deployment a
/// change to a settled environment starts is the UPDATE one; either is in progress while the
/// environment has not reached its settled status, and it has succeeded once the environment
/// is active. Nothing in this emulator makes a deployment fail, so `FAILED` is never reported.
pub const DEPLOYMENT_TYPE_CREATE: &str = "CREATE";
pub const DEPLOYMENT_TYPE_UPDATE: &str = "UPDATE";
pub const DEPLOYMENT_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";
pub const DEPLOYMENT_STATUS_SUCCESSFUL: &str = "SUCCESSFUL";

/// The span this emulator takes to finish creating an environment, and to finish deploying a
/// change made to one that had settled: how long after the call that starts either its
/// `ACTIVE` status is due.
///
/// AWS does not document how long provisioning an environment takes, so this is a CHOSEN
/// span. It is deliberately non-zero: a caller that reads the environment straight after
/// creating it must still observe the in-progress status the real service reports, which is
/// what a client waiting for an environment polls for.
pub const ENVIRONMENT_SETTLE_MS: i64 = 3_000;

/// How many environments this emulator stores in ONE domain.
///
/// A CHOSEN ceiling, not a published quota: `CreateEnvironment` is a caller-driven growth
/// site, so the per-domain map has to be bounded or a create loop grows the emulator's heap
/// without limit. `CreateEnvironment` models no quota error (smithy_query
/// operation="CreateEnvironment"), so the refusal past it is the `ConflictException` it does
/// model: the request conflicts with what the domain already holds.
pub const MAX_ENVIRONMENTS_PER_DOMAIN: usize = 500;

/// The constraints `EnvironmentName` declares (smithy_query shape="EnvironmentName": length
/// 1..64, pattern `^[\w -]+$`), as a refusal of a value outside them has to state them.
pub const ENVIRONMENT_NAME_PATTERN: &str = r"^[\w -]+$";
pub const ENVIRONMENT_NAME_LEAST_LEN: i64 = 1;
pub const ENVIRONMENT_NAME_MOST_LEN: i64 = 64;

/// The greatest number of characters `Description` admits (smithy_query shape="Description":
/// length ..2048).
pub const DESCRIPTION_MOST_LEN: i64 = 2048;

/// The pattern `EnvironmentConfigurationId` declares (smithy_query
/// shape="EnvironmentConfigurationId": `^[a-zA-Z0-9_-]{1,36}$`).
pub const ENVIRONMENT_CONFIGURATION_ID_PATTERN: &str = "^[a-zA-Z0-9_-]{1,36}$";

/// The patterns the account and the Region an environment is placed in are reported under
/// (smithy_query shape="AwsAccountId,AwsRegion"), which are what
/// [`super::is_aws_account_id`] and [`super::is_aws_region`] read.
pub const AWS_ACCOUNT_ID_PATTERN: &str = r"^\d{12}$";
pub const AWS_REGION_PATTERN: &str = r"^[a-z]{2}-[a-z]{4,10}-\d$";

/// Whether `name` satisfies `EnvironmentName`: 1 to 64 characters of `\w`, a space or a
/// hyphen.
///
/// `CreateEnvironment` takes the name as an unconstrained `String` while every report of an
/// environment carries it as `EnvironmentName` (smithy_query
/// operation="CreateEnvironment,GetEnvironment"), so the request boundary checks nothing
/// about it and the handler is where the shape's own constraints are applied.
///
/// A Smithy `@pattern` is ECMA-262, where `\w` is the ASCII word class — the reading every
/// other predicate of this store applies ([`super::is_form_type_name`],
/// [`super::is_aws_account_id`]) — so a letter outside ASCII is not one of them.
#[must_use]
pub fn is_environment_name(name: &str) -> bool {
    let length = i64::try_from(name.chars().count()).unwrap_or(i64::MAX);
    (ENVIRONMENT_NAME_LEAST_LEN..=ENVIRONMENT_NAME_MOST_LEN).contains(&length)
        && is_environment_name_characters(name)
}

/// Whether every character of `name` is one `EnvironmentName`'s pattern admits, whatever its
/// length: the half of the shape a LENGTH refusal does not state.
#[must_use]
pub fn is_environment_name_characters(name: &str) -> bool {
    name.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b' ' || byte == b'-')
}

/// Whether `description` satisfies `Description`: at most 2048 characters.
#[must_use]
pub fn is_description(description: &str) -> bool {
    i64::try_from(description.chars().count()).unwrap_or(i64::MAX) <= DESCRIPTION_MOST_LEN
}

/// Whether `identifier` satisfies `EnvironmentConfigurationId` (pattern
/// `^[a-zA-Z0-9_-]{1,36}$`).
#[must_use]
pub fn is_environment_configuration_id(identifier: &str) -> bool {
    (1..=36).contains(&identifier.len())
        && identifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The `ValidationException` message `CreateEnvironment` refuses a request that names
/// NEITHER an environment profile nor an environment blueprint with.
///
/// An environment is provisioned BY a blueprint, which the request names either through the
/// profile the environment is made from or directly, and the model marks both members
/// optional on their own (smithy_query operation="CreateEnvironment"), so the requirement is
/// a cross-member one no modelled constraint states and the handler is where it is checked.
/// Worded the way this service words the same kind of requirement on its other create that
/// takes either of two references
/// ([`super::DATA_SOURCE_ENVIRONMENT_OR_CONNECTION_REQUIRED_MESSAGE`]), so the two cannot
/// drift: fixed text naming the two members, with nothing the caller sent in it.
pub const ENVIRONMENT_PROFILE_OR_BLUEPRINT_REQUIRED_MESSAGE: &str =
    "Both EnvironmentProfileIdentifier and EnvironmentBlueprintIdentifier cannot be empty, either one has to be present";

/// The `ValidationException` message `CreateEnvironment` refuses an
/// `environmentBlueprintIdentifier` sent for a domain of the NEWER version with.
///
/// The model states the rule itself: the member "is only valid for V1 domains. If provided
/// for a V2 domain, the service returns a ValidationException" (smithy_query query="doc"
/// shape="CreateEnvironmentInput" member="environmentBlueprintIdentifier"). Fixed text naming
/// the member and the version it belongs to, with nothing the caller sent in it.
pub const ENVIRONMENT_BLUEPRINT_V1_ONLY_MESSAGE: &str =
    "environmentBlueprintIdentifier is only valid for V1 domains";

/// The `ConflictException` message a create past [`MAX_ENVIRONMENTS_PER_DOMAIN`] is refused
/// with: the emulator's own ceiling, stated so a caller can tell this refusal from one the
/// domain's status earns.
#[must_use]
pub fn too_many_environments_message() -> String {
    format!("this emulator stores at most {MAX_ENVIRONMENTS_PER_DOMAIN} environments in one domain")
}

/// One stored environment: what the call that created it asked for, what the blueprint it is
/// provisioned by says about it, and where that provisioning has got to.
#[derive(Debug, Clone)]
pub struct Environment {
    /// The environment's own `EnvironmentId`, minted by
    /// [`super::ComAmazonawsDatazoneDatazoneState::mint_id`].
    pub id: String,
    pub domain_id: String,
    /// The project this environment belongs to, resolved against the projects the domain
    /// holds before the environment is stored.
    pub project_id: String,
    pub name: String,
    pub description: Option<String>,
    /// The environment profile this environment was made from, absent for one created from a
    /// blueprint directly.
    pub environment_profile_id: Option<String>,
    /// The blueprint this environment is provisioned by: the one the profile names, or the
    /// one the request named directly. Resolved against the blueprints the domain holds
    /// before the environment is stored, so a stored environment always names one the domain
    /// really has.
    pub environment_blueprint_id: String,
    /// "The provider of this Amazon DataZone environment" — the provider of the BLUEPRINT it
    /// is provisioned by ([`super::EnvironmentBlueprint::provider`]), copied from that
    /// blueprint when the environment was created.
    pub provider: String,
    /// The provisioning properties of that blueprint
    /// ([`super::EnvironmentBlueprint::provisioning_properties`]), copied the same way, so a
    /// report of the environment names the template its provisioning reads.
    pub provisioning_properties: Option<crate::ops::types::ProvisioningProperties>,
    /// The account and the Region the environment is placed in: the ones the request named,
    /// the ones its environment profile carries, or — when neither names any — this
    /// emulator's own account and the Region the caller signed for.
    pub aws_account_id: Option<String>,
    pub aws_account_region: Option<String>,
    /// The glossary terms the create carried, stored exactly as sent and absent when it
    /// carried none: a member the caller did not send is not an empty one.
    pub glossary_terms: Option<Vec<String>>,
    /// The `EnvironmentParameter` values the create carried for this environment, stored as
    /// sent. No report of an environment declares a member for them — its `userParameters`
    /// is the blueprint's own `CustomParameter` description of what may be given — so they
    /// are stored as the service was told them and reported by nothing.
    pub user_parameters: Option<Vec<crate::ops::types::EnvironmentParameter>>,
    /// The deployment order the create stated, kept as sent. No report of an environment
    /// declares a member for it either.
    pub deployment_order: Option<i32>,
    pub environment_configuration_id: Option<String>,
    pub environment_configuration_name: Option<String>,
    /// The environment ROLE this environment has been given, absent until a call supplies
    /// one: an environment is provisioned without one, and `AssociateEnvironmentRole` is what
    /// supplies it afterwards.
    pub environment_role_arn: Option<String>,
    /// The `deploymentId` of the deployment this environment is currently reported with: the
    /// CREATE one its creation is until a change to the settled environment starts an UPDATE
    /// one. Minted once per deployment, so every report of the environment made while one is
    /// under way names that same deployment.
    pub deployment_id: String,
    /// Which kind of deployment [`Self::deployment_id`] names: one of the
    /// [`DEPLOYMENT_TYPE_CREATE`] / [`DEPLOYMENT_TYPE_UPDATE`] constants.
    pub deployment_type: String,
    /// One of the [`ENVIRONMENT_STATUS_CREATING`] / [`ENVIRONMENT_STATUS_UPDATING`] /
    /// [`ENVIRONMENT_STATUS_ACTIVE`] / [`ENVIRONMENT_STATUS_DISABLED`] constants.
    pub status: String,
    /// When the status of an environment still being created is due to change. `None` once
    /// it has settled.
    pub status_due_ms: Option<i64>,
    pub created_by: String,
    pub created_at_ms: i64,
    /// Moves with every change of the environment — the settle that makes it active
    /// included; equal to [`Self::created_at_ms`] until something changes it.
    pub updated_at_ms: i64,
}

impl Environment {
    /// When this environment was created, as the modelled `createdAt` timestamp.
    #[must_use]
    pub fn created_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.created_at_ms)
    }

    /// When it last changed, as the modelled `updatedAt` timestamp.
    #[must_use]
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.updated_at_ms)
    }

    /// The status this environment SETTLES in as its record now stands.
    ///
    /// An environment acts on the account it is placed in THROUGH its environment role, so one
    /// that holds a role is usable and settles [`ENVIRONMENT_STATUS_ACTIVE`], while one that
    /// holds none can host nothing and settles [`ENVIRONMENT_STATUS_DISABLED`] — which is where
    /// an environment of a blueprint whose create takes no role waits until
    /// [`Self::associate_role`] supplies one, and where [`Self::disassociate_role`] puts it
    /// again. The model states only the `EnvironmentStatus` members (smithy_query
    /// shape="EnvironmentStatus"), so WHICH of them a settling environment lands in is decided
    /// here, from the one thing that makes an environment usable.
    #[must_use]
    pub fn settled_status(&self) -> &'static str {
        if self.environment_role_arn.is_some() {
            ENVIRONMENT_STATUS_ACTIVE
        } else {
            ENVIRONMENT_STATUS_DISABLED
        }
    }

    /// Whether a deployment of this environment is still under way: it is being created, or a
    /// change made to it since is being deployed, so the clock owes it a settled status.
    #[must_use]
    pub fn is_deploying(&self) -> bool {
        self.status == ENVIRONMENT_STATUS_CREATING || self.status == ENVIRONMENT_STATUS_UPDATING
    }

    /// Whether this environment has reached its settled status ([`Self::settled_status`]), so
    /// the deployment it is reported with — the one that provisioned it, or the one deploying a
    /// change made to it since — owes the clock nothing more.
    ///
    /// A settled environment that holds no environment role is still one whose deployment
    /// FINISHED: what it is waiting for is a role, not provisioning.
    #[must_use]
    pub fn is_provisioned(&self) -> bool {
        !self.is_deploying()
    }

    /// Record `role_arn` as this environment's environment role, and report whether that
    /// CHANGED the stored record.
    ///
    /// Associating the role the environment already holds asks for exactly what is recorded,
    /// so nothing is written and no deployment is started. Associating any other role changes
    /// the environment, and a change to an environment is DEPLOYED
    /// ([`Self::deploy_change`]): the clock then settles it in the status the role it now
    /// holds earns ([`settle_environments`]).
    pub fn associate_role(&mut self, role_arn: &str, now: i64, deployment_id: &str) -> bool {
        if self.environment_role_arn.as_deref() == Some(role_arn) {
            return false;
        }
        self.environment_role_arn = Some(role_arn.to_string());
        self.deploy_change(now, deployment_id);
        true
    }

    /// Take the environment role `role_arn` away from this environment, and report whether
    /// that CHANGED the stored record.
    ///
    /// The call names the role it removes, so one naming a role this environment does not hold
    /// — another role, or none at all — asks for a record that is already as it would leave it:
    /// nothing is written and no deployment is started, the reading the association of a role
    /// the environment already holds gets. Removing the role it does hold changes the
    /// environment and is deployed as the change it is ([`Self::deploy_change`]), after which
    /// the environment settles `DISABLED`: it holds no role to act through.
    pub fn disassociate_role(&mut self, role_arn: &str, now: i64, deployment_id: &str) -> bool {
        if self.environment_role_arn.as_deref() != Some(role_arn) {
            return false;
        }
        self.environment_role_arn = None;
        self.deploy_change(now, deployment_id);
        true
    }

    /// Put this environment under the deployment of a change just made to it.
    ///
    /// A change to an environment is DEPLOYED the same asynchronous way its creation is: a
    /// SETTLED environment leaves the status it settled in for [`ENVIRONMENT_STATUS_UPDATING`]
    /// with an UPDATE deployment of its own under way, and the clock owes it its settled status
    /// again ([`settle_environments`]). An environment whose creation has not landed yet is
    /// already deploying, so the change goes into that deployment rather than starting a second
    /// one.
    fn deploy_change(&mut self, now: i64, deployment_id: &str) {
        self.updated_at_ms = now;
        if self.is_deploying() {
            return;
        }
        self.deployment_id = deployment_id.to_string();
        self.deployment_type = DEPLOYMENT_TYPE_UPDATE.to_string();
        self.status = ENVIRONMENT_STATUS_UPDATING.to_string();
        self.status_due_ms = Some(now + ENVIRONMENT_SETTLE_MS);
    }

    /// The `lastDeployment` every report of this environment carries: the deployment the
    /// record names — the CREATE one its creation is, or the UPDATE one a change to it since
    /// started — as it stands now.
    ///
    /// DERIVED from the stored record, so the status of the deployment can never go stale
    /// against the status of the environment it deploys: it is in progress exactly while the
    /// environment is still being deployed, and complete exactly once it has reached the status
    /// it settles in ([`Self::is_provisioned`]) — whether that is `ACTIVE` or the `DISABLED` a
    /// role-less environment settles in, since what such an environment waits for is a role and
    /// not the deployment.
    #[must_use]
    pub fn last_deployment(&self) -> crate::ops::types::Deployment {
        let provisioned = self.is_provisioned();
        crate::ops::types::Deployment {
            deployment_id: Some(self.deployment_id.clone()),
            deployment_type: Some(self.deployment_type.clone()),
            deployment_status: Some(
                if provisioned {
                    DEPLOYMENT_STATUS_SUCCESSFUL
                } else {
                    DEPLOYMENT_STATUS_IN_PROGRESS
                }
                .to_string(),
            ),
            // Nothing in this emulator makes a deployment fail, so no reason is reported.
            failure_reason: None,
            // "The messages of the last deployment of the environment": this emulator's
            // provisioning records none, so none is reported rather than one being invented.
            messages: None,
            is_deployment_complete: Some(provisioned),
        }
    }

    /// This environment as the answer `CreateEnvironment` reports it with.
    ///
    /// Built from the STORED record, so the create reports exactly what the read below then
    /// answers.
    #[must_use]
    pub fn create_output(&self) -> crate::ops::types::CreateEnvironmentOutput {
        crate::ops::types::CreateEnvironmentOutput {
            id: Some(self.id.clone()),
            domain_id: self.domain_id.clone(),
            project_id: self.project_id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            // `environmentProfileId` carries the modelled default `""` (smithy_query
            // operation="GetEnvironment"), so an environment created from a blueprint
            // directly reports that default rather than a profile it was not made from.
            environment_profile_id: Some(self.environment_profile_id.clone().unwrap_or_default()),
            environment_blueprint_id: Some(self.environment_blueprint_id.clone()),
            aws_account_id: self.aws_account_id.clone(),
            aws_account_region: self.aws_account_region.clone(),
            provider: self.provider.clone(),
            provisioning_properties: self.provisioning_properties.clone(),
            // "The deployment properties of this Amazon DataZone environment": the start and
            // end timeouts of a blueprint's deployment, which nothing in this store declares
            // for a blueprint, so the member is reported absent rather than invented.
            deployment_properties: None,
            status: Some(self.status.clone()),
            last_deployment: Some(self.last_deployment()),
            // "The provisioned resources of this Amazon DataZone environment": a resource
            // another service would own. This emulator's provisioning creates none, and a
            // reference is not a claim that the resource behind it exists, so none is
            // reported.
            provisioned_resources: None,
            // "The configurable actions of this Amazon DataZone environment": the actions
            // `CreateEnvironmentAction` records, which is still a scaffold with an issue of
            // its own, so a stored environment carries none.
            environment_actions: None,
            glossary_terms: self.glossary_terms.clone(),
            // `userParameters` on the ANSWER is a `CustomParameterList` — the blueprint's own
            // description of what an environment made from it may be given — and not the
            // `EnvironmentParameter` values the create carried. Nothing in this store
            // declares such a description for a blueprint, so the member is reported absent
            // rather than invented out of the request (the reason
            // `CreateEnvironmentProfile` reports it absent).
            user_parameters: None,
            environment_configuration_id: self.environment_configuration_id.clone(),
            environment_configuration_name: self.environment_configuration_name.clone(),
            created_by: self.created_by.clone(),
            created_at: Some(self.created_at()),
            updated_at: Some(self.updated_at()),
        }
    }

    /// This environment as the answer `GetEnvironment` reports it with: the same members the
    /// create answered, read off the same stored record through [`Self::create_output`], so
    /// the two cannot describe one environment differently.
    #[must_use]
    pub fn get_output(&self) -> crate::ops::types::GetEnvironmentOutput {
        let created = self.create_output();
        crate::ops::types::GetEnvironmentOutput {
            id: created.id,
            domain_id: created.domain_id,
            project_id: created.project_id,
            name: created.name,
            description: created.description,
            environment_profile_id: created.environment_profile_id,
            environment_blueprint_id: created.environment_blueprint_id,
            aws_account_id: created.aws_account_id,
            aws_account_region: created.aws_account_region,
            provider: created.provider,
            provisioning_properties: created.provisioning_properties,
            deployment_properties: created.deployment_properties,
            status: created.status,
            last_deployment: created.last_deployment,
            provisioned_resources: created.provisioned_resources,
            environment_actions: created.environment_actions,
            glossary_terms: created.glossary_terms,
            user_parameters: created.user_parameters,
            environment_configuration_id: created.environment_configuration_id,
            environment_configuration_name: created.environment_configuration_name,
            created_by: created.created_by,
            created_at: created.created_at,
            updated_at: created.updated_at,
        }
    }
}

/// Move every environment of `domain` to the status the clock already owes it at `now`: an
/// environment that was still being created, or whose settled record a change is being
/// deployed to, reaches the status the environment role it now holds earns it
/// ([`Environment::settled_status`]) — `ACTIVE` while it holds one, `DISABLED` while it holds
/// none.
///
/// Writes exactly what was already owed at this instant whether or not anybody called, which
/// is what lets a reporting operation reach it.
pub fn settle_environments(domain: &mut Domain, now: i64) {
    for environment in domain.environments.values_mut() {
        let Some(due_at) = environment.status_due_ms.filter(|due| *due <= now) else {
            continue;
        };
        if environment.is_deploying() {
            environment.status = environment.settled_status().to_string();
            environment.updated_at_ms = due_at;
        }
        environment.status_due_ms = None;
    }
}
