// SPDX-License-Identifier: CC0-1.0

//! `AWS::AppConfig::Deployment`, as it lives in the AWS AppConfig service itself.
//!
//! A deployment is not a record of this service: `appconfig:StartDeployment` STARTS one rollout
//! of one configuration version into one environment, allocating the `DeploymentNumber` every
//! later call on it is addressed by, and that service then carries the rollout through the
//! stages its deployment strategy paces — `appconfig:StopDeployment` being the only call that
//! acts on one still in flight. So a create of this type does work of its OWN in another
//! service — it runs that profile's validators, invokes the extensions bound at the start of a
//! deployment and sets the clock that paces the rollout — which is why the two calls that do
//! that work are made ON that service's own API, dispatched in process
//! ([`in_process_appconfig`]): a rollout any API started is one this service resolves, and the
//! number that call answered is the one `GetDeployment` takes back.
//!
//! READING one is reading the store those calls wrote ([`held`]), the way every other
//! `AWS::AppConfig::*` resource of this service is read (`crate::state::native::appconfig`): the
//! record that service's own `GetDeployment` answers from is the record reported here, brought
//! up to the state the CLOCK already owes it first — a rollout whose growth intervals and bake
//! time have elapsed finished without anybody calling, which is a transition owed at that
//! instant whether or not this read happened.
//!
//! ## The identifier
//!
//! The type's schema points `primaryIdentifier` at
//! `[/properties/ApplicationId, /properties/EnvironmentId, /properties/DeploymentNumber]`
//! ([`::service_common::cfn_provisioning::declared_identifiers`] holds that record), so one
//! resource is identified by all three together and this service carries them as one
//! `Identifier` — the values joined by the registry's delimiter
//! ([`crate::state::COMPOUND_IDENTIFIER_DELIMITER`]). The last of them is the number AWS
//! AppConfig ALLOCATES, which no desired state carries: it is known only once
//! `StartDeployment` has answered, which is why the request is accepted naming no resource and
//! reports the identifier that call answered ([`create`]). Without it a client could not reach
//! the deployment it just created at all — `GetDeployment`, `StopDeployment` and this
//! service's own `GetResource` and `DeleteResource` all address one rollout by that triple.
//!
//! ## What a refusal carries
//!
//! A call AWS AppConfig refused is reported as that service's own verdict ([`refusal_of`]):
//! the error code it named decides the `HandlerErrorCode` the resource operation request fails
//! with, and the message it worded is the diagnostic. Nothing here re-words it.

use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_appconfig_amazonappconfig::state as appconfig;
use ::service_common::relayed_refusal::{relayed_refusal_message, RelayedCall};

use super::{answered_error, tag_entries, text, Progress, Refusal, TAGS};

/// The AWS AppConfig store a read of this type is answered from: that service's OWN state,
/// reached through the shared engine ([`crate::state::native::NativeResources::appconfig`]), so
/// a rollout that service holds is the one reported here whichever API started it.
type Store = ::engine::ServiceState<crate::state::native::AppConfigState>;

/// The owning service's SDK CLIENT this type's handler reports an error AWS AppConfig raised
/// through, named as that client's rendering of an exception names the service: this handler
/// RELAYS what that service answered, so the refusal a client reads carries AppConfig's own
/// sentence inside the account of the refused call rather than a sentence of this service's.
const SDK_CLIENT: &str = "AppConfig";

/// The statuses AWS AppConfig's own model declares for the refusals this handler relays, used
/// where its answer carried no status of its own: `BadRequestException` is HTTP 400,
/// `ConflictException` 409 and `InternalServerException` 500
/// (`smithy_query(query="operation",operation="StartDeployment")`).
const BAD_REQUEST_STATUS: u16 = 400;
const CONFLICT_STATUS: u16 = 409;
const INTERNAL_ERROR_STATUS: u16 = 500;

/// And `ResourceNotFoundException`, HTTP 404, which the same operation declares for a resource
/// the call NAMED that AWS AppConfig does not hold.
const NOT_FOUND_STATUS: u16 = 404;

/// The `TypeName` this module stands behind.
pub const TYPE_NAME: &str = "AWS::AppConfig::Deployment";

