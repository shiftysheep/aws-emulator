// SPDX-License-Identifier: CC0-1.0

//! `AWS::CloudFormation::StackSet`, as it lives in the CloudFormation service itself.
//!
//! A stack set is not a record of this service: `cloudformation:CreateStackSet` creates it,
//! `cloudformation:DescribeStackSet` reports it, `cloudformation:UpdateStackSet` changes it and
//! `cloudformation:DeleteStackSet` removes it — and the stack instances it deploys are stacks
//! that service creates in the accounts and Regions the deployment targets name
//! (`cloudformation:CreateStackInstances`). None of that is anything this service could do to a
//! record of its own, so every answer here is a call on that service's OWN API, dispatched in
//! process ([`in_process_cloudformation`]): what a `CreateResource` of this type starts is a
//! REAL stack set, which that service's own `DescribeStackSet` then reports, and a success this
//! service reports for one is backed by that record.
//!
//! ## The resource model
//!
//! Catalog source: the `AWS::CloudFormation::StackSet` resource provider schema's
//! `properties`, whose `primaryIdentifier` is `/properties/StackSetId` — the id
//! CloudFormation assigns the stack set — whose `createOnlyProperties` are
//! `/properties/StackSetName` and `/properties/PermissionModel` (the name a stack set answers
//! to in its Region and the model its operations' roles come from are settled when it is
//! created), and whose `readOnlyProperties` is that same id. A property is carried in the form
//! the schema declares it: the stack set's parameters and its stack instances' parameter
//! overrides as LISTS of `{ ParameterKey, ParameterValue }` pairs, its tags as a list of
//! `{ Key, Value }` pairs, its automatic deployment and managed execution as the objects their
//! definitions declare.
//!
//! The template is reported BY VALUE and asked for by either: a stack set's own read answers
//! the document it was created from, so a model a client round-trips carries it and a patch
//! that changes it is what an update deploys; the `TemplateURL` it may be fetched from, the
//! `CallAs` a call is made as, the `OperationPreferences` an instance operation is paced by and
//! the `StackInstancesGroup` an instance operation deploys are `writeOnlyProperties` of this
//! type, which no read reports.
//!
//! ## What a refusal carries
//!
//! A call CloudFormation refused is reported as that service's own verdict
//! ([`refusal_of`]): the error code it named decides the `HandlerErrorCode` the resource
//! operation request fails with, and the message it worded is the diagnostic. Nothing here
//! re-words it.

use ::serde_json::{Map, Value};

use super::{
    answered_error, flag, in_process_cloudformation, tag_entries, text, text_list, Progress,
    Refusal, MAX_OWNING_PAGES, TAGS, TAG_KEY, TAG_VALUE,
};

/// The `TypeName` this module stands behind.
pub const TYPE_NAME: &str = "AWS::CloudFormation::StackSet";

/// The property that carries the type's primary identifier, which its schema's
/// `primaryIdentifier` points at (`/properties/StackSetId`): the id CloudFormation assigns the
/// stack set, which its own calls address one by beside its name.
pub const IDENTIFIER_PROPERTY: &str = "StackSetId";

/// The stack set's name (`StackSetName`), which the schema declares create-only: it is what
/// CloudFormation's own calls name the stack set by in its Region, and it cannot change while
/// the stack set stays the same stack set.
const STACK_SET_NAME: &str = "StackSetName";

/// "A description of the StackSet."
const DESCRIPTION: &str = "Description";

/// The template the stack set deploys, by value — which its read DOES report.
const TEMPLATE_BODY: &str = "TemplateBody";

/// The same template BY REFERENCE, a `writeOnlyProperties` member of this type: a stack set's
/// read reports the document itself rather than where it was fetched from.
const TEMPLATE_URL: &str = "TemplateURL";

/// "The input parameters for the StackSet template", as this type's schema carries them: a
/// list of `{ ParameterKey, ParameterValue }` pairs.
const PARAMETERS: &str = "Parameters";
const PARAMETER_KEY: &str = "ParameterKey";
const PARAMETER_VALUE: &str = "ParameterValue";

/// The capabilities the stack set's template is deployed with.
const CAPABILITIES: &str = "Capabilities";

/// "Describes how the IAM roles required for StackSet operations are created", which the
/// schema declares create-only and `required`.
const PERMISSION_MODEL: &str = "PermissionModel";

/// "The Amazon Resource Name (ARN) of the IAM role to use to create this StackSet."
const ADMINISTRATION_ROLE_ARN: &str = "AdministrationRoleARN";

/// "The name of the IAM execution role to use to create the StackSet."
const EXECUTION_ROLE_NAME: &str = "ExecutionRoleName";

/// "Describes whether StackSets automatically deploys to Organizations accounts that are
/// added to a target organization or organizational unit", and the two members its definition
/// declares.
const AUTO_DEPLOYMENT: &str = "AutoDeployment";
const AUTO_DEPLOYMENT_ENABLED: &str = "Enabled";
const AUTO_DEPLOYMENT_RETAIN: &str = "RetainStacksOnAccountRemoval";

/// "Describes whether StackSets performs non-conflicting operations concurrently and queues
/// conflicting operations", and the member its definition declares.
const MANAGED_EXECUTION: &str = "ManagedExecution";
const MANAGED_EXECUTION_ACTIVE: &str = "Active";

