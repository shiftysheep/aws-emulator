// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue SCHEMA REGISTRY arms: the registry an `AWS::Glue::Registry` declares, the
//! schema set an `AWS::Glue::Schema` declares inside one, the version an
//! `AWS::Glue::SchemaVersion` registers against that set, and the metadata pair an
//! `AWS::Glue::SchemaVersionMetadata` puts on a version. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`.
//!
//! The schema registry is what a producer and a consumer agree a stream's records are shaped
//! by, so a stack that declares one and creates nothing leaves a deployment whose contract does
//! not exist: `GetRegistry`, `GetSchema` and `GetSchemaVersion` each answer
//! `EntityNotFoundException` for resources the stack reported as created. All four types are
//! created here through that service's own calls, so everything a declaration states is
//! resolved by AWS Glue exactly as it is for a client's own call — a registry that does not
//! exist, a SCHEMA NAME the registry already holds (`AlreadyExistsException`), a definition
//! the stated `DataFormat` does not accept and a compatibility mode that admits no further
//! version are its refusals, which fail the resource and roll the stack back rather than
//! publishing a schema two stacks each believe they own.
//!
//! Three of the four carry an identity that service MINTS rather than one a naming rule could
//! compute ([`crate::state::template::identity_is_service_assigned`]): a registry's and a schema
//! set's ARN embed the five-character id AWS Glue assigns the registry, and a version's
//! `SchemaVersionId` is a UUID the registration answers — each being what the type's `Ref`
//! returns and the handle every later call about the resource takes. The metadata pair carries
//! no identity of its own: it is the pair `PutSchemaVersionMetadata` stores ON a version, which
//! `RemoveSchemaVersionMetadata` takes the version, the key and the value together to remove,
//! so those three ARE its identity ([`crate::state::template::composite_identity_properties`]).

use super::*;

/// `AWS::Glue::Registry`: "Ref returns the Amazon Resource Name (ARN) of the registry" — what
/// `CreateRegistry` answers, and what every later call about a registry may address it by.
pub(in crate::state) const GLUE_REGISTRY: &str = "AWS::Glue::Registry";

/// `AWS::Glue::Schema`: "Ref returns the Amazon Resource Name (ARN) of the schema" — what
/// `CreateSchema` answers for the set it created.
pub(in crate::state) const GLUE_SCHEMA: &str = "AWS::Glue::Schema";

/// `AWS::Glue::SchemaVersion`: "Ref returns the version id of the schema version" — the
/// `SchemaVersionId` `RegisterSchemaVersion` minted, which `GetSchemaVersion` addresses one by.
pub(in crate::state) const GLUE_SCHEMA_VERSION: &str = "AWS::Glue::SchemaVersion";

/// `AWS::Glue::SchemaVersionMetadata`: the version the pair is on, the key and the value — the
/// three `PutSchemaVersionMetadata` and `RemoveSchemaVersionMetadata` each take to address one.
pub(in crate::state) const GLUE_SCHEMA_VERSION_METADATA: &str = "AWS::Glue::SchemaVersionMetadata";

/// The properties of `AWS::Glue::SchemaVersionMetadata` that ARE its identity, in the order the
/// joined physical id states them.
pub(in crate::state) const GLUE_SCHEMA_VERSION_METADATA_IDENTITY: &[&str] =
    &["SchemaVersionId", "Key", "Value"];

/// The property a schema declaration names the REGISTRY it belongs to in, which both schema
/// types publish as a structure carrying the registry's ARN or its name.
const GLUE_REGISTRY_PROPERTY: &str = "Registry";

/// The property a schema version declaration names the SCHEMA SET it is registered against in,
/// which publishes the set's ARN, or its name beside the registry that holds it.
const GLUE_SCHEMA_PROPERTY: &str = "Schema";

/// The members a `Registry` or `Schema` reference states an ARN and a NAME in, which are what
/// the `RegistryId` and `SchemaId` wrappers the owning calls take carry them as.
const GLUE_REFERENCE_ARN_MEMBER: &str = "Arn";
const GLUE_REFERENCE_NAME_MEMBER: &str = "Name";
const GLUE_REGISTRY_ARN_MEMBER: &str = "RegistryArn";
const GLUE_REGISTRY_NAME_MEMBER: &str = "RegistryName";
const GLUE_SCHEMA_ARN_MEMBER: &str = "SchemaArn";
const GLUE_SCHEMA_NAME_MEMBER: &str = "SchemaName";