/// The FIRST pointer of this type's compound primary identifier — the property the record of a
/// resource of it carries that identifier under, exactly as the other compound AppConfig types
/// do (`crate::state::native::appconfig`). WHICH properties the identifier is made of is the
/// type's schema's to state, read from this crate's one reading of it
/// ([`crate::state::identifier_properties`]).
pub const IDENTIFIER_PROPERTY: &str = "ApplicationId";

/// The properties naming the estate the rollout belongs to, which ADDRESS every call on it
/// rather than travelling in a body: both are `@httpLabel`s of `StartDeployment`.
const APPLICATION_ID: &str = "ApplicationId";
const ENVIRONMENT_ID: &str = "EnvironmentId";

/// The number AWS AppConfig allocated for the rollout — the last pointer of the identifier,
/// and one of the two properties of this type that service computes.
const DEPLOYMENT_NUMBER: &str = "DeploymentNumber";

/// The other: the lifecycle state that service reports the rollout in, which it moves as the
/// rollout is carried out (`smithy_query(query="shape",shape="DeploymentState")` names the
/// values it takes) and which no caller supplies.
const DEPLOYMENT_STATE: &str = "State";

/// The remaining members `StartDeployment` takes, each spelled as this type's schema spells
/// the property it travels in.
const CONFIGURATION_PROFILE_ID: &str = "ConfigurationProfileId";
const CONFIGURATION_VERSION: &str = "ConfigurationVersion";
const DEPLOYMENT_STRATEGY_ID: &str = "DeploymentStrategyId";
const DESCRIPTION: &str = "Description";
const KMS_KEY_IDENTIFIER: &str = "KmsKeyIdentifier";
const DYNAMIC_EXTENSION_PARAMETERS: &str = "DynamicExtensionParameters";

/// The three members `StartDeployment` marks required beyond the two labels that address it
/// (`smithy_query(query="operation",operation="StartDeployment")` on that service's model), so
/// a desired state stating none of one is refused naming the property rather than sent as a
/// call that service would refuse for a member this side could see was missing.
const REQUIRED_PROPERTIES: &[&str] = &[
    CONFIGURATION_PROFILE_ID,
    CONFIGURATION_VERSION,
    DEPLOYMENT_STRATEGY_ID,
];

/// The `DeploymentState` values AWS AppConfig reports a rollout it is still carrying out in:
/// "VALIDATING", "DEPLOYING" and "BAKING" are the stages of one in flight and "ROLLING_BACK"
/// the unwinding of one (`smithy_query(query="shape",shape="DeploymentState")`).
const IN_FLIGHT: &[&str] = &["VALIDATING", "DEPLOYING", "BAKING", "ROLLING_BACK"];

/// The state a rollout that carried its configuration all the way out reaches, which is the one
/// that COMPLETES a create: "COMPLETE".
const COMPLETE: &str = "COMPLETE";

/// Whether `property` is one of this type's the OWNING service COMPUTES.
///
/// The schema's `readOnlyProperties` are held in this crate's one catalogue of them
/// ([`crate::state::read_only_properties`]), so this module restates none of them; that
/// catalogue leaves out the properties the resource is ADDRESSED by, because a patch that
/// would change one is refused as the create-only property it is, and the one of those this
/// service does not take from the caller is added back here — the number is AWS AppConfig's to
/// allocate, so no desired state may ask for it.
fn read_only_properties() -> Vec<String> {
    let mut computed = crate::state::read_only_properties(TYPE_NAME, IDENTIFIER_PROPERTY);
    computed.push(DEPLOYMENT_NUMBER.to_string());
    computed
}

/// The deployment `identifier` names, as the owning service's own record reports it, or `None`
/// when that service holds no such rollout.
pub fn read(store: Option<&Store>, identifier: &str) -> Option<Value> {
    let addressed = Addressed::of(identifier).ok()?;
    held(store?, &addressed, SystemTime::now()).map(|(model, _)| model)
}