/// "Specifies whether you are acting as an account administrator in the organization's
/// management account or as a delegated administrator in a member account" — a write-only
/// property, which every call this module makes about the stack set is made as.
const CALL_AS: &str = "CallAs";

/// The stack instances the stack set deploys, and the members one group of them declares: the
/// accounts and Regions one instance operation covers, and the parameter values it overrides.
const STACK_INSTANCES_GROUP: &str = "StackInstancesGroup";
const DEPLOYMENT_TARGETS: &str = "DeploymentTargets";
const DEPLOYMENT_TARGET_ACCOUNTS: &str = "Accounts";
const DEPLOYMENT_TARGET_ACCOUNTS_URL: &str = "AccountsUrl";
const DEPLOYMENT_TARGET_ORGANIZATIONAL_UNITS: &str = "OrganizationalUnitIds";
const DEPLOYMENT_TARGET_FILTER: &str = "AccountFilterType";
const REGIONS: &str = "Regions";
const PARAMETER_OVERRIDES: &str = "ParameterOverrides";

/// "Preferences for how CloudFormation performs a StackSet operation", and the members its
/// definition declares — a write-only property, carried on the instance operations a model's
/// stack instances start.
const OPERATION_PREFERENCES: &str = "OperationPreferences";
const FAILURE_TOLERANCE_COUNT: &str = "FailureToleranceCount";
const FAILURE_TOLERANCE_PERCENTAGE: &str = "FailureTolerancePercentage";
const MAX_CONCURRENT_COUNT: &str = "MaxConcurrentCount";
const MAX_CONCURRENT_PERCENTAGE: &str = "MaxConcurrentPercentage";
const REGION_CONCURRENCY_TYPE: &str = "RegionConcurrencyType";
const REGION_ORDER: &str = "RegionOrder";
const CONCURRENCY_MODE: &str = "ConcurrencyMode";

/// The status a stack set a deletion has taken reports (`StackSetStatus$DELETED`), which is no
/// longer a stack set anything addresses.
const DELETED: &str = "DELETED";

/// Whether `property` is one of this type's the OWNING service COMPUTES.
///
/// The schema's `readOnlyProperties` are held in this crate's one catalogue of them
/// ([`crate::state::read_only_properties`]), which leaves the primary identifier out because a
/// patch that would change it is refused as the create-only property it is; it is added back
/// here, since a desired state may not ask for the identifier either.
fn read_only_properties() -> Vec<String> {
    let mut computed = crate::state::read_only_properties(TYPE_NAME, IDENTIFIER_PROPERTY);
    computed.push(IDENTIFIER_PROPERTY.to_string());
    computed
}

/// The stack set `identifier` names in `region`, as CloudFormation's own read reports it, or
/// `None` when that service holds no stack set under it.
pub async fn read(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
) -> Option<Value> {
    let client = in_process_cloudformation(ctx, region);
    match described(&client, identifier).await {
        Described::Held(stack_set) => Some(model(&stack_set)),
        Described::Absent | Described::Failed(_) => None,
    }
}

/// The stack sets CloudFormation holds in `region`, as `(primary identifier, resource model)`
/// in identifier order: at most `limit` of them, and only those whose identifier sorts AFTER
/// `after`.
///
/// A stack set a deletion has taken keeps its summary in that service's own listing under the
/// `DELETED` status, and is not a resource: such a row is left out, so what this enumerates is
/// the stack sets that EXIST — the same set a read of one resolves.
pub async fn list(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    after: Option<&str>,
    limit: usize,
) -> Vec<(String, Value)> {
    let mut held: Vec<(String, Value)> = Vec::new();
    let mut next: Option<String> = None;
    let client = in_process_cloudformation(ctx, region);
    // CloudFormation reports its stack sets in its own order and one bounded page at a time,
    // while a resource listing of this service pages in IDENTIFIER order, so the pages are
    // walked and the window kept as they go; the walk itself stops at [`MAX_OWNING_PAGES`].
    for _ in 0..MAX_OWNING_PAGES {
        let Ok(listed) = client.list_stack_sets().set_next_token(next.clone()).send().await else {
            break;
        };
        for summary in listed.summaries.unwrap_or_default() {
            let status = summary
                .status
                .as_ref()
                .map_or("", ::aws_sdk_cloudformation::types::StackSetStatus::as_str);
            if status == DELETED {
                continue;
            }
            let Some(identifier) = summary.stack_set_id.clone() else {
                continue;
            };
            if after.is_none_or(|after| identifier.as_str() > after) {
                held.push((identifier, summarised(&summary)));
            }
        }
        held.sort_by(|(left, _), (right, _)| left.cmp(right));
        held.truncate(limit);
        next = listed.next_token;
        if next.is_none() {
            break;
        }
    }
    held
}