/// The wrapper members every schema-registry call takes a registry and a schema set as.
const GLUE_REGISTRY_ID_MEMBER: &str = "RegistryId";
const GLUE_SCHEMA_ID_MEMBER: &str = "SchemaId";

/// The members the two reads answer a registry's and a schema set's own identity with, and the
/// `SchemaVersionId` a registration answers.
const GLUE_DESCRIPTION_MEMBER: &str = "Description";
const GLUE_DATA_FORMAT_MEMBER: &str = "DataFormat";
const GLUE_COMPATIBILITY_MEMBER: &str = "Compatibility";
const GLUE_SCHEMA_DEFINITION_MEMBER: &str = "SchemaDefinition";
const GLUE_SCHEMA_VERSION_ID_MEMBER: &str = "SchemaVersionId";
const GLUE_VERSION_NUMBER_MEMBER: &str = "VersionNumber";
const GLUE_TAGS_PROPERTY: &str = "Tags";

/// The members `PutSchemaVersionMetadata` carries the pair in, and the properties the type
/// states them as.
const GLUE_METADATA_KEY_VALUE_MEMBER: &str = "MetadataKeyValue";
const GLUE_METADATA_KEY_MEMBER: &str = "MetadataKey";
const GLUE_METADATA_VALUE_MEMBER: &str = "MetadataValue";
const GLUE_METADATA_KEY_PROPERTY: &str = "Key";
const GLUE_METADATA_VALUE_PROPERTY: &str = "Value";

/// The member `QuerySchemaVersionMetadata` answers a version's stored pairs under, keyed by the
/// metadata KEY.
const REPORTED_METADATA_INFO_MAP: &str = "MetadataInfoMap";

/// The attribute every one of these types publishes for the identity AWS Glue minted, so a
/// template reading it back through `Fn::GetAtt` gets the same value the `Ref` resolves to.
const ARN_ATTRIBUTE: &str = "Arn";
const INITIAL_SCHEMA_VERSION_ID_ATTRIBUTE: &str = "InitialSchemaVersionId";
const VERSION_ID_ATTRIBUTE: &str = "VersionId";

/// Create the schema registry an `AWS::Glue::Registry` declares, so a client that deployed the
/// stack and then calls `glue GetRegistry` — or creates a schema set inside it — finds the
/// registry rather than an `EntityNotFoundException`.
///
/// The type's properties ARE `CreateRegistry`'s own members (`Description` and the `Tags` map
/// that call takes), with the registry's NAME — the name the declaration states, which is the
/// physical id the naming rules computed — sent as that call's own `RegistryName`. The ARN
/// AWS Glue answers REPLACES that computed name as the resource's identity, because it is what
/// the type's `Ref` returns and what a client addresses the registry by.
pub(super) async fn create_glue_registry(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        GLUE_REGISTRY_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    if let Some(description) = resource.properties.get(GLUE_DESCRIPTION_MEMBER) {
        request.insert(GLUE_DESCRIPTION_MEMBER.to_string(), description.clone());
    }
    stated_tags(&resource.properties, propagated, &mut request);
    let answer = call_glue(ctx, region, "CreateRegistry", &Value::Object(request)).await?;
    assigned_identity(&answer, GLUE_REGISTRY_ARN_MEMBER, "CreateRegistry", ARN_ATTRIBUTE)
}

/// Apply a changed `AWS::Glue::Registry` declaration to the registry the stack created.
///
/// `UpdateRegistry` "updates an existing registry which is used to hold a collection of
/// schemas" and takes the one member of a registry that is not its identity — its description —
/// against the registry the `RegistryId` names, which is the ARN this resource's physical id is.
/// The member is required by that call, so a declaration that no longer states one states the
/// empty description, which is what a registry carrying no description reads as.
pub(super) async fn update_glue_registry(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let request = serde_json::json!({
        GLUE_REGISTRY_ID_MEMBER: registry_by_arn(&resource.physical_resource_id),
        GLUE_DESCRIPTION_MEMBER: declared
            .get(GLUE_DESCRIPTION_MEMBER)
            .cloned()
            .unwrap_or_else(|| Value::String(String::new())),
    });
    call_glue(ctx, region, "UpdateRegistry", &request).await?;
    Ok(Created::default())
}