/// The deployment `addressed` names: the resource model this service reports for it, and the
/// `DeploymentState` the owning record holds the rollout in — or `None` for a rollout AWS
/// AppConfig does not hold.
///
/// The state is IN the model ([`model`] projects it onto `State`) and travels beside it as well,
/// for the request following that service's own lifecycle ([`progress`]) to judge the rollout by
/// without reading the document back apart.
///
/// The environment the rollout is in is brought up to the state the clock already owes it at
/// `at` first, exactly as that service's own read of a deployment does
/// (`appconfig::Environment::materialize`): every transition that applies was due at an instant
/// that has passed whether or not anybody asked, so what is reported is where the rollout had
/// already got to rather than where the last call left it.
fn held(store: &Store, addressed: &Addressed, at: SystemTime) -> Option<(Value, String)> {
    let mut store = store.lock();
    let environment = store
        .application_mut(&addressed.application_id)?
        .environments
        .get_mut(&addressed.environment_id)?;
    environment.materialize(at);
    environment
        .deployments
        .get(&addressed.deployment_number)
        .map(|deployment| (model(deployment), deployment.state.clone()))
}

/// The deployments AWS AppConfig holds, as `(primary identifier, resource model)` in identifier
/// order: at most `limit` of them, and only those whose identifier sorts AFTER `after`.
///
/// A rollout lives under ONE environment of ONE application, so the walk is the estate's: the
/// applications that service holds, the environments under each and the deployments of each
/// environment. The window is kept as the walk goes, so what is held is never more than the page
/// this listing is about to report.
pub fn list(store: Option<&Store>, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
    let Some(store) = store else {
        return Vec::new();
    };
    let at = SystemTime::now();
    // Every rollout the estate holds, addressed before anything is read: the models below are
    // read one at a time, each through the same materialising read a single resource goes
    // through, so no listing reports a state the clock had already moved past.
    let addressed: Vec<Addressed> = {
        let held = store.lock();
        held.all_applications()
            .flat_map(|application| {
                application.environments.values().flat_map(|environment| {
                    environment.deployments.values().map(|deployment| Addressed {
                        application_id: environment.application_id.clone(),
                        environment_id: environment.id.clone(),
                        deployment_number: deployment.deployment_number,
                    })
                })
            })
            .collect()
    };
    let mut window: Vec<(String, Addressed)> = addressed
        .into_iter()
        .map(|addressed| (addressed.identifier(), addressed))
        .filter(|(identifier, _)| after.is_none_or(|after| identifier.as_str() > after))
        .collect();
    window.sort_by(|(left, _), (right, _)| left.cmp(right));
    window.truncate(limit);
    window
        .into_iter()
        .filter_map(|(identifier, addressed)| {
            held(store, &addressed, at).map(|(model, _)| (identifier, model))
        })
        .collect()
}

/// Start the deployment the resource model `properties` describes, in `region`, and answer the
/// identifier the rollout then answers to: the application, the environment and the
/// `DeploymentNumber` AWS AppConfig allocated.
pub async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    properties: &Value,
) -> Result<String, Refusal> {
    let desired = DesiredDeployment::read(properties)?;
    // The two ids `StartDeployment` is addressed by, without which there is no environment to
    // roll a configuration into.
    let (Some(application_id), Some(environment_id)) = (
        desired.application_id.clone(),
        desired.environment_id.clone(),
    ) else {
        return Err(Refusal::invalid(format!(
            "{APPLICATION_ID} and {ENVIRONMENT_ID} are required to create a resource of type \
             {TYPE_NAME}"
        )));
    };
    for property in REQUIRED_PROPERTIES {
        if !desired.states(property) {
            return Err(Refusal::invalid(format!(
                "{property} is required to create a resource of type {TYPE_NAME}"
            )));
        }
    }
    let client = in_process_appconfig(ctx, region);
    let mut request = client
        .start_deployment()
        .application_id(&application_id)
        .environment_id(&environment_id)
        .set_configuration_profile_id(desired.configuration_profile_id.clone())
        .set_configuration_version(desired.configuration_version.clone())
        .set_deployment_strategy_id(desired.deployment_strategy_id.clone())
        .set_description(desired.description.clone())
        .set_kms_key_identifier(desired.kms_key_identifier.clone());
    for (key, value) in &desired.tags {
        request = request.tags(key, value);
    }
    for (name, value) in &desired.dynamic_extension_parameters {
        request = request.dynamic_extension_parameters(name, value);
    }
    let started = request.send().await.map_err(refusal_of)?;
    // The rollout answers to the triple that service's own calls address one by, with each part
    // as THAT service reported it.
    Ok(Addressed {
        application_id: started
            .application_id
            .clone()
            .unwrap_or(application_id),
        environment_id: started
            .environment_id
            .clone()
            .unwrap_or(environment_id),
        deployment_number: started.deployment_number,
    }
    .identifier())
}