/// Create the stack set the resource model `properties` describes, in `region`, and answer the
/// id CloudFormation assigned it — the primary identifier the resource then answers to.
///
/// The stack instances the model names are deployed by the same create: a group of them is a
/// `cloudformation:CreateStackInstances` against the stack set this call just made, so a model
/// that names stack instances leaves the stacks that service deploys for them.
pub async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    properties: &Value,
) -> Result<String, Refusal> {
    let desired = DesiredStackSet::read(properties, None)?;
    // The stack set's name is its identity in its Region, and CloudFormation's own create takes
    // it as a required member, so a model that names none describes no stack set to create.
    let Some(stack_set_name) = desired.stack_set_name.clone() else {
        return Err(Refusal::invalid(format!(
            "{STACK_SET_NAME} is required to create a resource of type {TYPE_NAME}"
        )));
    };
    let client = in_process_cloudformation(ctx, region);
    let mut request = client
        .create_stack_set()
        .stack_set_name(&stack_set_name)
        .set_description(desired.description.clone())
        .set_template_body(desired.template_body.clone())
        .set_template_url(desired.template_url.clone())
        .set_administration_role_arn(desired.administration_role_arn.clone())
        .set_execution_role_name(desired.execution_role_name.clone())
        .set_permission_model(
            desired
                .permission_model
                .as_deref()
                .map(::aws_sdk_cloudformation::types::PermissionModels::from),
        )
        .set_auto_deployment(desired.auto_deployment())
        .set_managed_execution(desired.managed_execution())
        .set_call_as(desired.call_as());
    request = desired.submitted(request);
    let created = request
        .send()
        .await
        .map_err(refusal_of)?
        .stack_set_id
        .ok_or_else(|| Refusal::rejected(NO_STACK_SET_ID.to_string()))?;
    desired.deploy_instances(&client, &stack_set_name).await?;
    Ok(created)
}

/// What a create answers with when CloudFormation reported no id for the stack set it made:
/// nothing names the resource, so the request fails rather than reporting a success with no
/// identifier.
const NO_STACK_SET_ID: &str =
    "CloudFormation reported no StackSetId for the stack set it created";

/// Apply the resource model `properties` to the stack set `identifier` names in `region`.
///
/// The model a patch was applied to carries the template the stack set's own read reported, so
/// such an update deploys the document the patch left behind — the stack set's own where
/// nothing changed it, and the changed one where something did. A model carrying no template at
/// all is CloudFormation's own `UsePreviousTemplate` update: the stack set's own template with
/// the parameters, tags, capabilities and roles the model carries.
pub async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
    properties: &Value,
) -> Result<(), Refusal> {
    let client = in_process_cloudformation(ctx, region);
    let held = match described(&client, identifier).await {
        Described::Held(stack_set) => model(&stack_set),
        Described::Absent => return Err(Refusal::NotFound),
        Described::Failed(refusal) => return Err(refusal),
    };
    let desired = DesiredStackSet::read(properties, Some(&held))?;
    let mut request = client
        .update_stack_set()
        .stack_set_name(identifier)
        .set_description(desired.description.clone())
        .set_template_body(desired.template_body.clone())
        .set_template_url(desired.template_url.clone())
        .set_administration_role_arn(desired.administration_role_arn.clone())
        .set_execution_role_name(desired.execution_role_name.clone())
        .set_auto_deployment(desired.auto_deployment())
        .set_managed_execution(desired.managed_execution())
        .set_operation_preferences(desired.operation_preferences())
        .set_call_as(desired.call_as());
    if desired.template_body.is_none() && desired.template_url.is_none() {
        request = request.use_previous_template(true);
    }
    for parameter in desired.parameters() {
        request = request.parameters(parameter);
    }
    for capability in &desired.capabilities {
        request = request.capabilities(::aws_sdk_cloudformation::types::Capability::from(
            capability.as_str(),
        ));
    }
    for (key, value) in &desired.tags {
        request = request.tags(
            ::aws_sdk_cloudformation::types::Tag::builder()
                .key(key)
                .value(value)
                .build(),
        );
    }
    request.send().await.map_err(refusal_of).map(|_| ())
}

/// Remove the stack set `identifier` names in `region`.
///
/// CloudFormation answers a delete of a stack set it no longer holds as a no-op, so its own
/// read is what decides whether there is a resource to remove: a delete that names none fails
/// with the owning handler's not-found verdict rather than reporting a removal nothing
/// performed.
pub async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
) -> Result<(), Refusal> {
    let client = in_process_cloudformation(ctx, region);
    match described(&client, identifier).await {
        Described::Held(_) => {}
        Described::Absent => return Err(Refusal::NotFound),
        Described::Failed(refusal) => return Err(refusal),
    }
    client
        .delete_stack_set()
        .stack_set_name(identifier)
        .send()
        .await
        .map_err(refusal_of)
        .map(|_| ())
}

/// Where CloudFormation's own record of the stack set `identifier` names has got to, for a
/// request whose `Operation` is `operation`.
///
/// "A stack set that CreateStackSet has created is ACTIVE": that service's create, update and
/// delete of a stack set each leave it in a settled state, so what this reports is whether the
/// record the operation asked for is the one that service now holds — the stack set itself for
/// a create or an update, and no record at all for a delete.
pub async fn progress(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
    operation: &str,
) -> Progress {
    let client = in_process_cloudformation(ctx, region);
    let removing = operation == crate::state::OPERATION_DELETE;
    match described(&client, identifier).await {
        // The record is there: that is the create or the update carried out, and a delete
        // whose stack set is still held has not taken it yet.
        Described::Held(stack_set) => match removing {
            true => Progress::Running,
            false => Progress::Settled(Some(model(&stack_set))),
        },
        // Nothing is there at all. For a delete that is the removal itself; for anything else
        // there is no resource left to report a model of, which is the not-found verdict.
        Described::Absent => match removing {
            true => Progress::Settled(None),
            false => Progress::Failed(Refusal::NotFound),
        },
        // The READ did not succeed, which says nothing about the resource: the request goes on
        // running and the next call asks again, rather than reporting an outcome this service
        // never saw.
        Described::Failed(_) => Progress::Running,
    }
}

