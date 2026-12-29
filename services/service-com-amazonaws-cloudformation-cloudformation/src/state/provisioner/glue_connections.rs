// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue CONNECTION arms: the connection an `AWS::Glue::Connection` declares and the
//! connection TYPE an `AWS::Glue::ConnectionType` registers, created in the service that OWNS
//! them. One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! A connection is what a crawler, a job or a session reaches a data store through, so a stack
//! that declares one and creates nothing leaves a deployment whose data access does not exist:
//! `GetConnection` answers `EntityNotFoundException` and `GetConnections` reports an empty list
//! for a resource the stack reported as created. Both types are created here through that
//! service's own calls, so everything a declaration states is resolved by AWS Glue exactly as
//! it is for a client's own call — a connection type the service does not support, a name
//! already taken and a definition it will not accept are its refusals, which fail the resource
//! and roll the stack back rather than publishing a connection nothing holds.
//!
//! `AWS::Glue::Connection`'s two properties ARE `CreateConnection`'s own members — `CatalogId`
//! and the whole `ConnectionInput` structure, named identically on both sides — so the
//! resolved property document IS the request, with the one member CloudFormation decides set
//! inside that input on the way out: "Ref returns the connection name", which is this
//! resource's physical id and what every AWS Glue operation on a connection addresses it by.
//!
//! `AWS::Glue::ConnectionType`'s properties are `RegisterConnectionType`'s own members the same
//! way (`ConnectionType`, `IntegrationType`, `Description`, `ConnectionProperties`,
//! `ConnectorAuthenticationConfiguration`, `RestConfiguration` and `Tags`), the registered
//! type's own NAME being the `ConnectionType` member — which is this resource's physical id and
//! what `DescribeConnectionType` and `DeleteConnectionType` address a registration by. That
//! service publishes no call that changes a registration that exists, so there is no update arm
//! and a changed declaration is reported as not applied, which is what a type with no update arm
//! is documented to do ([`super`]).

use super::*;

/// `AWS::Glue::Connection`: "Ref returns the connection name" — the `Name` the declaration
/// states inside the `ConnectionInput` the owning API takes the definition in
/// ([`crate::state::template::declared_name_paths`]), which is what `CreateConnection` creates
/// the connection under and what `GetConnection`, `UpdateConnection` and `DeleteConnection`
/// each address it by.
pub(in crate::state) const GLUE_CONNECTION: &str = "AWS::Glue::Connection";

/// `AWS::Glue::ConnectionType`: "Ref returns the Amazon Resource Name (ARN) of the connection
/// type" — what `RegisterConnectionType` answers for the registration it made. The
/// `ConnectionType` the declaration states is the name that registration is HELD under, which
/// `DescribeConnectionType` and `DeleteConnectionType` each address it by, and which the
/// resource's own declaration carries.
pub(in crate::state) const GLUE_CONNECTION_TYPE: &str = "AWS::Glue::ConnectionType";

/// The property an `AWS::Glue::Connection` states the connection's definition in, which is the
/// `ConnectionInput` member `CreateConnection` and `UpdateConnection` take it as.
pub(in crate::state) const GLUE_CONNECTION_INPUT_PROPERTY: &str = "ConnectionInput";

/// The nested member path a connection's NAME is stated at: inside that input structure, as
/// the `Name` the owning API takes it as.
pub(in crate::state) const GLUE_CONNECTION_NAME_PATH: &[&str] =
    &[GLUE_CONNECTION_INPUT_PROPERTY, GLUE_INPUT_NAME_MEMBER];

/// That one path, as the list of alternatives the naming rules read a nested name from.
pub(in crate::state) const GLUE_CONNECTION_NAME_PATHS: &[&[&str]] = &[GLUE_CONNECTION_NAME_PATH];

/// The member `DeleteConnection` addresses a connection by, which is the one call about one
/// that does not spell it `Name`.
const GLUE_CONNECTION_NAME_MEMBER: &str = "ConnectionName";

/// The member of `GetConnection`'s answer that carries the connection itself, whose members
/// are spelled exactly as `ConnectionInput`'s are.
const REPORTED_CONNECTION: &str = "Connection";