/// Remove the deployment `identifier` names in `region`.
///
/// AWS AppConfig publishes no call that REMOVES a deployment: the only call that acts on one
/// that exists is `StopDeployment`, which "stops a deployment" that is still being carried out.
/// So a rollout still in flight is stopped, and one that has already reached a state that
/// service no longer leaves is the record of what was deployed — there is nothing left to take
/// away, so the removal is already done. Judged on the state that service reports, never on a
/// message.
pub async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    store: Option<&Store>,
    region: &str,
    identifier: &str,
) -> Result<(), Refusal> {
    let addressed = Addressed::of(identifier)?;
    let (_, state) = store
        .and_then(|store| held(store, &addressed, SystemTime::now()))
        .ok_or(Refusal::NotFound)?;
    if !IN_FLIGHT.contains(&state.as_str()) {
        return Ok(());
    }
    in_process_appconfig(ctx, region)
        .stop_deployment()
        .application_id(&addressed.application_id)
        .environment_id(&addressed.environment_id)
        .deployment_number(addressed.deployment_number)
        .send()
        .await
        .map_err(refusal_of)
        .map(|_| ())
}

/// Where AWS AppConfig's own lifecycle for the deployment `identifier` names has got to, for a
/// request that is following it.
///
/// A rollout is NOT finished when `StartDeployment` answers: that call answers it `DEPLOYING` at
/// 0% of its targets for any strategy that paces a stage, and
/// `Deployment$PercentageComplete` is "the percentage of targets for which the deployment is
/// available" — so a create is reported finished only once that service's record reports the
/// rollout `COMPLETE`. A rollout it reports `ROLLED_BACK` or `REVERTED` carried the
/// configuration out and took it away again, which is no rollout a create can report as made, so
/// the request fails carrying the state that service holds rather than waiting for one it will
/// never leave.
///
/// A DELETE stopped a rollout still in flight, so what it waits for is that service reporting
/// the rollout in a state it no longer leaves — and a rollout it no longer holds at all is the
/// state the delete asked for.
pub fn progress(store: Option<&Store>, identifier: &str, operation: &str) -> Progress {
    let addressed = match Addressed::of(identifier) {
        Ok(addressed) => addressed,
        Err(refusal) => return Progress::Failed(refusal),
    };
    let reported = store.and_then(|store| held(store, &addressed, SystemTime::now()));
    let state = reported
        .as_ref()
        .map(|(_, state)| state.clone())
        .unwrap_or_default();
    if operation == crate::state::OPERATION_DELETE {
        return match reported {
            Some(_) if IN_FLIGHT.contains(&state.as_str()) => Progress::Running,
            _ => Progress::Settled(None),
        };
    }
    let Some((reported, _)) = reported else {
        return Progress::Failed(Refusal::NotFound);
    };
    if state == COMPLETE {
        return Progress::Settled(Some(reported));
    }
    if IN_FLIGHT.contains(&state.as_str()) {
        return Progress::Running;
    }
    Progress::Failed(Refusal::rejected(format!(
        "AWS AppConfig reports the deployment {identifier} as {state}"
    )))
}

/// The three values every call on one rollout addresses it by: the application, the environment
/// and the number AWS AppConfig allocated.
#[derive(Debug, Clone)]
struct Addressed {
    application_id: String,
    environment_id: String,
    deployment_number: i32,
}