/// Delete the registry a stack created, addressed by the ARN that is this resource's physical
/// id — which deletes "the entire registry including schema and all of its versions".
///
/// A registry AWS Glue no longer holds (`EntityNotFoundException`, judged on the CODE and never
/// on a message that carries the request's own address) is already in the state the delete asks
/// for.
pub(super) async fn delete_glue_registry(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        GLUE_REGISTRY_ID_MEMBER: registry_by_arn(physical_resource_id),
    });
    match call_glue(ctx, region, "DeleteRegistry", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The registry as AWS Glue reports it, for drift detection: the name it holds the registry
/// under and its description, reported under the properties the type states them as. A registry
/// it no longer holds (`EntityNotFoundException`) was deleted.
pub(super) async fn describe_glue_registry(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({
        GLUE_REGISTRY_ID_MEMBER: registry_by_arn(physical_resource_id),
    });
    match call_glue(ctx, region, "GetRegistry", &request).await {
        Ok(answer) => Ok(Some(reported_as(
            &answer,
            &[
                (GLUE_REGISTRY_NAME_MEMBER, GLUE_REFERENCE_NAME_MEMBER),
                (GLUE_DESCRIPTION_MEMBER, GLUE_DESCRIPTION_MEMBER),
            ],
        ))),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Create the schema set an `AWS::Glue::Schema` declares, in the registry its declaration names,
/// so a client that deployed the stack and then calls `glue GetSchema` reads the set back — and
/// so a SECOND stack declaring the same name inside that registry is refused by AWS Glue's own
/// `AlreadyExistsException` rather than silently given a schema the first stack also owns.
///
/// The type's properties ARE `CreateSchema`'s own members — `Description`, `DataFormat`,
/// `Compatibility`, `SchemaDefinition` and the `Tags` map — with the set's NAME (this
/// resource's computed physical id) sent as `SchemaName` and the registry sent as the
/// `RegistryId` that call takes. The `SchemaArn` AWS Glue answers REPLACES the computed name as
/// the resource's identity, and the first version's id is the attribute the type publishes for
/// it.
pub(super) async fn create_glue_schema(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        GLUE_SCHEMA_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    if let Some(registry) = declared_registry_id(&resource.properties) {
        request.insert(GLUE_REGISTRY_ID_MEMBER.to_string(), registry);
    }
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    copy_members(
        &properties,
        &[
            (GLUE_DESCRIPTION_MEMBER, GLUE_DESCRIPTION_MEMBER),
            (GLUE_DATA_FORMAT_MEMBER, GLUE_DATA_FORMAT_MEMBER),
            (GLUE_COMPATIBILITY_MEMBER, GLUE_COMPATIBILITY_MEMBER),
            (GLUE_SCHEMA_DEFINITION_MEMBER, GLUE_SCHEMA_DEFINITION_MEMBER),
        ],
        &mut request,
    );
    stated_tags(&resource.properties, propagated, &mut request);
    let answer = call_glue(ctx, region, "CreateSchema", &Value::Object(request)).await?;
    let mut created = assigned_identity(
        &answer,
        GLUE_SCHEMA_ARN_MEMBER,
        "CreateSchema",
        ARN_ATTRIBUTE,
    )?;
    // "The unique identifier of the first schema version", absent exactly when the create
    // carried no `SchemaDefinition` and so registered no version.
    if let Some(version_id) = reported_text(&answer, GLUE_SCHEMA_VERSION_ID_MEMBER) {
        created
            .attributes
            .insert(INITIAL_SCHEMA_VERSION_ID_ATTRIBUTE.to_string(), version_id);
    }
    Ok(created)
}

/// Apply a changed `AWS::Glue::Schema` declaration to the schema set the stack created.
///
/// `UpdateSchema` takes the two members of a set that are neither its identity nor a version's
/// own artefact — its compatibility mode and its description — against the set the `SchemaId`
/// names, which is the ARN this resource's physical id is.
pub(super) async fn update_glue_schema(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        GLUE_SCHEMA_ID_MEMBER.to_string(),
        schema_by_arn(&resource.physical_resource_id),
    );
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    copy_members(
        &properties,
        &[
            (GLUE_DESCRIPTION_MEMBER, GLUE_DESCRIPTION_MEMBER),
            (GLUE_COMPATIBILITY_MEMBER, GLUE_COMPATIBILITY_MEMBER),
        ],
        &mut request,
    );
    call_glue(ctx, region, "UpdateSchema", &Value::Object(request)).await?;
    Ok(Created::default())
}

/// Delete the schema set a stack created, addressed by the ARN that is this resource's physical
/// id — which deletes "the entire schema set, including the schema set and all of its versions".
pub(super) async fn delete_glue_schema(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        GLUE_SCHEMA_ID_MEMBER: schema_by_arn(physical_resource_id),
    });
    match call_glue(ctx, region, "DeleteSchema", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The schema set as AWS Glue reports it, for drift detection: its name, description, data
/// format and compatibility mode, reported under the properties the type states them as. A set
/// it no longer holds (`EntityNotFoundException`) was deleted.
///
/// The `SchemaDefinition` the declaration may carry is not among them: that read answers the
/// SET, whose versions hold the definitions, so there is nothing in its answer to compare the
/// declared one against — and a property the actual document does not carry is not evidence of
/// anything ([`super::drift`]).
pub(super) async fn describe_glue_schema(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({
        GLUE_SCHEMA_ID_MEMBER: schema_by_arn(physical_resource_id),
    });
    match call_glue(ctx, region, "GetSchema", &request).await {
        Ok(answer) => Ok(Some(reported_as(
            &answer,
            &[
                (GLUE_SCHEMA_NAME_MEMBER, GLUE_REFERENCE_NAME_MEMBER),
                (GLUE_DESCRIPTION_MEMBER, GLUE_DESCRIPTION_MEMBER),
                (GLUE_DATA_FORMAT_MEMBER, GLUE_DATA_FORMAT_MEMBER),
                (GLUE_COMPATIBILITY_MEMBER, GLUE_COMPATIBILITY_MEMBER),
            ],
        ))),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Register the version an `AWS::Glue::SchemaVersion` declares against the schema set its
/// declaration names, so a client that deployed the stack and then calls `glue GetSchemaVersion`
/// with the id the stack publishes reads the definition back.
///
/// The type's two properties ARE `RegisterSchemaVersion`'s own members: the `SchemaDefinition`
/// and the set, sent as the `SchemaId` that call takes. The `SchemaVersionId` that service
/// minted is the resource's identity, which is what the type's `Ref` returns.
pub(super) async fn register_glue_schema_version(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    if let Some(schema) = declared_schema_id(&resource.properties) {
        request.insert(GLUE_SCHEMA_ID_MEMBER.to_string(), schema);
    }
    if let Some(definition) = resource.properties.get(GLUE_SCHEMA_DEFINITION_MEMBER) {
        request.insert(
            GLUE_SCHEMA_DEFINITION_MEMBER.to_string(),
            definition.clone(),
        );
    }
    let answer = call_glue(
        ctx,
        region,
        "RegisterSchemaVersion",
        &Value::Object(request),
    )
    .await?;
    assigned_identity(
        &answer,
        GLUE_SCHEMA_VERSION_ID_MEMBER,
        "RegisterSchemaVersion",
        VERSION_ID_ATTRIBUTE,
    )
}

/// Delete the schema version a stack registered.
///
/// `DeleteSchemaVersions` takes the schema set and a span of version NUMBERS rather than a
/// version id, so the number this version took is read off the version itself first — the same
/// read a client makes to learn it. A version AWS Glue no longer holds answers
/// `EntityNotFoundException` to that read, which is already the state the delete asks for.
pub(super) async fn delete_glue_schema_version(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let read = serde_json::json!({ GLUE_SCHEMA_VERSION_ID_MEMBER: physical_resource_id });
    let answer = match call_glue(ctx, region, "GetSchemaVersion", &read).await {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let (Some(schema_arn), Some(version_number)) = (
        reported_text(&answer, GLUE_SCHEMA_ARN_MEMBER),
        answer.get(GLUE_VERSION_NUMBER_MEMBER).and_then(scalar_text),
    ) else {
        // The read answered 2xx without the set the version belongs to or the number it took,
        // so there is no span to delete. Reported as a failure rather than as a delete this
        // module did not make.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "GetSchemaVersion answered no {GLUE_SCHEMA_ARN_MEMBER} or \
                 {GLUE_VERSION_NUMBER_MEMBER}"
            ),
        });
    };
    let request = serde_json::json!({
        GLUE_SCHEMA_ID_MEMBER: schema_by_arn(&schema_arn),
        // "A version range may be supplied which may be of the format: a single version
        // number": the one version this resource is.
        "Versions": version_number,
    });
    match call_glue(ctx, region, "DeleteSchemaVersions", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The schema version as AWS Glue reports it, for drift detection: the definition registered,
/// which is the one property of the type that is not the set it belongs to. A version it no
/// longer holds (`EntityNotFoundException`) was deleted.
pub(super) async fn describe_glue_schema_version(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ GLUE_SCHEMA_VERSION_ID_MEMBER: physical_resource_id });
    match call_glue(ctx, region, "GetSchemaVersion", &request).await {
        Ok(answer) => Ok(Some(reported_as(
            &answer,
            &[(GLUE_SCHEMA_DEFINITION_MEMBER, GLUE_SCHEMA_DEFINITION_MEMBER)],
        ))),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Put the metadata pair an `AWS::Glue::SchemaVersionMetadata` declares onto the schema version
/// its declaration names, so a client's own `QuerySchemaVersionMetadata` reads the pair back.
///
/// The type's three properties ARE `PutSchemaVersionMetadata`'s own members: the version id, and
/// the key and value it takes together as one `MetadataKeyValue`.
pub(super) async fn put_glue_schema_version_metadata(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = Value::Object(schema_version_metadata_request(&resource.properties));
    call_glue(ctx, region, "PutSchemaVersionMetadata", &request).await?;
    Ok(Created::default())
}

/// Remove the metadata pair a stack put on a schema version, addressed by the version, the key
/// and the value together — which its declaration carries and which are this resource's
/// physical id.
pub(super) async fn remove_glue_schema_version_metadata(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = Value::Object(schema_version_metadata_request(&resource.properties));
    match call_glue(ctx, region, "RemoveSchemaVersionMetadata", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The metadata pair as AWS Glue reports it, for drift detection: the version's stored pairs,
/// read back through `QuerySchemaVersionMetadata` and reduced to the KEY this resource is — the
/// value held under it is what the declaration states. A version that service no longer holds,
/// and a version holding no pair under that key, are both this resource being gone.
pub(super) async fn describe_glue_schema_version_metadata(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let Some(version_id) = declared_text(&resource.properties, GLUE_SCHEMA_VERSION_ID_MEMBER)
    else {
        return Ok(None);
    };
    let Some(key) = declared_text(&resource.properties, GLUE_METADATA_KEY_PROPERTY) else {
        return Ok(None);
    };
    let request = serde_json::json!({ GLUE_SCHEMA_VERSION_ID_MEMBER: version_id });
    let answer = match call_glue(ctx, region, "QuerySchemaVersionMetadata", &request).await {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(held) = answer
        .get(REPORTED_METADATA_INFO_MAP)
        .and_then(|map| map.get(&key))
    else {
        return Ok(None);
    };
    let mut actual = Map::new();
    actual.insert(
        GLUE_SCHEMA_VERSION_ID_MEMBER.to_string(),
        Value::String(version_id),
    );
    actual.insert(GLUE_METADATA_KEY_PROPERTY.to_string(), Value::String(key));
    if let Some(value) = held.get(GLUE_METADATA_VALUE_MEMBER) {
        actual.insert(GLUE_METADATA_VALUE_PROPERTY.to_string(), value.clone());
    }
    Ok(Some(Value::Object(actual)))
}

/// The members `PutSchemaVersionMetadata` and `RemoveSchemaVersionMetadata` both take: the
/// version the pair is on, and the pair itself.
fn schema_version_metadata_request(declared: &Value) -> Map<String, Value> {
    let mut request = Map::new();
    if let Some(version_id) = declared_text(declared, GLUE_SCHEMA_VERSION_ID_MEMBER) {
        request.insert(
            GLUE_SCHEMA_VERSION_ID_MEMBER.to_string(),
            Value::String(version_id),
        );
    }
    let mut pair = Map::new();
    for (property, member) in [
        (GLUE_METADATA_KEY_PROPERTY, GLUE_METADATA_KEY_MEMBER),
        (GLUE_METADATA_VALUE_PROPERTY, GLUE_METADATA_VALUE_MEMBER),
    ] {
        if let Some(value) = declared.get(property) {
            pair.insert(member.to_string(), value.clone());
        }
    }
    request.insert(
        GLUE_METADATA_KEY_VALUE_MEMBER.to_string(),
        Value::Object(pair),
    );
    request
}

/// The `RegistryId` a declaration's `Registry` reference names, or `None` where it names none —
/// which is the default registry every schema-registry call falls back to.
///
/// Exactly ONE member travels: that wrapper is "either the registry ARN or the registry name",
/// and one carrying both states two addresses for one registry, which is AWS Glue's own
/// refusal. The ARN is preferred where the declaration states one, because it names the
/// registry on its own.
fn declared_registry_id(declared: &Value) -> Option<Value> {
    let registry = declared.get(GLUE_REGISTRY_PROPERTY)?;
    if let Some(arn) = declared_text(registry, GLUE_REFERENCE_ARN_MEMBER) {
        return Some(registry_by_arn(&arn));
    }
    let name = declared_text(registry, GLUE_REFERENCE_NAME_MEMBER)?;
    Some(serde_json::json!({ GLUE_REGISTRY_NAME_MEMBER: name }))
}

/// The `SchemaId` a declaration's `Schema` reference names, or `None` where it names none at
/// all — which is the omission AWS Glue's own validation of the required member judges.
///
/// Exactly one address travels, for the reason [`declared_registry_id`] states: the set's own
/// ARN where the declaration carries one, otherwise the set's name beside the registry that
/// holds it.
fn declared_schema_id(declared: &Value) -> Option<Value> {
    let schema = declared.get(GLUE_SCHEMA_PROPERTY)?;
    if let Some(arn) = declared_text(schema, GLUE_SCHEMA_ARN_MEMBER) {
        return Some(schema_by_arn(&arn));
    }
    let name = declared_text(schema, GLUE_SCHEMA_NAME_MEMBER)?;
    let mut id = Map::new();
    id.insert(GLUE_SCHEMA_NAME_MEMBER.to_string(), Value::String(name));
    if let Some(registry) = schema.get(GLUE_REGISTRY_PROPERTY) {
        if let Some(registry_name) = declared_text(registry, GLUE_REFERENCE_NAME_MEMBER) {
            id.insert(
                GLUE_REGISTRY_NAME_MEMBER.to_string(),
                Value::String(registry_name),
            );
        }
    }
    Some(Value::Object(id))
}

/// A `RegistryId` naming a registry by its ARN, which is what a registry resource's physical id
/// is.
fn registry_by_arn(arn: &str) -> Value {
    serde_json::json!({ GLUE_REGISTRY_ARN_MEMBER: arn })
}

/// A `SchemaId` naming a schema set by its ARN, which is what a schema resource's physical id
/// is.
fn schema_by_arn(arn: &str) -> Value {
    serde_json::json!({ GLUE_SCHEMA_ARN_MEMBER: arn })
}

/// Carry the tag MAP a schema-registry create takes, merged from the declaration's own tags and
/// the stack's, and nothing at all where there is no tag to carry.
fn stated_tags(
    properties: &Value,
    propagated: &[(String, String)],
    request: &mut Map<String, Value>,
) {
    let tags = tags_as_map(&tags_of(properties, propagated));
    if !tags.is_empty() {
        request.insert(GLUE_TAGS_PROPERTY.to_string(), Value::Object(tags));
    }
}

/// The identity AWS Glue assigned a resource it created, as the resource's physical id and as
/// the attribute the type publishes for it.
///
/// A create that answered 2xx without it assigned no identity: nothing addresses one of these
/// resources by an identity nothing assigned, so that is reported as a failure rather than
/// recorded as a resource with a physical id this module invented.
fn assigned_identity(
    answer: &Value,
    member: &str,
    operation: &str,
    attribute: &str,
) -> Result<Created, Refusal> {
    let Some(assigned) = reported_text(answer, member) else {
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{operation} answered no {member}"),
        });
    };
    let mut attributes = BTreeMap::new();
    attributes.insert(attribute.to_string(), assigned.clone());
    Ok(Created {
        physical_resource_id: Some(assigned),
        attributes,
    })
}

/// The members of an answered document `pairs` names — as `(answered member, property)` —
/// reported under the property the type states each as.
fn reported_as(answer: &Value, pairs: &[(&str, &str)]) -> Value {
    let mut actual = Map::new();
    for (member, property) in pairs {
        if let Some(reported) = answer.get(*member) {
            actual.insert((*property).to_string(), reported.clone());
        }
    }
    Value::Object(actual)
}