/// What CloudFormation's own read answered about one stack set.
///
/// "CloudFormation says it holds no such stack set" and "the call did not succeed" are
/// different answers and are kept apart here: a read that could not be made reports no resource
/// as absent, and a request following a stack set is never terminated on one.
enum Described {
    /// The stack set as that read reports it.
    Held(Box<::aws_sdk_cloudformation::types::StackSet>),
    /// That service holds no stack set under this identifier: "the specified StackSet doesn't
    /// exist".
    Absent,
    /// The call itself did not succeed, in that service's own terms.
    Failed(Refusal),
}

/// Ask CloudFormation's own read about the stack set `identifier` names.
async fn described(client: &::aws_sdk_cloudformation::Client, identifier: &str) -> Described {
    let answered = client
        .describe_stack_set()
        .stack_set_name(identifier)
        .send()
        .await;
    let described = match answered {
        Ok(described) => described,
        // `StackSetNotFoundException` ("the specified StackSet doesn't exist") is that service
        // holding no such stack set, and every other failure is a call that did not succeed.
        Err(error) => {
            let (code, detail) = answered_error(error);
            return match code.as_str() {
                STACK_SET_NOT_FOUND => Described::Absent,
                _ => Described::Failed(refusal_for(&code, detail)),
            };
        }
    };
    match described.stack_set {
        Some(stack_set) => Described::Held(Box::new(stack_set)),
        None => Described::Absent,
    }
}

/// The error code CloudFormation answers a call naming a stack set it does not hold with.
const STACK_SET_NOT_FOUND: &str = "StackSetNotFoundException";

/// The resource model one stack set renders as: the schema's properties the stack set carries,
/// and only those it HAS.
fn model(stack_set: &::aws_sdk_cloudformation::types::StackSet) -> Value {
    let mut model = Map::new();
    for (property, carried) in [
        (IDENTIFIER_PROPERTY, &stack_set.stack_set_id),
        (STACK_SET_NAME, &stack_set.stack_set_name),
        (DESCRIPTION, &stack_set.description),
        (TEMPLATE_BODY, &stack_set.template_body),
        (ADMINISTRATION_ROLE_ARN, &stack_set.administration_role_arn),
        (EXECUTION_ROLE_NAME, &stack_set.execution_role_name),
    ] {
        if let Some(value) = carried {
            model.insert(property.to_string(), Value::from(value.clone()));
        }
    }
    if let Some(permission_model) = stack_set.permission_model.as_ref() {
        model.insert(
            PERMISSION_MODEL.to_string(),
            Value::from(permission_model.as_str().to_string()),
        );
    }
    let parameters = rendered_parameters(stack_set.parameters.as_deref().unwrap_or_default());
    if !parameters.is_empty() {
        model.insert(PARAMETERS.to_string(), Value::Array(parameters));
    }
    let capabilities: Vec<Value> = stack_set
        .capabilities
        .clone()
        .unwrap_or_default()
        .iter()
        .map(|capability| Value::from(capability.as_str().to_string()))
        .collect();
    if !capabilities.is_empty() {
        model.insert(CAPABILITIES.to_string(), Value::Array(capabilities));
    }
    let tags: Vec<Value> = stack_set
        .tags
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|tag| {
            let (key, value) = (tag.key?, tag.value?);
            Some(Value::Object(Map::from_iter([
                (TAG_KEY.to_string(), Value::from(key)),
                (TAG_VALUE.to_string(), Value::from(value)),
            ])))
        })
        .collect();
    if !tags.is_empty() {
        model.insert(TAGS.to_string(), Value::Array(tags));
    }
    if let Some(deployment) = stack_set.auto_deployment.as_ref() {
        let mut rendered = Map::new();
        if let Some(enabled) = deployment.enabled {
            rendered.insert(AUTO_DEPLOYMENT_ENABLED.to_string(), Value::from(enabled));
        }
        if let Some(retain) = deployment.retain_stacks_on_account_removal {
            rendered.insert(AUTO_DEPLOYMENT_RETAIN.to_string(), Value::from(retain));
        }
        if !rendered.is_empty() {
            model.insert(AUTO_DEPLOYMENT.to_string(), Value::Object(rendered));
        }
    }
    if let Some(active) = stack_set
        .managed_execution
        .as_ref()
        .and_then(|execution| execution.active)
    {
        model.insert(
            MANAGED_EXECUTION.to_string(),
            Value::Object(Map::from_iter([(
                MANAGED_EXECUTION_ACTIVE.to_string(),
                Value::from(active),
            )])),
        );
    }
    Value::Object(model)
}