impl Addressed {
    /// The three parts `identifier` carries, or why that reference names no deployment.
    ///
    /// The identifier of a resource of this type is the values of its schema's pointers joined
    /// by the registry's delimiter, so a reference carrying anything else — the wrong number of
    /// parts, or a last part that is no deployment number — identifies no rollout at all.
    fn of(identifier: &str) -> Result<Self, Refusal> {
        let parts: Vec<&str> = identifier
            .split(crate::state::COMPOUND_IDENTIFIER_DELIMITER)
            .collect();
        let [application_id, environment_id, number] = parts.as_slice() else {
            return Err(Self::unaddressable(identifier));
        };
        let Ok(deployment_number) = number.parse::<i32>() else {
            return Err(Self::unaddressable(identifier));
        };
        if application_id.is_empty() || environment_id.is_empty() {
            return Err(Self::unaddressable(identifier));
        }
        Ok(Self {
            application_id: (*application_id).to_string(),
            environment_id: (*environment_id).to_string(),
            deployment_number,
        })
    }

    /// Why a reference names no deployment of this type: it is not the triple the type's
    /// schema declares one is identified by, which is what a caller has to send instead.
    fn unaddressable(identifier: &str) -> Refusal {
        Refusal::invalid(format!(
            "{identifier} is not the {} the primary identifier of {TYPE_NAME} is made of",
            crate::state::identifier_properties(TYPE_NAME, IDENTIFIER_PROPERTY).join(", ")
        ))
    }

    /// The one `Identifier` this service names the rollout by.
    fn identifier(&self) -> String {
        let delimiter = crate::state::COMPOUND_IDENTIFIER_DELIMITER;
        format!(
            "{}{delimiter}{}{delimiter}{}",
            self.application_id, self.environment_id, self.deployment_number
        )
    }
}

/// The resource model one deployment renders as: the type's properties the owning service's own
/// record carries, and only those it HAS.
///
/// Both of the properties the owning service COMPUTES are in it — the number it allocated and
/// the `DeploymentState` it reports the rollout in — because a read-only property is part of the
/// record that service keeps and so part of every model reported for the resource.
///
/// `DynamicExtensionParameters` is NOT in it: the schema declares it `writeOnly` — it is the
/// parameter map a declaration passes to the extensions invoked at the start of the rollout,
/// which no read of the rollout reports.
fn model(deployment: &appconfig::Deployment) -> Value {
    let mut model = Map::new();
    for (property, value) in [
        (APPLICATION_ID, Some(deployment.application_id.clone())),
        (ENVIRONMENT_ID, Some(deployment.environment_id.clone())),
        (
            CONFIGURATION_PROFILE_ID,
            Some(deployment.configuration_profile_id.clone()),
        ),
        (
            CONFIGURATION_VERSION,
            Some(deployment.configuration_version.clone()),
        ),
        (
            DEPLOYMENT_STRATEGY_ID,
            Some(deployment.deployment_strategy_id.clone()),
        ),
        (DESCRIPTION, deployment.description.clone()),
        (KMS_KEY_IDENTIFIER, deployment.kms_key_identifier.clone()),
    ] {
        if let Some(value) = value {
            model.insert(property.to_string(), Value::from(value));
        }
    }
    model.insert(
        DEPLOYMENT_NUMBER.to_string(),
        Value::from(deployment.deployment_number),
    );
    model.insert(
        DEPLOYMENT_STATE.to_string(),
        Value::from(deployment.state.clone()),
    );
    if !deployment.tags.is_empty() {
        let mut tags: Vec<(&String, &String)> = deployment.tags.iter().collect();
        tags.sort_by_key(|(key, _)| *key);
        model.insert(
            TAGS.to_string(),
            Value::Array(
                tags.into_iter()
                    .map(|(key, value)| {
                        let mut entry = Map::new();
                        entry.insert(super::TAG_KEY.to_string(), Value::from(key.clone()));
                        entry.insert(super::TAG_VALUE.to_string(), Value::from(value.clone()));
                        Value::Object(entry)
                    })
                    .collect(),
            ),
        );
    }
    Value::Object(model)
}

