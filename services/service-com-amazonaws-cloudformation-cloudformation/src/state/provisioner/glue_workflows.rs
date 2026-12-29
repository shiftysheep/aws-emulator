// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue WORKFLOW and SECURITY CONFIGURATION arms: the workflow an `AWS::Glue::Workflow`
//! declares — what the triggers [`super::glue_triggers`] creates belong to — and the encryption
//! settings an `AWS::Glue::SecurityConfiguration` declares for the jobs and crawlers that name
//! it. One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! Both are named resources of AWS Glue's own, addressed by the `Name` their declaration states.
//! A stack that declares one and creates nothing leaves a deployment whose triggers belong to a
//! workflow that does not exist and whose jobs name an encryption configuration nothing holds:
//! `GetWorkflow` and `GetSecurityConfiguration` each answer `EntityNotFoundException` for a
//! resource the stack reported as created. Each is created here through that service's own
//! create, so a name already taken and a configuration it will not accept are its refusals,
//! which fail the resource and roll the stack back.
//!
//! Each type's properties ARE its create's own members, named identically on both sides
//! (`smithy_query(query="operation",operation="CreateWorkflow,CreateSecurityConfiguration")`),
//! with the NAME CloudFormation decided set on the way out. A workflow IS taggable: its `Tags`
//! property is the tag MAP `CreateWorkflow`'s own `Tags` member takes, so it carries the stack's
//! tags beside its own; a security configuration publishes no `Tags` property and that create
//! takes none, so nothing is propagated to one.
//!
//! A security configuration has no UPDATE call at all — that service publishes none — so a
//! changed declaration REPLACES one and nothing is applied in place.

use super::*;

/// `AWS::Glue::Workflow`: "Ref returns the workflow name" — the `Name` the declaration states,
/// which is what `CreateWorkflow` creates the workflow under and what `GetWorkflow`,
/// `UpdateWorkflow` and `DeleteWorkflow` each address it by.
pub(in crate::state) const GLUE_WORKFLOW: &str = "AWS::Glue::Workflow";

/// `AWS::Glue::SecurityConfiguration`: the `Name` the declaration states, which every call about
/// one takes as the request's own `Name`.
pub(in crate::state) const GLUE_SECURITY_CONFIGURATION: &str = "AWS::Glue::SecurityConfiguration";

/// The member every call about either resource takes its name as.
const GLUE_NAME_MEMBER: &str = "Name";

/// The `AWS::Glue::Workflow` property that is no member of `UpdateWorkflow`: a workflow's tags
/// are AWS Glue's own tagging calls rather than part of what an update overwrites.
const GLUE_WORKFLOW_TAGS_PROPERTY: &str = "Tags";

/// The members `UpdateWorkflow` carries a changed workflow in beside its name — the three of one
/// a declaration can ask that service to change.
const GLUE_WORKFLOW_UPDATE_MEMBERS: &[&str] = &[
    "Description",
    "DefaultRunProperties",
    "MaxConcurrentRuns",
];

/// The member of `GetWorkflow`'s answer that carries the workflow itself, whose members are
/// spelled exactly as the type's properties are.
const REPORTED_WORKFLOW: &str = "Workflow";

/// The member of `GetSecurityConfiguration`'s answer that carries the configuration itself.
const REPORTED_SECURITY_CONFIGURATION: &str = "SecurityConfiguration";

/// The one property of a security configuration beside its name, which is the
/// `EncryptionConfiguration` the create takes it as and the read answers it under.
const GLUE_ENCRYPTION_CONFIGURATION_MEMBER: &str = "EncryptionConfiguration";

