// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue DATA QUALITY and SENSITIVE-DATA arms: the ruleset an
//! `AWS::Glue::DataQualityRuleset` declares, and the custom entity type an
//! `AWS::Glue::CustomEntityType` declares for detecting sensitive data. One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`.
//!
//! Both are named resources of AWS Glue's own, addressed by the `Name` their declaration states:
//! a stack that declares one and creates nothing leaves a deployment whose data-quality
//! evaluation and whose sensitive-data detection have nothing to run — `GetDataQualityRuleset`
//! and `GetCustomEntityType` each answer `EntityNotFoundException` for a resource the stack
//! reported as created. Each is created here through that service's own create, so everything a
//! declaration states is resolved by AWS Glue exactly as it is for a client's own call — a name
//! already taken, a ruleset that service will not parse and a target table the Data Catalog does
//! not hold are its refusals, which fail the resource and roll the stack back.
//!
//! Each type's properties ARE its create's own members, named identically on both sides
//! (`smithy_query(query="operation",operation="CreateDataQualityRuleset,CreateCustomEntityType")`),
//! so the resolved property document IS the request, with the NAME CloudFormation decided set on
//! the way out and the tag MAP each call takes merged from the declaration's own tags and the
//! stack's.
//!
//! A custom entity type has no UPDATE call at all — that service publishes none — so a changed
//! declaration REPLACES one ([`crate::state::template::replacement_properties`] is where a
//! type's create-only properties live), and nothing is applied in place.

use super::*;

/// `AWS::Glue::DataQualityRuleset`: "Ref returns the ruleset name" — the `Name` the declaration
/// states, which is what `CreateDataQualityRuleset` creates the ruleset under and what
/// `GetDataQualityRuleset`, `UpdateDataQualityRuleset` and `DeleteDataQualityRuleset` each
/// address it by.
pub(in crate::state) const GLUE_DATA_QUALITY_RULESET: &str = "AWS::Glue::DataQualityRuleset";

/// `AWS::Glue::CustomEntityType`: the `Name` the declaration states, which every call about one
/// takes as the request's own `Name`.
pub(in crate::state) const GLUE_CUSTOM_ENTITY_TYPE: &str = "AWS::Glue::CustomEntityType";

/// The member every call about either resource takes its name as.
const GLUE_NAME_MEMBER: &str = "Name";

/// The property either type states its tags in, which is the tag MAP each create takes them as
/// and no part of what an update of a ruleset carries.
const GLUE_TAGS_PROPERTY: &str = "Tags";

/// The members `UpdateDataQualityRuleset` carries a changed ruleset in beside its name: the two
/// of a ruleset that are not its identity nor the table it targets.
const GLUE_DATA_QUALITY_UPDATE_MEMBERS: &[&str] = &["Description", "Ruleset"];

/// The members of a custom entity type the type publishes beside its name, which are
/// `CreateCustomEntityType`'s own and the ones `GetCustomEntityType` answers.
const GLUE_CUSTOM_ENTITY_TYPE_MEMBERS: &[&str] = &["RegexString", "ContextWords"];

/// The members of a ruleset `GetDataQualityRuleset` answers that the type also publishes as
/// properties, so a declared member is compared against the one AWS Glue holds.
const GLUE_DATA_QUALITY_REPORTED_MEMBERS: &[&str] = &[
    "Description",
    "Ruleset",
    "TargetTable",
    "DataQualitySecurityConfiguration",
];

/// Create the data-quality ruleset an `AWS::Glue::DataQualityRuleset` declares, so a client that
/// deployed the stack and then calls `glue GetDataQualityRuleset` — or starts an evaluation run
/// over it — finds the ruleset rather than an `EntityNotFoundException`.
pub(super) async fn create_glue_data_quality_ruleset(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let request = named_glue_request(resource, propagated);
    call_glue(
        ctx,
        region,
        "CreateDataQualityRuleset",
        &Value::Object(request),
    )
    .await?;
    // The create answers the name it stored, which is the physical id the stack already
    // computed, and the type publishes no `Fn::GetAtt` attribute.
    Ok(Created::default())
}