/// What a resource model asks a deployment to be: the members `StartDeployment` takes, each
/// read off the model's properties.
#[derive(Debug, Default)]
struct DesiredDeployment {
    application_id: Option<String>,
    environment_id: Option<String>,
    configuration_profile_id: Option<String>,
    configuration_version: Option<String>,
    deployment_strategy_id: Option<String>,
    description: Option<String>,
    kms_key_identifier: Option<String>,
    dynamic_extension_parameters: Vec<(String, String)>,
    tags: Vec<(String, String)>,
}

impl DesiredDeployment {
    /// Read `properties` as the model of a deployment — or state why AWS AppConfig would not
    /// take it.
    ///
    /// The type's read-only property is the owning service's to compute, so a desired state may
    /// not ask for it: there is no rollout yet to hold one, and a create that named a number
    /// would be naming a rollout that service has not allocated.
    fn read(properties: &Value) -> Result<Self, Refusal> {
        let Some(model) = properties.as_object() else {
            return Err(Refusal::invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut desired = Self::default();
        let computed = read_only_properties();
        for (property, value) in model {
            if computed.contains(property) {
                return Err(Refusal::invalid(format!(
                    "{property} is a read-only property of {TYPE_NAME}"
                )));
            }
            match property.as_str() {
                APPLICATION_ID => desired.application_id = Some(text(property, value)?),
                ENVIRONMENT_ID => desired.environment_id = Some(text(property, value)?),
                CONFIGURATION_PROFILE_ID => {
                    desired.configuration_profile_id = Some(text(property, value)?);
                }
                CONFIGURATION_VERSION => {
                    desired.configuration_version = Some(text(property, value)?);
                }
                DEPLOYMENT_STRATEGY_ID => {
                    desired.deployment_strategy_id = Some(text(property, value)?);
                }
                DESCRIPTION => desired.description = Some(text(property, value)?),
                KMS_KEY_IDENTIFIER => desired.kms_key_identifier = Some(text(property, value)?),
                DYNAMIC_EXTENSION_PARAMETERS => {
                    desired.dynamic_extension_parameters = parameter_entries(value)?;
                }
                TAGS => desired.tags = tag_entries(value)?,
                other => {
                    return Err(Refusal::invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )));
                }
            }
        }
        Ok(desired)
    }

    /// Whether this model states a value for `property`, for the members the create cannot be
    /// made without ([`REQUIRED_PROPERTIES`]) — one reading, so the check and the catalogue
    /// cannot name different members.
    fn states(&self, property: &str) -> bool {
        match property {
            CONFIGURATION_PROFILE_ID => self.configuration_profile_id.is_some(),
            CONFIGURATION_VERSION => self.configuration_version.is_some(),
            DEPLOYMENT_STRATEGY_ID => self.deployment_strategy_id.is_some(),
            APPLICATION_ID => self.application_id.is_some(),
            ENVIRONMENT_ID => self.environment_id.is_some(),
            _ => false,
        }
    }
}

/// The dynamic extension parameters `value` carries — "a map of dynamic extension parameter
/// names to values to pass to associated extensions with PRE_START_DEPLOYMENT actions"
/// (`StartDeployment$DynamicExtensionParameters`) — or why it is not that map.
fn parameter_entries(value: &Value) -> Result<Vec<(String, String)>, Refusal> {
    let Some(entries) = value.as_object() else {
        return Err(Refusal::invalid(format!(
            "{DYNAMIC_EXTENSION_PARAMETERS} must be a map of parameter names to values"
        )));
    };
    let mut parameters = Vec::with_capacity(entries.len());
    for (name, parameter) in entries {
        parameters.push((name.clone(), text(name, parameter)?));
    }
    Ok(parameters)
}