/// The resource model one row of that service's own LISTING renders as: a summary carries the
/// stack set's identity and what it was created with, which is what a listing of this type
/// reports — the identity of each row ([`crate::state::listed_resource_description`]).
fn summarised(summary: &::aws_sdk_cloudformation::types::StackSetSummary) -> Value {
    let mut model = Map::new();
    for (property, carried) in [
        (IDENTIFIER_PROPERTY, &summary.stack_set_id),
        (STACK_SET_NAME, &summary.stack_set_name),
        (DESCRIPTION, &summary.description),
    ] {
        if let Some(value) = carried {
            model.insert(property.to_string(), Value::from(value.clone()));
        }
    }
    if let Some(permission_model) = summary.permission_model.as_ref() {
        model.insert(
            PERMISSION_MODEL.to_string(),
            Value::from(permission_model.as_str().to_string()),
        );
    }
    Value::Object(model)
}

/// The parameters a stack set reports, as this type's schema carries them: a list of
/// `{ ParameterKey, ParameterValue }` pairs, in the order that service answered them.
fn rendered_parameters(parameters: &[::aws_sdk_cloudformation::types::Parameter]) -> Vec<Value> {
    parameters
        .iter()
        .filter_map(|parameter| {
            let key = parameter.parameter_key.clone()?;
            let value = parameter.parameter_value.clone()?;
            Some(Value::Object(Map::from_iter([
                (PARAMETER_KEY.to_string(), Value::from(key)),
                (PARAMETER_VALUE.to_string(), Value::from(value)),
            ])))
        })
        .collect()
}

/// One group of stack instances a model names: the accounts and Regions one instance operation
/// covers, and the parameter values it overrides.
#[derive(Debug, Default)]
struct DesiredInstances {
    accounts: Vec<String>,
    accounts_url: Option<String>,
    organizational_unit_ids: Vec<String>,
    account_filter_type: Option<String>,
    regions: Vec<String>,
    parameter_overrides: Vec<(String, String)>,
}

/// What a resource model asks a stack set to be: the members CloudFormation's own create and
/// update take, each read off the model's properties.
#[derive(Debug, Default)]
struct DesiredStackSet {
    stack_set_name: Option<String>,
    description: Option<String>,
    template_body: Option<String>,
    template_url: Option<String>,
    permission_model: Option<String>,
    administration_role_arn: Option<String>,
    execution_role_name: Option<String>,
    call_as: Option<String>,
    auto_deployment: Option<(Option<bool>, Option<bool>)>,
    managed_execution: Option<bool>,
    parameters: Vec<(String, String)>,
    capabilities: Vec<String>,
    tags: Vec<(String, String)>,
    instances: Vec<DesiredInstances>,
    preferences: Option<Value>,
}

impl DesiredStackSet {
    /// Read `properties` as the model of a stack set — or state why CloudFormation would not
    /// take it.
    ///
    /// `held` is the model the stack set ALREADY reports, for a model applied to one that
    /// exists, and `None` for one that describes a stack set to create. The type's read-only
    /// properties are the owning service's to compute: a model may carry one — a read reports
    /// it, so a model a client round-trips carries it — but only with the value the stack set
    /// already holds, and a create, where there is none to hold one, may carry none at all.
    fn read(properties: &Value, held: Option<&Value>) -> Result<Self, Refusal> {
        let Some(model) = properties.as_object() else {
            return Err(Refusal::invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut desired = Self::default();
        let computed = read_only_properties();
        for (property, value) in model {
            if computed.contains(property) {
                if held.and_then(|held| held.get(property)) != Some(value) {
                    return Err(Refusal::invalid(format!(
                        "{property} is a read-only property of {TYPE_NAME}"
                    )));
                }
                continue;
            }
            match property.as_str() {
                STACK_SET_NAME => desired.stack_set_name = Some(text(property, value)?),
                DESCRIPTION => desired.description = Some(text(property, value)?),
                TEMPLATE_BODY => desired.template_body = Some(text(property, value)?),
                TEMPLATE_URL => desired.template_url = Some(text(property, value)?),
                PERMISSION_MODEL => desired.permission_model = Some(text(property, value)?),
                ADMINISTRATION_ROLE_ARN => {
                    desired.administration_role_arn = Some(text(property, value)?);
                }
                EXECUTION_ROLE_NAME => desired.execution_role_name = Some(text(property, value)?),
                CALL_AS => desired.call_as = Some(text(property, value)?),
                AUTO_DEPLOYMENT => {
                    desired.auto_deployment = Some((
                        member_flag(property, value, AUTO_DEPLOYMENT_ENABLED)?,
                        member_flag(property, value, AUTO_DEPLOYMENT_RETAIN)?,
                    ));
                }
                MANAGED_EXECUTION => {
                    desired.managed_execution =
                        member_flag(property, value, MANAGED_EXECUTION_ACTIVE)?;
                }
                PARAMETERS => desired.parameters = parameter_list(property, value)?,
                CAPABILITIES => desired.capabilities = text_list(property, value)?,
                TAGS => desired.tags = tag_entries(value)?,
                STACK_INSTANCES_GROUP => desired.instances = instance_groups(property, value)?,
                OPERATION_PREFERENCES => desired.preferences = Some(value.clone()),
                other => {
                    return Err(Refusal::invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )));
                }
            }
        }
        Ok(desired)
    }