/// Create the workflow an `AWS::Glue::Workflow` declares, so a client that deployed the stack
/// and then calls `glue GetWorkflow` — or starts a run of it — finds the workflow rather than an
/// `EntityNotFoundException`.
pub(super) async fn create_glue_workflow(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    request.insert(
        GLUE_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if tags.is_empty() {
        request.remove(GLUE_WORKFLOW_TAGS_PROPERTY);
    } else {
        request.insert(
            GLUE_WORKFLOW_TAGS_PROPERTY.to_string(),
            Value::Object(tags),
        );
    }
    call_glue(ctx, region, "CreateWorkflow", &Value::Object(request)).await?;
    Ok(Created::default())
}

/// Apply a changed `AWS::Glue::Workflow` declaration to the workflow the stack created, which
/// `UpdateWorkflow` takes against the `Name` it is held under.
pub(super) async fn update_glue_workflow(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        GLUE_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    for member in GLUE_WORKFLOW_UPDATE_MEMBERS {
        if let Some(value) = declared.get(*member) {
            request.insert((*member).to_string(), value.clone());
        }
    }
    call_glue(ctx, region, "UpdateWorkflow", &Value::Object(request)).await?;
    Ok(Created::default())
}

/// Delete the workflow a stack created, addressed by its NAME — this resource's physical id.
pub(super) async fn delete_glue_workflow(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    glue_delete_by_name(ctx, region, "DeleteWorkflow", physical_resource_id).await
}

/// The workflow as AWS Glue reports it, for drift detection: the `Workflow` document its own read
/// answers with, whose members are spelled exactly as the type's properties are.
pub(super) async fn describe_glue_workflow(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ GLUE_NAME_MEMBER: physical_resource_id });
    match call_glue(ctx, region, "GetWorkflow", &request).await {
        Ok(answer) => Ok(Some(reported_member(&answer, REPORTED_WORKFLOW))),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Create the security configuration an `AWS::Glue::SecurityConfiguration` declares, so a client
/// that deployed the stack and then calls `glue GetSecurityConfiguration` — or runs a job or a
/// crawler naming it — finds the configuration rather than an `EntityNotFoundException`.
pub(super) async fn create_glue_security_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        GLUE_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    if let Some(encryption) = resource
        .properties
        .get(GLUE_ENCRYPTION_CONFIGURATION_MEMBER)
    {
        request.insert(
            GLUE_ENCRYPTION_CONFIGURATION_MEMBER.to_string(),
            encryption.clone(),
        );
    }
    call_glue(
        ctx,
        region,
        "CreateSecurityConfiguration",
        &Value::Object(request),
    )
    .await?;
    Ok(Created::default())
}

/// Delete the security configuration a stack created, addressed by its NAME — this resource's
/// physical id.
pub(super) async fn delete_glue_security_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    glue_delete_by_name(
        ctx,
        region,
        "DeleteSecurityConfiguration",
        physical_resource_id,
    )
    .await
}

/// The security configuration as AWS Glue reports it, for drift detection: the encryption
/// configuration its own read answers, reported under the property the type declares it as.
pub(super) async fn describe_glue_security_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ GLUE_NAME_MEMBER: physical_resource_id });
    let answer = match call_glue(ctx, region, "GetSecurityConfiguration", &request).await {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let configuration = reported_member(&answer, REPORTED_SECURITY_CONFIGURATION);
    let mut actual = Map::new();
    actual.insert(
        GLUE_NAME_MEMBER.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    if let Some(encryption) = configuration.get(GLUE_ENCRYPTION_CONFIGURATION_MEMBER) {
        actual.insert(
            GLUE_ENCRYPTION_CONFIGURATION_MEMBER.to_string(),
            encryption.clone(),
        );
    }
    Ok(Some(Value::Object(actual)))
}

/// One delete addressed by the resource's NAME: a resource AWS Glue no longer holds
/// (`EntityNotFoundException`, judged on the CODE and never on a message that carries the
/// request's own name) is already in the state the delete asks for.
async fn glue_delete_by_name(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({ GLUE_NAME_MEMBER: physical_resource_id });
    match call_glue(ctx, region, operation, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}