/// A call AWS AppConfig refused, as the refusal this service reports: the error code that
/// service NAMED decides which handler verdict the resource operation request fails with, and
/// the message it worded is the diagnostic — passed on rather than re-worded, inside this
/// handler's client's account of the refused call ([`relayed`]).
fn refusal_of<E>(
    error: ::aws_smithy_runtime_api::client::result::SdkError<
        E,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> Refusal
where
    ::aws_smithy_runtime_api::client::result::SdkError<
        E,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >: ::aws_smithy_types::error::metadata::ProvideErrorMetadata + ::std::fmt::Display,
{
    // The status that service ANSWERED the refused call with, read off its own answer, so the
    // envelope states the status the call really came back with; the modelled status of the
    // refusal's own class stands in where the answer carried none.
    let answered = error
        .raw_response()
        .map(|response| response.status().as_u16());
    let (code, detail) = answered_error(error);
    match code.as_str() {
        // The modelled 404 of every call of this service that addresses a resource: it holds
        // no such application, environment, configuration profile, version or deployment —
        // which for a create is a resource the MODEL named, so that service's own sentence is
        // what says which one.
        "ResourceNotFoundException" => {
            Refusal::missing(relayed(&detail, answered.unwrap_or(NOT_FOUND_STATUS)))
        }
        // "The input fails to satisfy the constraints specified by an Amazon Web Services
        // service", which for this type is a fault in the resource model the request carried.
        "BadRequestException" => {
            Refusal::invalid(relayed(&detail, answered.unwrap_or(BAD_REQUEST_STATUS)))
        }
        // "The request could not be processed because of conflict in the current state of the
        // resource", which for a create is a rollout already under way in that environment.
        "ConflictException" => {
            Refusal::already_exists(relayed(&detail, answered.unwrap_or(CONFLICT_STATUS)))
        }
        _ => Refusal::rejected(relayed(&detail, answered.unwrap_or(INTERNAL_ERROR_STATUS))),
    }
}

/// AWS AppConfig's own sentence as this handler reports it: that sentence verbatim, then the
/// clause its client states around the call it relayed — which service answered, with what
/// status, that call's own request id and the attempts its SDK made at it.
///
/// The workspace's ONE rendering of that envelope, so a client parsing the service or the
/// status back out of a message reads one form whichever emulated service relayed the call.
fn relayed(reason: &str, status: u16) -> String {
    relayed_refusal_message(reason, RelayedCall::once(SDK_CLIENT, status))
}

/// An AWS AppConfig client whose transport is the framework's IN-PROCESS callback into this
/// same emulator — the one way this crate reaches the service that owns this type.
///
/// The callback is the framework's documented seam for calling another emulated service: it
/// dispatches to the service mounted beside this one INSIDE this process. No socket is opened,
/// no host name is resolved, nothing outside this process is reachable through it, and nothing
/// a request carries can steer it elsewhere — the endpoint URL exists because the SDK requires
/// one, and the only part of it a caller contributes is the Region token its own credential
/// scope named, which `crate::state::request_region` has already narrowed to the characters a
/// Region name is made of. The credentials are the emulator's own; the caller's
/// `Authorization` header is never forwarded.
fn in_process_appconfig(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_appconfig::Client {
    let config = ::aws_sdk_appconfig::Config::builder()
        .behavior_version(::aws_sdk_appconfig::config::BehaviorVersion::latest())
        .region(::aws_sdk_appconfig::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://appconfig.{region}.amazonaws.com"))
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .http_client(ctx.callback().http_client())
        // The transport is in-process: nothing to retry, time out or watch for a stalled
        // stream, and each would need a sleep implementation this client is not given.
        .retry_config(::aws_sdk_appconfig::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_appconfig::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_appconfig::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_appconfig::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_appconfig::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a resource of this type is identified by the three values its schema's
    /// `primaryIdentifier` points at, joined by the registry's delimiter — so that one value
    /// round-trips to the three parts every AWS AppConfig call on the rollout is addressed by,
    /// and a reference of any other shape names no deployment.
    ///
    /// The rows differ along what the rule generalises over: how many parts the reference
    /// carries, whether the last one is a number, and whether a part is empty.
    #[test]
    fn a_deployment_answers_to_the_triple_its_own_api_addresses_one_by() {
        let delimiter = crate::state::COMPOUND_IDENTIFIER_DELIMITER;
        let addressable = [
            ("the first rollout of an environment", "abc1234", "def5678", 1),
            ("a later rollout", "wxyz", "mnop", 42),
            ("one whose number ran past a page", "a1b2c3d", "e4f5g6h", 1_024),
        ];
        for (case, application_id, environment_id, deployment_number) in addressable {
            let identifier =
                format!("{application_id}{delimiter}{environment_id}{delimiter}{deployment_number}");
            let addressed = Addressed::of(&identifier)
                .unwrap_or_else(|refusal| panic!("case {case:?}: expected the triple to address a deployment, got {refusal:?}"));
            assert_eq!(
                (
                    addressed.application_id.as_str(),
                    addressed.environment_id.as_str(),
                    addressed.deployment_number
                ),
                (application_id, environment_id, deployment_number),
                "case {case:?}: expected the three parts of {identifier:?}, got {addressed:?}"
            );
            assert_eq!(
                addressed.identifier(),
                identifier,
                "case {case:?}: expected the identifier to round-trip, got {:?}",
                addressed.identifier()
            );
        }

        let unaddressable = [
            ("no delimiter at all", "abc1234".to_string()),
            ("only the two ids", format!("abc1234{delimiter}def5678")),
            (
                "a fourth part",
                format!("abc1234{delimiter}def5678{delimiter}1{delimiter}2"),
            ),
            (
                "a last part that is no number",
                format!("abc1234{delimiter}def5678{delimiter}latest"),
            ),
            ("an empty application", format!("{delimiter}def5678{delimiter}1")),
            ("an empty environment", format!("abc1234{delimiter}{delimiter}1")),
        ];
        for (case, identifier) in unaddressable {
            let refused = Addressed::of(&identifier);
            assert!(
                refused.is_err(),
                "case {case:?}: expected {identifier:?} to name no deployment, got {refused:?}"
            );
        }
    }

    /// RULE: the number AWS AppConfig allocates is the owning service's to compute, so a
    /// desired state naming it describes a rollout that service has not made.
    #[test]
    fn a_create_may_not_name_the_number_the_owning_service_allocates() {
        let computed = read_only_properties();
        assert!(
            computed.contains(&DEPLOYMENT_NUMBER.to_string()),
            "expected the allocated number to be one the owning service computes, got \
             {computed:?}"
        );
        for property in &computed {
            let model = ::serde_json::json!({
                APPLICATION_ID: "abc1234",
                ENVIRONMENT_ID: "def5678",
                CONFIGURATION_PROFILE_ID: "ghi9012",
                CONFIGURATION_VERSION: "1",
                DEPLOYMENT_STRATEGY_ID: "jkl3456",
                property.as_str(): 7,
            });
            let refusal = DesiredDeployment::read(&model).err();
            assert_eq!(
                refusal,
                Some(Refusal::invalid(format!(
                    "{property} is a read-only property of {TYPE_NAME}"
                ))),
                "property {property:?}: expected a create naming it to be refused, got \
                 {refusal:?}"
            );
        }
    }

    /// RULE: every member `StartDeployment` requires is one the desired state has to state, and
    /// the refusal names the property that is missing rather than failing the call downstream.
    #[test]
    fn a_model_missing_a_required_member_names_that_property() {
        let complete = ::serde_json::json!({
            APPLICATION_ID: "abc1234",
            ENVIRONMENT_ID: "def5678",
            CONFIGURATION_PROFILE_ID: "ghi9012",
            CONFIGURATION_VERSION: "1",
            DEPLOYMENT_STRATEGY_ID: "jkl3456",
        });
        for property in REQUIRED_PROPERTIES {
            let mut model = complete.clone();
            model
                .as_object_mut()
                .expect("the model is an object")
                .remove(*property);
            let desired = DesiredDeployment::read(&model)
                .unwrap_or_else(|refusal| panic!("property {property:?}: expected the model to be read, got {refusal:?}"));
            assert!(
                !desired.states(property),
                "property {property:?}: expected the model to state none of it, got {desired:?}"
            );
            // ...and every other required member is still stated, so the refusal names the one
            // that is missing.
            for other in REQUIRED_PROPERTIES.iter().filter(|other| *other != property) {
                assert!(
                    desired.states(other),
                    "property {property:?}: expected {other:?} to still be stated, got \
                     {desired:?}"
                );
            }
        }
    }
}