    /// The parameters this model states, as CloudFormation's own calls take them.
    fn parameters(&self) -> Vec<::aws_sdk_cloudformation::types::Parameter> {
        self.parameters
            .iter()
            .map(|(key, value)| {
                ::aws_sdk_cloudformation::types::Parameter::builder()
                    .parameter_key(key)
                    .parameter_value(value)
                    .build()
            })
            .collect()
    }

    /// The automatic deployment this model states, where it states one.
    fn auto_deployment(&self) -> Option<::aws_sdk_cloudformation::types::AutoDeployment> {
        let (enabled, retain) = self.auto_deployment?;
        Some(
            ::aws_sdk_cloudformation::types::AutoDeployment::builder()
                .set_enabled(enabled)
                .set_retain_stacks_on_account_removal(retain)
                .build(),
        )
    }

    /// The managed execution this model states, where it states one.
    fn managed_execution(&self) -> Option<::aws_sdk_cloudformation::types::ManagedExecution> {
        Some(
            ::aws_sdk_cloudformation::types::ManagedExecution::builder()
                .set_active(Some(self.managed_execution?))
                .build(),
        )
    }

    /// The account this model's calls are made as, where it states one.
    fn call_as(&self) -> Option<::aws_sdk_cloudformation::types::CallAs> {
        self.call_as
            .as_deref()
            .map(::aws_sdk_cloudformation::types::CallAs::from)
    }

