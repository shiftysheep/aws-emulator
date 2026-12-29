// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue INTEGRATION RESOURCE PROPERTY arm: the processing properties an
//! `AWS::Glue::IntegrationResourceProperty` declares for one zero-ETL integration resource. One
//! file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! The properties are no entity of AWS Glue's own: a resource carries at most ONE set, which
//! `CreateIntegrationResourceProperty` stores, `UpdateIntegrationResourceProperty` replaces,
//! `GetIntegrationResourceProperty` reports and `DeleteIntegrationResourceProperty` removes,
//! each addressed by the `ResourceArn` and nothing else — so that service mints no identifier
//! for one and the type declares no name. What identifies the resource is therefore the
//! integration resource the properties are ON, which is what its `Ref` returns, and re-pointing
//! it at another resource asks for a DIFFERENT record.
//!
//! A stack that declares the properties and stores nothing leaves an integration whose source
//! and target processing is not configured at all, so they are stored here through that
//! service's own call — which resolves the resource the declaration names exactly as it does for
//! a client's own call: an ARN that service holds no integration resource for is its refusal,
//! which fails the resource and rolls the stack back.
//!
//! The type's three properties ARE that call's own members, named identically on both sides, so
//! the resolved property document IS the request.

use super::*;

/// `AWS::Glue::IntegrationResourceProperty`: "Ref returns the ARN of the resource the properties
/// are on" — the one value every call about one takes.
pub(in crate::state) const GLUE_INTEGRATION_RESOURCE_PROPERTY: &str =
    "AWS::Glue::IntegrationResourceProperty";

/// The property that IS this resource's identity: the integration resource the properties are
/// on, which every call about them takes as its own `ResourceArn`.
pub(in crate::state) const GLUE_RESOURCE_ARN_PROPERTY: &str = "ResourceArn";

/// The two members the properties themselves are carried in, on both sides.
const GLUE_PROCESSING_PROPERTIES_MEMBERS: &[&str] = &[
    "SourceProcessingProperties",
    "TargetProcessingProperties",
];

/// Store the processing properties an `AWS::Glue::IntegrationResourceProperty` declares, so a
/// client that deployed the stack and then calls `glue GetIntegrationResourceProperty` for the
/// ARN the stack publishes reads them back rather than nothing.
///
/// The type publishes no `Tags` property, so nothing is propagated to one: the record is no
/// resource AWS Glue holds tags on.
pub(super) async fn create_glue_integration_resource_property(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = integration_resource_property_request(
        &resource.properties,
        &resource.physical_resource_id,
    );
    call_glue(
        ctx,
        region,
        "CreateIntegrationResourceProperty",
        &Value::Object(request),
    )
    .await?;
    // The call answers the ARN it stored the properties for, which is this resource's physical
    // id, and the type publishes no `Fn::GetAtt` attribute of its own.
    Ok(Created::default())
}

/// Apply a changed declaration to the properties the stack stored.
///
/// `UpdateIntegrationResourceProperty` takes the same two processing properties against the same
/// `ResourceArn`, so the declaration this deployment states IS that call's request. The ARN is
/// the record's IDENTITY, so a declaration re-pointing it replaces the resource instead of
/// reaching this arm.
pub(super) async fn update_glue_integration_resource_property(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let request =
        integration_resource_property_request(declared, &resource.physical_resource_id);
    call_glue(
        ctx,
        region,
        "UpdateIntegrationResourceProperty",
        &Value::Object(request),
    )
    .await?;
    Ok(Created::default())
}

/// Remove the properties a stack stored, addressed by the ARN that is this resource's physical
/// id.
///
/// A record AWS Glue no longer holds (`EntityNotFoundException`, judged on the CODE and never on
/// a message that carries the request's own ARN) is already in the state the delete asks for.
pub(super) async fn delete_glue_integration_resource_property(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({ GLUE_RESOURCE_ARN_PROPERTY: physical_resource_id });
    match call_glue(
        ctx,
        region,
        "DeleteIntegrationResourceProperty",
        &request,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The processing properties as AWS Glue reports them, for drift detection: the two its own read
/// answers, reported under the properties the type declares them as, beside the resource they
/// are on. The shapes are the same on both sides, so a declared member is compared against the
/// one AWS Glue holds.
pub(super) async fn describe_glue_integration_resource_property(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ GLUE_RESOURCE_ARN_PROPERTY: physical_resource_id });
    let answer = match call_glue(ctx, region, "GetIntegrationResourceProperty", &request).await {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let mut actual = Map::new();
    actual.insert(
        GLUE_RESOURCE_ARN_PROPERTY.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    for member in GLUE_PROCESSING_PROPERTIES_MEMBERS {
        if let Some(reported) = answer.get(*member) {
            actual.insert((*member).to_string(), reported.clone());
        }
    }
    Ok(Some(Value::Object(actual)))
}

/// One request of the create or the update: the resource the properties are on — this
/// resource's physical id — and the two processing properties the declaration states.
fn integration_resource_property_request(
    declared: &Value,
    physical_resource_id: &str,
) -> Map<String, Value> {
    let mut request = Map::new();
    request.insert(
        GLUE_RESOURCE_ARN_PROPERTY.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    for member in GLUE_PROCESSING_PROPERTIES_MEMBERS {
        if let Some(value) = declared.get(*member) {
            request.insert((*member).to_string(), value.clone());
        }
    }
    request
}
