// SPDX-License-Identifier: CC0-1.0

//! @op CreateEnvironment
//! The create of an ENVIRONMENT of a project: the resource a data source imports through and
//! a subscription target is configured on.
//!
//! An environment is PROVISIONED BY a blueprint, which this request names either through the
//! environment profile the environment is made from (`environmentProfileIdentifier`) or, in a
//! domain of the older version, directly (`environmentBlueprintIdentifier`). The blueprint
//! the create resolves is what decides the `provider` and the `provisioningProperties` every
//! report of the environment carries; the record itself, the statuses the clock owes it and
//! the view both this create and `GetEnvironment` answer with live in
//! `crate::state::environments`.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `CreateEnvironment::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `CreateEnvironment`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json")
//! ```
//!
//! Create an Amazon DataZone environment.
//!
//! ## Input
//!
//! * `deploymentOrder` (Integer) — The deployment order of the environment.
//! * `description` (String) — The description of the Amazon DataZone environment.
//! * `domainIdentifier` (DomainId, pattern ^dzd[-_][a-zA-Z0-9_-]{1,36}$) **required** — The
//!   identifier of the Amazon DataZone domain in which the environment is created.
//! * `environmentAccountIdentifier` (String) — The ID of the account in which the environment
//!   is being created.
//! * `environmentAccountRegion` (String) — The region of the account in which the environment
//!   is being created.
//! * `environmentBlueprintIdentifier` (String) — The ID of the blueprint with which the
//!   environment is being created. This parameter is only valid for V1 domains. If provided
//!   for a V2 domain, the service returns a ValidationException.
//! * `environmentConfigurationId` (String) — The configuration ID of the environment.
//! * `environmentConfigurationName` (EnvironmentConfigurationName, len 1..64, pattern ^[\w
//!   -]+$) — The configuration name of the environment.
//! * `environmentProfileIdentifier` (EnvironmentProfileId, pattern ^[a-zA-Z0-9_-]{0,36}$) —
//!   The identifier of the environment profile that is used to create this Amazon DataZone
//!   environment.
//! * `glossaryTerms` (GlossaryTerms, len 1..20) — The glossary terms that can be used in this
//!   Amazon DataZone environment.
//! * `name` (String) **required** — The name of the Amazon DataZone environment.
//! * `projectIdentifier` (ProjectId, pattern ^[a-zA-Z0-9_-]{1,36}$) **required** — The
//!   identifier of the Amazon DataZone project in which this environment is created.
//! * `userParameters` (EnvironmentParametersList) — The user parameters of this Amazon
//!   DataZone environment.
//!
//! ## Output
//!
//! * `awsAccountId` (AwsAccountId, pattern ^\d{12}$) — The Amazon Web Services account in
//!   which the Amazon DataZone environment is created.
//! * `awsAccountRegion` (AwsRegion, pattern ^[a-z]{2}-[a-z]{4,10}-\d$) — The Amazon Web
//!   Services region in which the Amazon DataZone environment is created.
//! * `createdAt` (Timestamp) — The timestamp of when the environment was created.
//! * `createdBy` (String) **required** — The Amazon DataZone user who created this
//!   environment.
//! * `deploymentProperties` (DeploymentProperties) — The deployment properties of this Amazon
//!   DataZone environment.
//! * `description` (Description, len ..2048) — The description of this Amazon DataZone
//!   environment.
//! * `domainId` (DomainId, pattern ^dzd[-_][a-zA-Z0-9_-]{1,36}$) **required** — The
//!   identifier of the Amazon DataZone domain in which the environment is created.
//! * `environmentActions` (EnvironmentActionList) — The configurable actions of this Amazon
//!   DataZone environment.
//! * `environmentBlueprintId` (EnvironmentBlueprintId, pattern ^[a-zA-Z0-9_-]{1,36}$) — The
//!   ID of the blueprint with which this Amazon DataZone environment was created.
//! * `environmentConfigurationId` (EnvironmentConfigurationId, pattern ^[a-zA-Z0-9_-]{1,36}$)
//!   — The configuration ID of the environment.
//! * `environmentConfigurationName` (EnvironmentConfigurationName, len 1..64, pattern ^[\w
//!   -]+$) — The configuration name of the environment.
//! * `environmentProfileId` (EnvironmentProfileId, pattern ^[a-zA-Z0-9_-]{0,36}$, default "")
//!   — The ID of the environment profile with which this Amazon DataZone environment was
//!   created.
//! * `glossaryTerms` (GlossaryTerms, len 1..20) — The glossary terms that can be used in this
//!   Amazon DataZone environment.
//! * `id` (EnvironmentId, pattern ^[a-zA-Z0-9_-]{1,36}$) — The ID of this Amazon DataZone
//!   environment.
//! * `lastDeployment` (Deployment) — The details of the last deployment of this Amazon
//!   DataZone environment.
//! * `name` (EnvironmentName, len 1..64, pattern ^[\w -]+$) **required** — The name of this
//!   environment.
//! * `projectId` (ProjectId, pattern ^[a-zA-Z0-9_-]{1,36}$) **required** — The ID of the
//!   Amazon DataZone project in which this environment is created.
//! * `provider` (String) **required** — The provider of this Amazon DataZone environment.
//! * `provisionedResources` (ResourceList) — The provisioned resources of this Amazon
//!   DataZone environment.
//! * `provisioningProperties` (ProvisioningProperties) — The provisioning properties of this
//!   Amazon DataZone environment.
//! * `status` (EnvironmentStatus, one of: ACTIVE | CREATE_FAILED | CREATING | DELETED |
//!   DELETE_FAILED | DELETING | DISABLED | EXPIRED | INACCESSIBLE | SUSPENDED | UPDATE_FAILED
//!   | UPDATING | VALIDATION_FAILED) — The status of this Amazon DataZone environment.
//! * `updatedAt` (Timestamp) — The timestamp of when this environment was updated.
//! * `userParameters` (CustomParameterList) — The user parameters of this Amazon DataZone
//!   environment.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `ConflictException` (HTTP 409) — There is a conflict while performing this action.
//! * `InternalServerException` (HTTP 500) — The request has failed because of an unknown
//!   error, exception or failure.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource cannot be found.
//! * `ThrottlingException` (HTTP 429) — The request was denied due to request throttling.
//! * `ValidationException` (HTTP 400) — The input fails to satisfy the constraints specified
//!   by the Amazon Web Services service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateEnvironmentError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-datazone-datazone.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateEnvironmentError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.datazone#CreateEnvironment")]
#[derive(Debug)]
pub enum CreateEnvironmentErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_environment::CreateEnvironmentError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateEnvironmentError = crate::scaffolded::Scaffolded<CreateEnvironmentErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateEnvironmentErrorModeled> for CreateEnvironmentError {
    fn from(modeled: CreateEnvironmentErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateEnvironment` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateEnvironment<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateEnvironment<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateEnvironment<Eng>
{
    type Input = CreateEnvironmentInput;
    type Output = CreateEnvironmentOutput;
    type Error = CreateEnvironmentError;

    const NAME: &'static str = "CreateEnvironment";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_ENVIRONMENT_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_ENVIRONMENT_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 201u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::service::validation_message::{
            length_violation_message, pattern_violation_message,
        };
        use crate::state::{
            acting_identity_arn, caller_region, is_aws_account_id, is_aws_region,
            is_environment_configuration_id, is_environment_name_characters, now_ms,
            too_many_environments_message, Environment, ResourceKind, AWS_ACCOUNT_ID_PATTERN,
            AWS_REGION_PATTERN, DEPLOYMENT_TYPE_CREATE, DESCRIPTION_MOST_LEN,
            DOMAIN_STATUS_AVAILABLE, ENVIRONMENT_BLUEPRINT_V1_ONLY_MESSAGE,
            ENVIRONMENT_CONFIGURATION_ID_PATTERN, ENVIRONMENT_NAME_LEAST_LEN,
            ENVIRONMENT_NAME_MOST_LEN, ENVIRONMENT_NAME_PATTERN,
            ENVIRONMENT_PROFILE_OR_BLUEPRINT_REQUIRED_MESSAGE, ENVIRONMENT_SETTLE_MS,
            ENVIRONMENT_STATUS_CREATING, MAX_ENVIRONMENTS_PER_DOMAIN,
        };

        // The members this request carries as unconstrained `String`s that every report of
        // the environment carries as CONSTRAINED shapes: the request boundary checks nothing
        // about them, so the shapes' own constraints are applied here and a value no answer
        // could report is refused as the bad input it is rather than stored. A constraint the
        // MODEL declares is a property of the request's SHAPE alone, so it is settled where
        // the boundary settles the ones it CAN check — before the caller's permission in the
        // named domain and before any resource is resolved. Each refusal is
        // worded by the one module that words every constraint refusal of this service
        // (`crate::service::validation_message`), so a refusal the handler makes for a shape
        // the boundary cannot check reads exactly as one the boundary makes itself: the
        // member, the requirement, and the value only where that module's rules show one.
        let name_length = i64::try_from(input.name.chars().count()).unwrap_or(i64::MAX);
        let description_length = input
            .description
            .as_deref()
            .map_or(0, |description| {
                i64::try_from(description.chars().count()).unwrap_or(i64::MAX)
            });
        let refusal = if name_length < ENVIRONMENT_NAME_LEAST_LEN {
            Some(length_violation_message(
                "name",
                Some(ENVIRONMENT_NAME_LEAST_LEN),
                None,
            ))
        } else if name_length > ENVIRONMENT_NAME_MOST_LEN {
            Some(length_violation_message(
                "name",
                None,
                Some(ENVIRONMENT_NAME_MOST_LEN),
            ))
        } else if !is_environment_name_characters(&input.name) {
            // `EnvironmentName` is `@sensitive`, so the name the request sent is withheld and
            // the clause names the member alone.
            Some(pattern_violation_message(
                "name",
                ENVIRONMENT_NAME_PATTERN,
                None,
            ))
        } else if description_length > DESCRIPTION_MOST_LEN {
            Some(length_violation_message(
                "description",
                None,
                Some(DESCRIPTION_MOST_LEN),
            ))
        } else if let Some(account) = input
            .environment_account_identifier
            .as_deref()
            .filter(|account| !is_aws_account_id(account))
        {
            Some(pattern_violation_message(
                "environmentAccountIdentifier",
                AWS_ACCOUNT_ID_PATTERN,
                Some(account),
            ))
        } else if let Some(region) = input
            .environment_account_region
            .as_deref()
            .filter(|region| !is_aws_region(region))
        {
            Some(pattern_violation_message(
                "environmentAccountRegion",
                AWS_REGION_PATTERN,
                Some(region),
            ))
        } else if input
            .environment_configuration_id
            .as_deref()
            .is_some_and(|identifier| !is_environment_configuration_id(identifier))
        {
            // `EnvironmentConfigurationId` is `@sensitive` too.
            Some(pattern_violation_message(
                "environmentConfigurationId",
                ENVIRONMENT_CONFIGURATION_ID_PATTERN,
                None,
            ))
        } else {
            None
        };
        if let Some(message) = refusal {
            return Err(
                CreateEnvironmentErrorModeled::ValidationException(ValidationException {
                    message,
                })
                .into(),
            );
        }

        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            CreateEnvironmentErrorModeled::InternalServerException(InternalServerException {
                message: "the DataZone store is unavailable".to_string(),
            })
        })?;
        // WHO is calling, resolved before this service's own store is locked: that answer
        // lives in the token service's and IAM's stores.
        let acting_identity = acting_identity_arn(&*self.engine, ctx);
        let mut store = state.lock();
        let now = now_ms();
        store.settle_clock(now);

        // Authorization comes next, ahead of every check this handler makes of the request's
        // own MEANING: a DataZone permission is held on a domain, so a caller holds none on an
        // identifier this store serves no domain for, and the request is denied before
        // anything is looked up rather than reported as a miss.
        if !store.authorizes_domain(&input.domain_identifier) {
            return Err(CreateEnvironmentErrorModeled::AccessDeniedException(
                AccessDeniedException {
                    message: crate::state::not_permitted_message(Self::NAME),
                },
            )
            .into());
        }

        // A member a request sent EMPTY names no resource at all, so it is read the way an
        // absent one is — the reading `CreateDataSource` applies to the references it takes.
        let carried = |member: Option<&String>| {
            member
                .map(String::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let profile_identifier = carried(input.environment_profile_identifier.as_ref());
        let blueprint_identifier = carried(input.environment_blueprint_identifier.as_ref());

        // Everything this create resolves from the domain, read under the one lock the
        // handler holds: the blueprint the environment is provisioned by, and the account and
        // Region its environment profile places it in.
        let resolved = {
            // The authorization above read this same store under this same lock, so the
            // domain is there; what is read here is the state it is in and what it holds.
            let domain = store.domains.get(&input.domain_identifier).ok_or_else(|| {
                CreateEnvironmentErrorModeled::InternalServerException(InternalServerException {
                    message: "the DataZone store lost the domain mid-request".to_string(),
                })
            })?;
            // A domain still being created, or already being deleted, cannot take an
            // environment: the request conflicts with the domain's current state.
            if domain.status != DOMAIN_STATUS_AVAILABLE {
                return Err(CreateEnvironmentErrorModeled::ConflictException(
                    ConflictException {
                        message: format!(
                            "Domain {} is {}, so it cannot accept an environment",
                            input.domain_identifier, domain.status
                        ),
                    },
                )
                .into());
            }
            // `environmentBlueprintIdentifier` "is only valid for V1 domains. If provided for
            // a V2 domain, the service returns a ValidationException" (smithy_query
            // query="doc" shape="CreateEnvironmentInput"
            // member="environmentBlueprintIdentifier").
            if domain.serves_v2_only_api() && blueprint_identifier.is_some() {
                return Err(CreateEnvironmentErrorModeled::ValidationException(
                    ValidationException {
                        message: ENVIRONMENT_BLUEPRINT_V1_ONLY_MESSAGE.to_string(),
                    },
                )
                .into());
            }
            // An environment belongs to a project OF that domain; a project that is not
            // there cannot hold one.
            if !domain.projects.contains_key(&input.project_identifier) {
                return Err(CreateEnvironmentErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: ResourceKind::Project.not_found_message(),
                    },
                )
                .into());
            }
            // The store is bounded, so a create loop cannot grow the emulator's heap without
            // limit. `CreateEnvironment` models no quota error, so the refusal past the
            // ceiling is the conflict with what the domain already holds.
            if domain.environments.len() >= MAX_ENVIRONMENTS_PER_DOMAIN {
                return Err(CreateEnvironmentErrorModeled::ConflictException(
                    ConflictException {
                        message: too_many_environments_message(),
                    },
                )
                .into());
            }
            // The blueprint the environment is PROVISIONED BY: the one its environment
            // profile names, or the one the request named directly. A profile NAMES the
            // blueprint an environment made from it is provisioned by, so a request that
            // names both is answered from the profile's: the environment is made FROM the
            // profile, and that is the blueprint it was made with. A request naming neither
            // names nothing that could provision an environment at all.
            let (blueprint_id, profile_account, profile_region) = match (
                profile_identifier.as_deref(),
                blueprint_identifier.as_deref(),
            ) {
                (Some(profile_id), _) => {
                    let profile = domain.environment_profiles.get(profile_id).ok_or_else(|| {
                        CreateEnvironmentErrorModeled::ResourceNotFoundException(
                            ResourceNotFoundException {
                                message: ResourceKind::EnvironmentProfile.not_found_message(),
                            },
                        )
                    })?;
                    (
                        profile.environment_blueprint_id.clone(),
                        profile.aws_account_id.clone(),
                        profile.aws_account_region.clone(),
                    )
                }
                (None, Some(blueprint_id)) => (blueprint_id.to_string(), None, None),
                (None, None) => {
                    return Err(CreateEnvironmentErrorModeled::ValidationException(
                        ValidationException {
                            message: ENVIRONMENT_PROFILE_OR_BLUEPRINT_REQUIRED_MESSAGE.to_string(),
                        },
                    )
                    .into())
                }
            };
            // Resolved against the blueprints the domain really holds, whichever member named
            // it, so a stored environment always names one the domain has — and its reported
            // provider and provisioning properties are that blueprint's own.
            let blueprint = domain
                .environment_blueprints
                .get(&blueprint_id)
                .ok_or_else(|| {
                    CreateEnvironmentErrorModeled::ResourceNotFoundException(
                        ResourceNotFoundException {
                            message: ResourceKind::EnvironmentBlueprint.not_found_message(),
                        },
                    )
                })?;
            ResolvedBlueprint {
                id: blueprint_id,
                provider: blueprint.provider.clone(),
                provisioning_properties: blueprint.provisioning_properties(),
                profile_account,
                profile_region,
            }
        };

        let id = store.mint_id(now);
        let deployment_id = store.mint_id(now);
        // The DataZone user this create is attributed to: the profile the domain holds for the
        // principal creating the environment, materialised now when it holds none for it yet.
        let created_by = store.acting_user_id(&input.domain_identifier, &acting_identity, now);
        let environment = Environment {
            id: id.clone(),
            domain_id: input.domain_identifier.clone(),
            project_id: input.project_identifier.clone(),
            name: input.name.clone(),
            description: input.description.clone(),
            environment_profile_id: profile_identifier,
            environment_blueprint_id: resolved.id,
            provider: resolved.provider,
            provisioning_properties: Some(resolved.provisioning_properties),
            // The account and Region the request named, then the ones the environment profile
            // places an environment in, and finally this emulator's own account and the
            // Region the caller signed for: an environment is placed SOMEWHERE, and where
            // that is is settled once, here.
            aws_account_id: input
                .environment_account_identifier
                .clone()
                .or(resolved.profile_account)
                .or_else(|| Some(::engine::emulator_account_id().to_string())),
            aws_account_region: input
                .environment_account_region
                .clone()
                .or(resolved.profile_region)
                .or_else(|| Some(caller_region(ctx))),
            glossary_terms: input.glossary_terms.clone(),
            user_parameters: input.user_parameters.clone(),
            deployment_order: input.deployment_order,
            environment_configuration_id: input.environment_configuration_id.clone(),
            environment_configuration_name: input.environment_configuration_name.clone(),
            // An environment is created WITHOUT an environment role: this create takes none
            // (smithy_query operation="CreateEnvironment"), and `AssociateEnvironmentRole` is
            // what supplies one afterwards — so the status the clock owes this environment is
            // the DISABLED one a role-less environment settles in
            // (`crate::state::Environment::settled_status`), and only an association of a role
            // makes it the ACTIVE one.
            environment_role_arn: None,
            deployment_id,
            // The deployment this create starts is the CREATE one; a change to the settled
            // environment starts an UPDATE one of its own.
            deployment_type: DEPLOYMENT_TYPE_CREATE.to_string(),
            // Provisioning is asynchronous: the call answers the status the real service
            // accepts an environment in, and the clock owes it the settled one.
            status: ENVIRONMENT_STATUS_CREATING.to_string(),
            status_due_ms: Some(now + ENVIRONMENT_SETTLE_MS),
            created_by,
            created_at_ms: now,
            // Nothing has changed the environment yet, so its last update IS its creation.
            updated_at_ms: now,
        };

        // The domain was read under this same lock a few lines up, so it is still there; if
        // it somehow were not, the environment would be dropped while the response said it was
        // created, so that impossible case is answered as a server fault rather than silently.
        let Some(stored) = store.domains.get_mut(&input.domain_identifier) else {
            return Err(CreateEnvironmentErrorModeled::InternalServerException(
                InternalServerException {
                    message: format!(
                        "Domain {} disappeared while the environment was being stored",
                        input.domain_identifier
                    ),
                },
            )
            .into());
        };
        // `mint_id` never repeats within one process, so this slot is vacant; were it ever
        // not, inserting would silently replace a stored environment, so that is refused
        // loudly instead.
        if stored.environments.contains_key(&id) {
            return Err(CreateEnvironmentErrorModeled::InternalServerException(
                InternalServerException {
                    message: format!("the minted environment id {id} is already in use"),
                },
            )
            .into());
        }
        stored.environments.insert(id.clone(), environment);
        // Read back what was stored rather than reporting the record this handler built: the
        // response is built from what this call actually persisted, so a 201 can never report
        // an environment the store does not hold.
        stored
            .environments
            .get(&id)
            .map(crate::state::Environment::create_output)
            .ok_or_else(|| {
                CreateEnvironmentErrorModeled::InternalServerException(InternalServerException {
                    message: format!("the environment {id} was not stored"),
                })
                .into()
            })
    }
}

/// What the create resolved from the domain before it wrote anything: the blueprint the
/// environment is provisioned by and what that blueprint says about it, plus the account and
/// Region the environment profile — when the request named one — places the environment in.
struct ResolvedBlueprint {
    id: String,
    provider: String,
    provisioning_properties: crate::ops::types::ProvisioningProperties,
    profile_account: Option<String>,
    profile_region: Option<String>,
}