    /// How this model asks an instance operation to be paced, where it states preferences.
    fn operation_preferences(
        &self,
    ) -> Option<::aws_sdk_cloudformation::types::StackSetOperationPreferences> {
        let stated = self.preferences.as_ref()?;
        let number = |member: &str| stated.get(member).and_then(Value::as_i64);
        let text_of = |member: &str| {
            stated
                .get(member)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let order: Vec<String> = stated
            .get(REGION_ORDER)
            .and_then(Value::as_array)
            .map(|regions| {
                regions
                    .iter()
                    .filter_map(|region| region.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let mut preferences = ::aws_sdk_cloudformation::types::StackSetOperationPreferences::builder()
            .set_failure_tolerance_count(
                number(FAILURE_TOLERANCE_COUNT).and_then(|count| i32::try_from(count).ok()),
            )
            .set_failure_tolerance_percentage(
                number(FAILURE_TOLERANCE_PERCENTAGE).and_then(|count| i32::try_from(count).ok()),
            )
            .set_max_concurrent_count(
                number(MAX_CONCURRENT_COUNT).and_then(|count| i32::try_from(count).ok()),
            )
            .set_max_concurrent_percentage(
                number(MAX_CONCURRENT_PERCENTAGE).and_then(|count| i32::try_from(count).ok()),
            )
            .set_region_concurrency_type(
                text_of(REGION_CONCURRENCY_TYPE)
                    .as_deref()
                    .map(::aws_sdk_cloudformation::types::RegionConcurrencyType::from),
            )
            .set_concurrency_mode(
                text_of(CONCURRENCY_MODE)
                    .as_deref()
                    .map(::aws_sdk_cloudformation::types::ConcurrencyMode::from),
            );
        for region in order {
            preferences = preferences.region_order(region);
        }
        Some(preferences.build())
    }

    /// Put the list-valued members of this model on a create: the parameters, the capabilities
    /// and the tags, each as CloudFormation's own create takes them.
    fn submitted(
        &self,
        request: ::aws_sdk_cloudformation::operation::create_stack_set::builders::CreateStackSetFluentBuilder,
    ) -> ::aws_sdk_cloudformation::operation::create_stack_set::builders::CreateStackSetFluentBuilder
    {
        let mut request = request;
        for parameter in self.parameters() {
            request = request.parameters(parameter);
        }
        for capability in &self.capabilities {
            request = request.capabilities(::aws_sdk_cloudformation::types::Capability::from(
                capability.as_str(),
            ));
        }
        for (key, value) in &self.tags {
            request = request.tags(
                ::aws_sdk_cloudformation::types::Tag::builder()
                    .key(key)
                    .value(value)
                    .build(),
            );
        }
        request
    }

    /// Deploy the stack instances this model names, from the stack set `stack_set_name`: one
    /// `cloudformation:CreateStackInstances` per group, so the stacks that service deploys for
    /// them exist before the create reports a resource.
    async fn deploy_instances(
        &self,
        client: &::aws_sdk_cloudformation::Client,
        stack_set_name: &str,
    ) -> Result<(), Refusal> {
        for group in &self.instances {
            let mut request = client
                .create_stack_instances()
                .stack_set_name(stack_set_name)
                .set_operation_preferences(self.operation_preferences())
                .set_call_as(self.call_as());
            for region in &group.regions {
                request = request.regions(region);
            }
            for (key, value) in &group.parameter_overrides {
                request = request.parameter_overrides(
                    ::aws_sdk_cloudformation::types::Parameter::builder()
                        .parameter_key(key)
                        .parameter_value(value)
                        .build(),
                );
            }
            // "You can specify Accounts or DeploymentTargets, but not both": the accounts of a
            // self-managed deployment are named directly, and the organizational units of a
            // service-managed one are the deployment targets.
            if group.organizational_unit_ids.is_empty()
                && group.accounts_url.is_none()
                && group.account_filter_type.is_none()
            {
                for account in &group.accounts {
                    request = request.accounts(account);
                }
            } else {
                let mut targets = ::aws_sdk_cloudformation::types::DeploymentTargets::builder()
                    .set_accounts_url(group.accounts_url.clone())
                    .set_account_filter_type(
                        group
                            .account_filter_type
                            .as_deref()
                            .map(::aws_sdk_cloudformation::types::AccountFilterType::from),
                    );
                for account in &group.accounts {
                    targets = targets.accounts(account);
                }
                for unit in &group.organizational_unit_ids {
                    targets = targets.organizational_unit_ids(unit);
                }
                request = request.deployment_targets(targets.build());
            }
            request.send().await.map_err(refusal_of)?;
        }
        Ok(())
    }
}

/// The flag `member` of the object `value` carries, or why that object is not what `property`
/// takes.
fn member_flag(property: &str, value: &Value, member: &str) -> Result<Option<bool>, Refusal> {
    let Some(members) = value.as_object() else {
        return Err(Refusal::invalid(format!("{property} must be an object")));
    };
    members
        .get(member)
        .map(|carried| flag(member, carried))
        .transpose()
}

/// The parameters `value` carries, or why it is not the list `property` takes.
///
/// This type's schema carries a stack set's parameters as a LIST of `{ ParameterKey,
/// ParameterValue }` pairs, which is the same pair CloudFormation's own calls take.
fn parameter_list(property: &str, value: &Value) -> Result<Vec<(String, String)>, Refusal> {
    let Some(entries) = value.as_array() else {
        return Err(Refusal::invalid(format!(
            "{property} must be a list of {{ {PARAMETER_KEY}, {PARAMETER_VALUE} }} pairs"
        )));
    };
    let mut parameters = Vec::with_capacity(entries.len());
    for entry in entries {
        let key = entry.get(PARAMETER_KEY).and_then(Value::as_str);
        let carried = entry.get(PARAMETER_VALUE).and_then(Value::as_str);
        let (Some(key), Some(carried)) = (key, carried) else {
            return Err(Refusal::invalid(format!(
                "every {property} entry must carry {PARAMETER_KEY} and {PARAMETER_VALUE}"
            )));
        };
        parameters.push((key.to_string(), carried.to_string()));
    }
    Ok(parameters)
}

/// The stack instance groups `value` carries, or why it is not the list `property` takes.
fn instance_groups(property: &str, value: &Value) -> Result<Vec<DesiredInstances>, Refusal> {
    let Some(entries) = value.as_array() else {
        return Err(Refusal::invalid(format!("{property} must be a list")));
    };
    let mut groups = Vec::with_capacity(entries.len());
    for entry in entries {
        let mut group = DesiredInstances {
            regions: match entry.get(REGIONS) {
                Some(regions) => text_list(REGIONS, regions)?,
                None => {
                    return Err(Refusal::invalid(format!(
                        "every {property} entry must carry {REGIONS}"
                    )));
                }
            },
            ..DesiredInstances::default()
        };
        if let Some(overrides) = entry.get(PARAMETER_OVERRIDES) {
            group.parameter_overrides = parameter_list(PARAMETER_OVERRIDES, overrides)?;
        }
        let Some(targets) = entry.get(DEPLOYMENT_TARGETS) else {
            return Err(Refusal::invalid(format!(
                "every {property} entry must carry {DEPLOYMENT_TARGETS}"
            )));
        };
        if let Some(accounts) = targets.get(DEPLOYMENT_TARGET_ACCOUNTS) {
            group.accounts = text_list(DEPLOYMENT_TARGET_ACCOUNTS, accounts)?;
        }
        if let Some(units) = targets.get(DEPLOYMENT_TARGET_ORGANIZATIONAL_UNITS) {
            group.organizational_unit_ids =
                text_list(DEPLOYMENT_TARGET_ORGANIZATIONAL_UNITS, units)?;
        }
        if let Some(url) = targets.get(DEPLOYMENT_TARGET_ACCOUNTS_URL) {
            group.accounts_url = Some(text(DEPLOYMENT_TARGET_ACCOUNTS_URL, url)?);
        }
        if let Some(filter) = targets.get(DEPLOYMENT_TARGET_FILTER) {
            group.account_filter_type = Some(text(DEPLOYMENT_TARGET_FILTER, filter)?);
        }
        groups.push(group);
    }
    Ok(groups)
}

/// A call CloudFormation refused, as the refusal this service reports: the error code that
/// service NAMED decides which handler verdict the resource operation request fails with, and
/// the message it worded is the diagnostic, passed on rather than re-worded.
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
    let (code, detail) = answered_error(error);
    refusal_for(&code, detail)
}

/// The same reading, for a caller that already took the code and the message apart.
fn refusal_for(code: &str, detail: String) -> Refusal {
    match code {
        // "The specified name is already in use": the resource is already there, which is the
        // create handler's own already-exists verdict.
        "NameAlreadyExistsException" => Refusal::already_exists(detail),
        // "The quota for the resource has already been reached."
        "LimitExceededException" => Refusal::at_capacity(detail),
        // CloudFormation's own answer to a request it will not take at all, which for this type
        // is a fault in the resource model the request carried.
        "ValidationError" | "ValidationException" | "InvalidOperationException" => {
            Refusal::invalid(detail)
        }
        // The stack set the call named is not there, in that service's own words.
        STACK_SET_NOT_FOUND => Refusal::missing(detail),
        _ => Refusal::rejected(detail),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The type's read-only properties are the ones no desired state may ask for, and the
    /// primary identifier is one of them: a create that names any of them describes a stack set
    /// CloudFormation would not create.
    #[test]
    fn a_create_may_not_name_a_read_only_property() {
        let computed = read_only_properties();
        assert!(
            computed.contains(&IDENTIFIER_PROPERTY.to_string()),
            "expected the type's primary identifier to be one the owning service computes, got \
             {computed:?}"
        );
        for property in &computed {
            let model = ::serde_json::json!({ STACK_SET_NAME: "a-stack-set", property: "asked" });
            let refusal = DesiredStackSet::read(&model, None).err();
            assert_eq!(
                refusal,
                Some(Refusal::invalid(format!(
                    "{property} is a read-only property of {TYPE_NAME}"
                ))),
                "property {property:?}: expected a create naming it to be refused, got {refusal:?}"
            );
        }
    }

    /// RULE: a model is read as the members CloudFormation's own calls take — each property in
    /// the form this type's schema declares it — and a model a client round-trips, which
    /// carries the read-only values the read reported, asks for the writable members it
    /// carries.
    #[test]
    fn a_model_is_read_as_the_members_the_owning_calls_take() {
        let held = ::serde_json::json!({
            "StackSetId": "a-stack-set:11111111-2222-4333-8444-555555555555",
            "StackSetName": "a-stack-set",
            "PermissionModel": "SELF_MANAGED",
            "TemplateBody": "{\"Resources\":{}}",
            "Parameters": [{ "ParameterKey": "Size", "ParameterValue": "small" }],
        });
        let mut desired = held.clone();
        desired["Parameters"][0]["ParameterValue"] = ::serde_json::json!("large");
        desired["Tags"] = ::serde_json::json!([{ "Key": "owner", "Value": "platform" }]);
        desired["AutoDeployment"] = ::serde_json::json!({ "Enabled": true });
        desired["ManagedExecution"] = ::serde_json::json!({ "Active": true });
        let read = DesiredStackSet::read(&desired, Some(&held))
            .expect("a model carrying the values the read reported");
        assert_eq!(
            read.parameters,
            vec![("Size".to_string(), "large".to_string())],
            "expected the patched parameter to be what the update asks for, got {read:?}"
        );
        assert_eq!(
            read.stack_set_name.as_deref(),
            Some("a-stack-set"),
            "expected the stack set's own name to travel with the update, got {read:?}"
        );
        assert_eq!(
            read.permission_model.as_deref(),
            Some("SELF_MANAGED"),
            "expected the permission model the stack set was created under, got {read:?}"
        );
        assert_eq!(
            read.tags,
            vec![("owner".to_string(), "platform".to_string())],
            "expected the tag set the model carries, got {read:?}"
        );
        assert_eq!(
            read.auto_deployment,
            Some((Some(true), None)),
            "expected only the members the model states, got {read:?}"
        );
        assert_eq!(
            read.managed_execution,
            Some(true),
            "expected the managed execution the model states, got {read:?}"
        );
    }

    /// RULE: a property the type's schema does not declare is one no model of it may carry, and
    /// a value of another JSON type than the schema declares is refused in the words of the
    /// property that carried it.
    #[test]
    fn a_model_that_is_no_model_of_the_type_is_refused() {
        // The rows differ along what is wrong with the model: an undeclared property, a
        // scalar where an object is declared, a parameter entry missing a member, and a group
        // of stack instances naming no Regions.
        let rows: &[(&str, Value, String)] = &[
            (
                "a property the type does not declare",
                ::serde_json::json!({ STACK_SET_NAME: "s", "NotAProperty": "x" }),
                format!("NotAProperty is not a property of {TYPE_NAME}"),
            ),
            (
                "a scalar where the schema declares an object",
                ::serde_json::json!({ STACK_SET_NAME: "s", AUTO_DEPLOYMENT: "yes" }),
                format!("{AUTO_DEPLOYMENT} must be an object"),
            ),
            (
                "a parameter entry carrying no value",
                ::serde_json::json!({ STACK_SET_NAME: "s", PARAMETERS: [{ "ParameterKey": "k" }] }),
                format!(
                    "every {PARAMETERS} entry must carry {PARAMETER_KEY} and {PARAMETER_VALUE}"
                ),
            ),
            (
                "a group of stack instances naming no Regions",
                ::serde_json::json!({
                    STACK_SET_NAME: "s",
                    STACK_INSTANCES_GROUP: [{ DEPLOYMENT_TARGETS: { "Accounts": ["000000000000"] } }],
                }),
                format!("every {STACK_INSTANCES_GROUP} entry must carry {REGIONS}"),
            ),
        ];
        for (case, model, expected) in rows {
            let refusal = DesiredStackSet::read(model, None).err();
            assert_eq!(
                refusal,
                Some(Refusal::invalid(expected.clone())),
                "case {case:?}: expected the refusal {expected:?}, got {refusal:?}"
            );
        }
    }
}