/// Apply a changed `AWS::Glue::DataQualityRuleset` declaration to the ruleset the stack created.
///
/// `UpdateDataQualityRuleset` takes the ruleset's description and its rules against the `Name`
/// it is held under — the two members of one a changed declaration can ask that service to
/// change. The table a ruleset targets is no member of that call, so a declaration re-pointing
/// it asks for a DIFFERENT ruleset, which the deployment replaces
/// ([`crate::state::template::replacement_properties`]).
pub(super) async fn update_glue_data_quality_ruleset(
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
    for member in GLUE_DATA_QUALITY_UPDATE_MEMBERS {
        if let Some(value) = declared.get(*member) {
            request.insert((*member).to_string(), value.clone());
        }
    }
    call_glue(
        ctx,
        region,
        "UpdateDataQualityRuleset",
        &Value::Object(request),
    )
    .await?;
    Ok(Created::default())
}

/// Delete the ruleset a stack created, addressed by its NAME — this resource's physical id.
pub(super) async fn delete_glue_data_quality_ruleset(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    deleted_by_name(
        ctx,
        region,
        "DeleteDataQualityRuleset",
        physical_resource_id,
    )
    .await
}

/// The ruleset as AWS Glue reports it, for drift detection: the members of its own read that the
/// type also publishes as properties. A name it no longer holds a ruleset under
/// (`EntityNotFoundException`) was deleted.
pub(super) async fn describe_glue_data_quality_ruleset(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    reported_by_name(
        ctx,
        region,
        "GetDataQualityRuleset",
        physical_resource_id,
        GLUE_DATA_QUALITY_REPORTED_MEMBERS,
    )
    .await
}

/// Create the custom entity type an `AWS::Glue::CustomEntityType` declares, so a client that
/// deployed the stack and then calls `glue GetCustomEntityType` — or runs sensitive-data
/// detection naming it — finds the entity type rather than an `EntityNotFoundException`.
pub(super) async fn create_glue_custom_entity_type(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let request = named_glue_request(resource, propagated);
    call_glue(
        ctx,
        region,
        "CreateCustomEntityType",
        &Value::Object(request),
    )
    .await?;
    Ok(Created::default())
}

/// Delete the custom entity type a stack created, addressed by its NAME — this resource's
/// physical id.
pub(super) async fn delete_glue_custom_entity_type(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    deleted_by_name(ctx, region, "DeleteCustomEntityType", physical_resource_id).await
}

/// The custom entity type as AWS Glue reports it, for drift detection: the pattern it matches
/// and the context words it needs, which are the two members of its own read that the type also
/// publishes as properties.
pub(super) async fn describe_glue_custom_entity_type(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    reported_by_name(
        ctx,
        region,
        "GetCustomEntityType",
        physical_resource_id,
        GLUE_CUSTOM_ENTITY_TYPE_MEMBERS,
    )
    .await
}

/// One create's request: the declared property document, with the NAME CloudFormation decided
/// set on the way out and the tag map that call takes merged from the declaration's own tags and
/// the stack's.
fn named_glue_request(
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Map<String, Value> {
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
        request.remove(GLUE_TAGS_PROPERTY);
    } else {
        request.insert(GLUE_TAGS_PROPERTY.to_string(), Value::Object(tags));
    }
    request
}

/// One delete addressed by the resource's NAME: a resource AWS Glue no longer holds
/// (`EntityNotFoundException`, judged on the CODE and never on a message that carries the
/// request's own name) is already in the state the delete asks for.
async fn deleted_by_name(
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

/// One read addressed by the resource's NAME, reduced to the members the type publishes as its
/// own properties — a property the actual document does not carry is not evidence of anything
/// ([`super::drift`]), and these reads answer created and modified instants and run ids that no
/// declaration states.
async fn reported_by_name(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    physical_resource_id: &str,
    members: &[&str],
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ GLUE_NAME_MEMBER: physical_resource_id });
    let answer = match call_glue(ctx, region, operation, &request).await {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let mut actual = Map::new();
    actual.insert(
        GLUE_NAME_MEMBER.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    for member in members {
        if let Some(reported) = answer.get(*member) {
            actual.insert((*member).to_string(), reported.clone());
        }
    }
    Ok(Some(Value::Object(actual)))
}