/// The property an `AWS::Glue::ConnectionType` states the registered type's own NAME in, which
/// `RegisterConnectionType`, `DescribeConnectionType` and `DeleteConnectionType` each take as
/// their own `ConnectionType`.
pub(in crate::state) const GLUE_CONNECTION_TYPE_PROPERTY: &str = "ConnectionType";

/// The property a connection type's registration states its description in, which
/// `DescribeConnectionType` reports back under the same name — the one member of the
/// registration that read answers in the shape the declaration states it in.
const GLUE_CONNECTION_TYPE_DESCRIPTION: &str = "Description";

/// The `RegisterConnectionType` member that is the tag MAP a registration carries, which is no
/// part of what a read of the registration reports.
const GLUE_CONNECTION_TYPE_TAGS_PROPERTY: &str = "Tags";

/// Create the connection an `AWS::Glue::Connection` declares, so a client that deployed the
/// stack and then calls `glue GetConnection` (or runs a crawler or job over it) with the name
/// the stack publishes reads the connection back rather than an `EntityNotFoundException`.
///
/// The type publishes no `Tags` property, so nothing is propagated to a connection: AWS Glue
/// holds tags on the catalog entities its own tagging calls name.
pub(super) async fn create_glue_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let mut request = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    named_glue_input(
        &mut request,
        GLUE_CONNECTION_INPUT_PROPERTY,
        &resource.physical_resource_id,
    );
    call_glue(ctx, region, "CreateConnection", &Value::Object(request)).await?;
    // `CreateConnection` answers the status it accepted the create in and no identifier, and
    // the type publishes no `Fn::GetAtt` attribute: the identity in force is the name the
    // stack already computed.
    Ok(Created::default())
}

/// Apply a changed `AWS::Glue::Connection` declaration to the connection the stack created.
///
/// `UpdateConnection` "updates a connection definition in the Data Catalog" and takes the same
/// `ConnectionInput` the create did, against the `Name` the connection is held under — so the
/// declaration this deployment states IS that input, and the connection keeps its identity. A
/// declaration stating a different name computes a different physical id, which is a different
/// resource ([`super::provisioning::is_same_resource`]), so this arm is only ever reached where
/// the declared name is unchanged.
pub(super) async fn update_glue_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let mut properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    named_glue_input(
        &mut properties,
        GLUE_CONNECTION_INPUT_PROPERTY,
        &resource.physical_resource_id,
    );
    let mut request = glue_catalog_scope(declared);
    request.insert(
        GLUE_INPUT_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    request.insert(
        GLUE_CONNECTION_INPUT_PROPERTY.to_string(),
        properties
            .remove(GLUE_CONNECTION_INPUT_PROPERTY)
            .unwrap_or_else(|| Value::Object(Map::new())),
    );
    call_glue(ctx, region, "UpdateConnection", &Value::Object(request)).await?;
    Ok(Created::default())
}

/// Delete the connection a stack created, addressed by its NAME in the catalog its declaration
/// names — this resource's physical id, which that one call takes as `ConnectionName`.
///
/// A connection AWS Glue no longer holds (`EntityNotFoundException`, judged on the CODE and
/// never on a message that carries the request's own name) is already in the state the delete
/// asks for.
pub(super) async fn delete_glue_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let mut request = glue_catalog_scope(&resource.properties);
    request.insert(
        GLUE_CONNECTION_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    match call_glue(ctx, region, "DeleteConnection", &Value::Object(request)).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The connection as AWS Glue reports it, for drift detection: its own read's `Connection`
/// document, reported under the property the type declares that definition in. The
/// `Connection` shape's members are spelled exactly as `ConnectionInput`'s are, so a declared
/// member is compared against the one AWS Glue holds; that shape carries no catalog of its
/// own, so the `CatalogId` the declaration states is not reported — a property the actual
/// document does not carry is not evidence of anything ([`super::drift`]).
pub(super) async fn describe_glue_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let mut request = glue_catalog_scope(&resource.properties);
    request.insert(
        GLUE_INPUT_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    match call_glue(ctx, region, "GetConnection", &Value::Object(request)).await {
        Ok(answer) => Ok(Some(serde_json::json!({
            GLUE_CONNECTION_INPUT_PROPERTY: reported_member(&answer, REPORTED_CONNECTION),
        }))),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The member of `RegisterConnectionType`'s answer that carries the ARN AWS Glue minted for the
/// registration, and the attribute the type publishes it as.
const REPORTED_CONNECTION_TYPE_ARN: &str = "ConnectionTypeArn";
const CONNECTION_TYPE_ARN_ATTRIBUTE: &str = "Arn";

/// Register the connection type an `AWS::Glue::ConnectionType` declares, so a client that
/// deployed the stack and then calls `glue DescribeConnectionType` — or creates a connection OF
/// that type — finds the registration rather than nothing.
///
/// The declared document IS `RegisterConnectionType`'s request, with the tag MAP that call takes
/// merged from the declaration's own tags and the stack's. The ARN AWS Glue answers REPLACES the
/// name the naming rules computed as the resource's identity, because it is what the type's
/// `Ref` returns.
pub(super) async fn register_glue_connection_type(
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
        GLUE_CONNECTION_TYPE_PROPERTY.to_string(),
        Value::String(declared_connection_type(resource)),
    );
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if tags.is_empty() {
        request.remove(GLUE_CONNECTION_TYPE_TAGS_PROPERTY);
    } else {
        request.insert(
            GLUE_CONNECTION_TYPE_TAGS_PROPERTY.to_string(),
            Value::Object(tags),
        );
    }
    let answer = call_glue(
        ctx,
        region,
        "RegisterConnectionType",
        &Value::Object(request),
    )
    .await?;
    let Some(arn) = reported_text(&answer, REPORTED_CONNECTION_TYPE_ARN) else {
        // The call answered 2xx without the ARN its output models. Nothing addresses the
        // registration by an identity nothing assigned, so this is reported as a failure rather
        // than recorded as a resource with a physical id this module invented.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("RegisterConnectionType answered no {REPORTED_CONNECTION_TYPE_ARN}"),
        });
    };
    let mut attributes = BTreeMap::new();
    attributes.insert(CONNECTION_TYPE_ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Remove the connection type registration a stack made, addressed by the registered type's own
/// NAME — which its declaration carries, the resource's physical id being the ARN AWS Glue
/// minted.
///
/// A registration AWS Glue no longer holds (`EntityNotFoundException`) is already in the state
/// the delete asks for.
pub(super) async fn delete_glue_connection_type(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        GLUE_CONNECTION_TYPE_PROPERTY: declared_connection_type(resource),
    });
    match call_glue(ctx, region, "DeleteConnectionType", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The connection type registration as AWS Glue reports it, for drift detection: the registered
/// name and its description, which are the two members `DescribeConnectionType` answers in the
/// shape the declaration states them in. A type it no longer holds a registration for
/// (`EntityNotFoundException`) was deleted.
///
/// Only those two are reported, because a property the actual document does not carry is not
/// evidence of anything ([`super::drift`]): that read answers the registration's connection
/// properties, authentication and REST configuration as the SHAPES a describe publishes them as
/// (`PropertiesMap`, `AuthConfiguration`) rather than as the configuration shapes the
/// registration took, so comparing them against the declaration would need a mapping this
/// module would have to invent — the position an `AWS::Glue::TableOptimizer`'s configuration is
/// in ([`super::glue_table_optimizers`]).
pub(super) async fn describe_glue_connection_type(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({
        GLUE_CONNECTION_TYPE_PROPERTY: declared_connection_type(resource),
    });
    let answer = match call_glue(ctx, region, "DescribeConnectionType", &request).await {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let mut actual = Map::new();
    for member in [
        GLUE_CONNECTION_TYPE_PROPERTY,
        GLUE_CONNECTION_TYPE_DESCRIPTION,
    ] {
        if let Some(reported) = answer.get(member) {
            actual.insert(member.to_string(), reported.clone());
        }
    }
    Ok(Some(Value::Object(actual)))
}

/// The NAME the registration is held under: the `ConnectionType` the declaration states, and
/// otherwise the identity the naming rules computed for the resource — which is that same name
/// wherever the declaration carries one ([`crate::state::template::declared_name_property`]), so
/// the fallback only ever serves a declaration that states none, whose omission of the required
/// member is AWS Glue's own to judge.
fn declared_connection_type(resource: &StoredResource) -> String {
    declared_text(&resource.properties, GLUE_CONNECTION_TYPE_PROPERTY)
        .unwrap_or_else(|| resource.physical_resource_id.clone())
}
