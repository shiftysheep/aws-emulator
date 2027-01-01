// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the Amazon Web Services Agent Registry CONTROL plane:
//! the registry an `AWS::AgentRegistry::Registry` declares and the registry record an
//! `AWS::AgentRegistry::RegistryRecord` declares. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`.
//!
//! Both identities are that service's to mint. `CreateRegistry` takes the registry's NAME and
//! answers the `registryArn` it drew — whose resource path is `registry/` plus the 12-to-16
//! character `RegistryId` it assigned (`RegistryArn`:
//! `^arn:aws(-[^:]+)?:agent-registry:[a-z0-9-]+:[0-9]{12}:registry/[a-zA-Z0-9]{12,16}$`), for
//! which the create takes no member at all — and `CreateRegistryRecord` takes the registry and
//! the record's NAME and answers the `recordArn`, which nests the 12-character record id under
//! that registry's own path. So each create REPLACES the stand-in the naming rules computed
//! with the ARN that service answered ([`super::template::identity_is_service_assigned`] names
//! both types), and each resource's further published values are read off that service's own
//! read of the resource rather than recomputed here.
//!
//! Neither creation is finished when its call answers: `CreateRegistry` is documented
//! "Creation is asynchronous" and answers the registry `CREATING`, a status in which that
//! service refuses to create a record in it, and `CreateRegistryRecord` answers the record
//! `CREATING` while its descriptors are processed. So each resource's creation is held open
//! until that service reports it settled ([`agent_registry_readiness`],
//! [`agent_registry_record_readiness`]) — which is also what makes a stack that declares a
//! record in a registry of the same stack deploy at all, the record's create reaching the
//! registry only once it is `READY`.
//!
//! A record naming a registry that does not exist is that service's own
//! `ResourceNotFoundException`, which fails the resource and rolls the stack back with that
//! refusal as the reason, rather than being decided here.
//!
//! The DELETE of a registry is asynchronous the same way — it answers the registry `DELETING`
//! and the registry is removed after it — so the deletion is finished once that service no
//! longer holds it ([`agent_registry_removal`]); a record's delete takes the record away when
//! it answers. CloudFormation tears a stack down in reverse dependency order, so the records a
//! registry holds are deleted before the registry itself, which is what that service's own
//! refusal of a delete of a registry that still holds records requires.

use super::*;

/// The Agent Registry control plane's signing name, from its model (`sigv4Name:
/// agent-registry`, which is also its `awsService.arnNamespace`). It speaks `restJson1`, so
/// its calls ride on [`call_rest_json_named`], each on the URI its own operation's `@http`
/// binding declares, naming the operation so a refusal is reported the way that service's own
/// SDK raises it.
pub(in crate::state) const AGENT_REGISTRY_SIGNING_NAME: &str = "agent-registry";

/// That service's ARN namespace, which a registry's and a record's ARN are named under.
pub(in crate::state) const AGENT_REGISTRY_ARN_NAMESPACE: &str = "agent-registry";

/// The `AWS::<Namespace>::<Resource>` type of an Agent Registry REGISTRY: "a catalog that
/// organizes registry records and defines their discovery authorization", which that service's
/// own `CreateRegistry` makes.
///
/// `Ref` returns the registry's ARN — the type's primary identifier and one of the two forms
/// every `RegistryIdentifier` of that service accepts — and `Fn::GetAtt` reads that ARN, the
/// `RegistryId` inside it, the status the registry is in and the two instants of that service's
/// clock ([`AGENT_REGISTRY_REGISTRY_ATTRIBUTES`]).
pub(in crate::state) const AGENT_REGISTRY_REGISTRY: &str = "AWS::AgentRegistry::Registry";

/// The `AWS::<Namespace>::<Resource>` type of an Agent Registry REGISTRY RECORD: the record
/// inside a registry that "describes a discoverable resource", which that service's own
/// `CreateRegistryRecord` makes.
///
/// `Ref` returns the record's ARN — the type's primary identifier and one of the two forms
/// every `RecordIdentifier` of that service accepts — and `Fn::GetAtt` reads that ARN, the
/// `RecordId` inside it, the ARN of the registry holding it, the status it is in and the two
/// instants of that service's clock ([`AGENT_REGISTRY_RECORD_ATTRIBUTES`]).
pub(in crate::state) const AGENT_REGISTRY_REGISTRY_RECORD: &str =
    "AWS::AgentRegistry::RegistryRecord";

/// The resource path a registry's ARN carries before the identifier that service minted, the
/// one a record's carries before its own, and how many characters each identifier holds — all
/// read off the modelled `RegistryArn` and `RegistryRecordArn` patterns, so the STAND-INS the
/// naming rules compute before either create are of those same forms.
pub(in crate::state) const AGENT_REGISTRY_REGISTRY_PATH: &str = "registry";
pub(in crate::state) const AGENT_REGISTRY_RECORD_PATH: &str = "record";
pub(in crate::state) const AGENT_REGISTRY_REGISTRY_ID_CHARACTERS: usize = 12;
pub(in crate::state) const AGENT_REGISTRY_RECORD_ID_CHARACTERS: usize = 12;

/// The salts that keep those two stand-ins apart from every other identifier derived for one
/// resource (`derived_digits`).
pub(in crate::state) const AGENT_REGISTRY_REGISTRY_ID_SALT: &str = "agent-registry/registry";
pub(in crate::state) const AGENT_REGISTRY_RECORD_ID_SALT: &str = "agent-registry/record";

/// The attributes an `AWS::AgentRegistry::Registry` publishes: every value that control plane
/// DECIDES about a registry rather than taking from the declaration — the ARN it minted, the id
/// inside it, the status it reports the registry in with the reason for that status, and the two
/// instants of its clock, which are exactly the members `GetRegistry` answers that `CreateRegistry`
/// takes no member for.
///
/// Only the ARN and the id are values the naming rules can compute a stand-in for; every other
/// one reaches the resource off that service's own read of the registry
/// ([`reported_registry_attributes`]).
pub(in crate::state) const AGENT_REGISTRY_REGISTRY_ATTRIBUTES: &[&str] = &[
    AGENT_REGISTRY_CREATED_AT_ATTRIBUTE,
    AGENT_REGISTRY_REGISTRY_ARN_ATTRIBUTE,
    AGENT_REGISTRY_REGISTRY_ID_ATTRIBUTE,
    AGENT_REGISTRY_STATUS_ATTRIBUTE,
    AGENT_REGISTRY_STATUS_REASON_ATTRIBUTE,
    AGENT_REGISTRY_UPDATED_AT_ATTRIBUTE,
];

/// The attributes an `AWS::AgentRegistry::RegistryRecord` publishes, read the same way: the ARN
/// that service minted, the id inside it, the ARN of the registry holding it, the status with its
/// reason, the account that created the record, whether auto-detection is what created it, and
/// the two instants of that service's clock.
pub(in crate::state) const AGENT_REGISTRY_RECORD_ATTRIBUTES: &[&str] = &[
    AGENT_REGISTRY_CREATED_AT_ATTRIBUTE,
    AGENT_REGISTRY_CREATED_BY_ATTRIBUTE,
    AGENT_REGISTRY_CREATED_BY_AUTO_DETECTION_ATTRIBUTE,
    AGENT_REGISTRY_RECORD_ARN_ATTRIBUTE,
    AGENT_REGISTRY_RECORD_ID_ATTRIBUTE,
    AGENT_REGISTRY_REGISTRY_ARN_ATTRIBUTE,
    AGENT_REGISTRY_STATUS_ATTRIBUTE,
    AGENT_REGISTRY_STATUS_REASON_ATTRIBUTE,
    AGENT_REGISTRY_UPDATED_AT_ATTRIBUTE,
];

/// The attribute names the two types publish, each spelled as the member that service reports
/// the value in with an upper-cased initial.
pub(in crate::state) const AGENT_REGISTRY_REGISTRY_ARN_ATTRIBUTE: &str = "RegistryArn";
pub(in crate::state) const AGENT_REGISTRY_REGISTRY_ID_ATTRIBUTE: &str = "RegistryId";
pub(in crate::state) const AGENT_REGISTRY_RECORD_ARN_ATTRIBUTE: &str = "RecordArn";
pub(in crate::state) const AGENT_REGISTRY_RECORD_ID_ATTRIBUTE: &str = "RecordId";
pub(in crate::state) const AGENT_REGISTRY_STATUS_ATTRIBUTE: &str = "Status";
pub(in crate::state) const AGENT_REGISTRY_STATUS_REASON_ATTRIBUTE: &str = "StatusReason";
pub(in crate::state) const AGENT_REGISTRY_CREATED_BY_ATTRIBUTE: &str = "CreatedBy";
pub(in crate::state) const AGENT_REGISTRY_CREATED_BY_AUTO_DETECTION_ATTRIBUTE: &str =
    "CreatedByAutoDetection";
pub(in crate::state) const AGENT_REGISTRY_CREATED_AT_ATTRIBUTE: &str = "CreatedAt";
pub(in crate::state) const AGENT_REGISTRY_UPDATED_AT_ATTRIBUTE: &str = "UpdatedAt";

/// The collections that service binds its two resources to, as its own `@http` traits declare:
/// `POST /registries` creates a registry and `GET`/`DELETE /registries/{registryId}` read and
/// remove one; `POST /registries/{registryId}/records` creates a record and
/// `GET`/`DELETE /registries/{registryId}/records/{recordId}` read and remove one.
const REGISTRIES_URI: &str = "/registries";
const RECORDS_SEGMENT: &str = "records";

/// The operations this module calls, as that service's own model names them.
const CREATE_REGISTRY: &str = "CreateRegistry";
const GET_REGISTRY: &str = "GetRegistry";
const DELETE_REGISTRY: &str = "DeleteRegistry";
const CREATE_REGISTRY_RECORD: &str = "CreateRegistryRecord";
const GET_REGISTRY_RECORD: &str = "GetRegistryRecord";
const DELETE_REGISTRY_RECORD: &str = "DeleteRegistryRecord";

/// The error code that service answers for a registry or a record it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of its reads and its deletes) — judged on the
/// CODE and never on a message that carries the request's own values.
const AGENT_REGISTRY_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The members the two creates answer and the reads report, as that service's model spells
/// them.
const REGISTRY_ARN_MEMBER: &str = "registryArn";
const REGISTRY_ID_MEMBER: &str = "registryId";
const RECORD_ARN_MEMBER: &str = "recordArn";
const RECORD_ID_MEMBER: &str = "recordId";
const STATUS_MEMBER: &str = "status";
const STATUS_REASON_MEMBER: &str = "statusReason";
const CREATED_BY_MEMBER: &str = "createdBy";
const CREATED_BY_AUTO_DETECTION_MEMBER: &str = "createdByAutoDetection";
const CREATED_AT_MEMBER: &str = "createdAt";
const UPDATED_AT_MEMBER: &str = "updatedAt";

/// The member both creates take their tag set as: a `TagsMap`, so the set travels as the MAP of
/// key to value that member takes ([`tags_as_map`]) rather than as a list of pairs. Its
/// `@length(min: 1)` puts an EMPTY map outside the model, so the member travels only where the
/// resource carries tags at all.
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` both creates carry, and how many characters the one this provisioner
/// sends holds.
///
/// It is DERIVED from what the create asks for — the resource's own computed physical id, a
/// function of the stack and the resource's logical id, together with the properties the
/// declaration states ([`crate::state::create_idempotency_token`]) — so a create retried for the
/// same declaration asks for the same registry or record rather than a second one, which is what
/// that service's own refusal of a duplicate NAME would otherwise turn into a failed deployment,
/// while the create a REPLACEMENT makes carries a token of its own. Derived rather than sent as
/// that id: `ClientToken` is `@length(min: 33, max: 256)` over `[a-zA-Z0-9]` and `-`, which an
/// ARN is not.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 40;

/// The `RegistryStatus` a registry is usable in: "READY", the status
/// `CreateRegistry`'s asynchronous creation settles at and the one in which that service takes
/// a record into the registry.
const REGISTRY_READY: &str = "READY";

/// The `RegistryStatus` values a registry is still SETTLING in: a created registry is
/// `CREATING` and a reconfigured one `UPDATING`. In neither has the change the resource waits
/// on landed, so each is a state to wait out rather than one to report the registry ready — or
/// failed — in. `DELETING` is not one: a teardown is what [`agent_registry_removal`] waits on.
const REGISTRY_SETTLING: &[&str] = &["CREATING", "UPDATING"];

/// The `RegistryRecordStatus` a created record is still being processed in, the one state its
/// asynchronous creation settles out of.
const RECORD_SETTLING: &[&str] = &["CREATING"];

/// The `RegistryRecordStatus` a record whose creation FAILED is reported in, from that enum's
/// own catalogue: nothing is going to bring such a record up, so it fails the resource rather
/// than waiting the window out.
const RECORD_CREATE_FAILED: &str = "CREATE_FAILED";

/// How many times a record's create looks at the registry it is declared in before it makes the
/// call, and how long it pauses between two looks.
///
/// A registry's creation is asynchronous and that service takes no record into one that is not
/// `READY`, so a record declared in a registry that is still coming up is a dependency that is
/// not there YET rather than a declaration that service refuses: the create waits for it, as the
/// arms whose resource depends on another coming up do. The bound is what keeps the wait finite;
/// a wait that runs out makes the call anyway, so what a client is told is that service's own
/// refusal of the create rather than a sentence this crate invented.
const REGISTRY_READY_CHECKS: usize = 200;
const REGISTRY_READY_CHECK_INTERVAL: ::std::time::Duration =
    ::std::time::Duration::from_millis(25);

/// Every property of `AWS::AgentRegistry::Registry` this arm carries onto the owning API, so a
/// declaration stating one outside the set is REFUSED rather than reported as created without
/// it ([`refuse_unmapped_properties`]).
const REGISTRY_MAPPED_PROPERTIES: &[&str] = &[
    "ApprovalConfiguration",
    "AutoDetectionConfiguration",
    "CustomMetadataSchemaConfiguration",
    "Description",
    "DiscoveryConfiguration",
    "EncryptionConfiguration",
    "Name",
    "RecordVisibilityConfiguration",
    "Tags",
];

/// The properties of that type and the member of `CreateRegistry` each is carried as: every one
/// is the member of the same name with a lower-cased initial, all the way down
/// ([`lower_camel_members`]), which is what makes the declaration the request.
const REGISTRY_MEMBERS: &[(&str, &str)] = &[
    ("ApprovalConfiguration", "approvalConfiguration"),
    ("AutoDetectionConfiguration", "autoDetectionConfiguration"),
    (
        "CustomMetadataSchemaConfiguration",
        "customMetadataSchemaConfiguration",
    ),
    ("Description", "description"),
    ("DiscoveryConfiguration", "discoveryConfiguration"),
    ("EncryptionConfiguration", "encryptionConfiguration"),
    ("Name", "name"),
    ("RecordVisibilityConfiguration", "recordVisibilityConfiguration"),
];

/// Every property of `AWS::AgentRegistry::RegistryRecord` this arm carries onto the owning API.
const RECORD_MAPPED_PROPERTIES: &[&str] = &[
    "Artifact",
    "CustomMetadata",
    "Description",
    "Descriptors",
    "DisplayName",
    "Name",
    "Provenance",
    "RecordType",
    "RecordVersion",
    "RegistryId",
    "Tags",
];

/// The properties of that type and the member of `CreateRegistryRecord` each is carried as,
/// read the same way the registry's are. `RegistryId` is NOT among them: it is the
/// `@httpLabel` the record's collection is addressed under rather than a member of the
/// document, and `CustomMetadata` is not either — its keys are the caller's own
/// ([`record_custom_metadata`]).
const RECORD_MEMBERS: &[(&str, &str)] = &[
    ("Artifact", "artifact"),
    ("Description", "description"),
    ("Descriptors", "descriptors"),
    ("DisplayName", "displayName"),
    ("Name", "name"),
    ("Provenance", "provenance"),
    ("RecordType", "recordType"),
    ("RecordVersion", "recordVersion"),
];

/// The property a record names the registry it belongs to by, and the member of the free-form
/// custom metadata it carries.
const RECORD_REGISTRY_PROPERTY: &str = "RegistryId";
const RECORD_CUSTOM_METADATA_PROPERTY: &str = "CustomMetadata";
const RECORD_CUSTOM_METADATA_MEMBER: &str = "customMetadata";

/// Create the registry an `AWS::AgentRegistry::Registry` declares, in the Agent Registry control
/// plane — so a client that deployed the stack reads it back through that service's own
/// `GetRegistry` and `ListRegistries` for the ARN the stack published, and the discovery,
/// approval, schema and visibility configuration the declaration asked for is really in force.
///
/// The declared properties ARE the create's members once their initials are lower-cased
/// ([`REGISTRY_MEMBERS`]), with the declared tags beside the ones CloudFormation gives the
/// resource ([`tags_of`]) as the `TagsMap` that call's own `tags` member takes.
///
/// The identity is that service's: the `registryArn` it answered becomes this resource's
/// physical id — the type's primary identifier, which its `Ref` returns — and the id inside it,
/// the status and the two instants are read off that service's own report of the registry
/// rather than recomputed here.
pub(super) async fn create_agent_registry(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, REGISTRY_MAPPED_PROPERTIES)?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    for (property, member) in REGISTRY_MEMBERS {
        if let Some(declared) = properties.get(*property) {
            request.insert((*member).to_string(), declared_member(member, declared)?);
        }
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    insert_tags(&mut request, resource, propagated);
    let answered = call_rest_json_named(
        ctx,
        AGENT_REGISTRY_SIGNING_NAME,
        region,
        CREATE_REGISTRY,
        "POST",
        REGISTRIES_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let registry_arn = answered_identifier(&answered, REGISTRY_ARN_MEMBER, CREATE_REGISTRY)?;
    let attributes = agent_registry_ready_attributes(ctx, region, &registry_arn).await?;
    Ok(Created {
        physical_resource_id: Some(registry_arn),
        attributes,
    })
}

/// Create the registry record an `AWS::AgentRegistry::RegistryRecord` declares, in the registry
/// its `RegistryId` names — so a client that deployed the stack reads it back through that
/// service's own `GetRegistryRecord` and `ListRegistryRecords` for the ARN the stack published.
///
/// The declared properties are the create's members the same way, with two that are not part of
/// the document: the registry, which is the `@httpLabel` the record's collection is addressed
/// under — stated by a template as a reference to the registry of the same stack, so what
/// reaches it is the ARN that service minted, read down to the `RegistryId` inside it
/// ([`registry_id_of`]) — and the free-form `CustomMetadata`, whose keys are the caller's own
/// and so travels exactly as the declaration wrote it.
///
/// A registry that service does not hold is its own `ResourceNotFoundException`, which fails the
/// resource with that refusal rather than publishing an ARN for a record nothing holds. A
/// registry it holds but is still bringing up is a different case: the record's create waits for
/// it ([`await_registry_ready`]).
pub(super) async fn create_agent_registry_record(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, RECORD_MAPPED_PROPERTIES)?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let registry = properties
        .get(RECORD_REGISTRY_PROPERTY)
        .map(attribute_text)
        .unwrap_or_default();
    let mut request = Map::new();
    for (property, member) in RECORD_MEMBERS {
        if let Some(declared) = properties.get(*property) {
            request.insert((*member).to_string(), declared_member(member, declared)?);
        }
    }
    if let Some(metadata) = properties.get(RECORD_CUSTOM_METADATA_PROPERTY) {
        request.insert(RECORD_CUSTOM_METADATA_MEMBER.to_string(), metadata.clone());
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    insert_tags(&mut request, resource, propagated);
    await_registry_ready(ctx, region, &registry).await;
    let answered = call_rest_json_named(
        ctx,
        AGENT_REGISTRY_SIGNING_NAME,
        region,
        CREATE_REGISTRY_RECORD,
        "POST",
        &records_uri(registry_id_of(&registry)),
        Some(&Value::Object(request)),
    )
    .await?;
    let record_arn = answered_identifier(&answered, RECORD_ARN_MEMBER, CREATE_REGISTRY_RECORD)?;
    let attributes = agent_registry_record_ready_attributes(ctx, region, &record_arn).await?;
    Ok(Created {
        physical_resource_id: Some(record_arn),
        attributes,
    })
}

/// Whether that service has finished bringing up the registry a stack created.
///
/// A created registry is `CREATING` — "Creation is asynchronous" — and that service refuses to
/// create a record in one that is not `READY`, so the resource's creation is finished once it
/// reports the registry there. A status outside [`REGISTRY_SETTLING`] is one no wait will bring
/// a registry out of (one whose create failed, one being torn down), and a registry that service
/// no longer holds is in the same position, nothing being left to create it.
pub(super) async fn agent_registry_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(registry) = read_agent_registry(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "the Agent Registry control plane holds no registry {physical_resource_id}"
        )));
    };
    let status = reported_text(&registry, STATUS_MEMBER).unwrap_or_default();
    if status == REGISTRY_READY {
        return Ok(Readiness::Ready);
    }
    if REGISTRY_SETTLING.contains(&status.as_str()) {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(format!(
        "the Agent Registry control plane reports registry {physical_resource_id} as {status}"
    )))
}

/// Whether that service has finished processing the record a stack created.
///
/// `CreateRegistryRecord` answers the record `CREATING` while its descriptors are processed, so
/// the resource's creation is finished once that service reports it out of that status — the
/// `DRAFT` a settled creation reaches, or whatever status the record's own workflow has taken it
/// to since. A record it reports `CREATE_FAILED`, or one it no longer holds, is a state no wait
/// will bring it out of.
pub(super) async fn agent_registry_record_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(record) = read_agent_registry_record(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "the Agent Registry control plane holds no registry record {physical_resource_id}"
        )));
    };
    let status = reported_text(&record, STATUS_MEMBER).unwrap_or_default();
    if RECORD_SETTLING.contains(&status.as_str()) {
        return Ok(Readiness::Pending(status));
    }
    if status == RECORD_CREATE_FAILED {
        return Ok(Readiness::Failed(format!(
            "the Agent Registry control plane reports registry record \
             {physical_resource_id} as {status}"
        )));
    }
    Ok(Readiness::Ready)
}

/// The attributes that service publishes for a registry it now reports up: its own read of the
/// registry, read the one way [`reported_registry_attributes`] reads one.
///
/// The status and the instant of the last change are what the create cannot report — a registry
/// the create has just answered for is `CREATING` — so the type's attributes are read off the
/// registry again once that service reports it `READY`.
pub(super) async fn agent_registry_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(read_agent_registry(ctx, region, physical_resource_id)
        .await?
        .as_ref()
        .map(reported_registry_attributes)
        .unwrap_or_default())
}

/// The attributes that service publishes for a record it now reports settled, read the same
/// way — the status a settled creation reaches is not the one the create answered.
pub(super) async fn agent_registry_record_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(
        read_agent_registry_record(ctx, region, physical_resource_id)
            .await?
            .as_ref()
            .map(reported_record_attributes)
            .unwrap_or_default(),
    )
}

/// Delete the registry a stack created, by the ARN it was created under — this resource's
/// physical id, which is what `Ref` returns for the type. One that service no longer holds (its
/// modelled 404) is already in the state the delete asks for.
pub(super) async fn delete_agent_registry(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        AGENT_REGISTRY_SIGNING_NAME,
        region,
        DELETE_REGISTRY,
        "DELETE",
        &registry_uri(registry_id_of(physical_resource_id)),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == AGENT_REGISTRY_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Delete the record a stack created, by the registry and the record the ARN that is this
/// resource's physical id names — the two identifiers that call is addressed by.
pub(super) async fn delete_agent_registry_record(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        AGENT_REGISTRY_SIGNING_NAME,
        region,
        DELETE_REGISTRY_RECORD,
        "DELETE",
        &record_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == AGENT_REGISTRY_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether that service has finished removing the registry a stack deleted.
///
/// `DeleteRegistry` answers the registry `DELETING` — "the registry transitions to the DELETING
/// status and is [removed] after" — so it is still there when the delete answers and the
/// deletion is finished once that service no longer holds it.
pub(super) async fn agent_registry_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    match read_agent_registry(ctx, region, physical_resource_id).await? {
        None => Ok(Removal::Gone),
        Some(registry) => Ok(Removal::Pending(
            reported_text(&registry, STATUS_MEMBER).unwrap_or_default(),
        )),
    }
}

/// The registry's configuration as that service reports it, for drift detection: `GetRegistry`'s
/// own record, read by the ARN the stack published. One it no longer holds was deleted.
///
/// The members it reports under the names this type declares are the registry's name and its
/// description; a property the read does not report is not evidence of anything
/// ([`super::drift`]).
pub(super) async fn describe_agent_registry(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_agent_registry(ctx, region, physical_resource_id)
        .await?
        .map(|registry| {
            reported_as_properties(
                &registry,
                &[("Name", "name"), ("Description", "description")],
            )
        }))
}

/// The record's configuration as that service reports it, for drift detection:
/// `GetRegistryRecord`'s own record, read by the ARN the stack published.
pub(super) async fn describe_agent_registry_record(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(
        read_agent_registry_record(ctx, region, physical_resource_id)
            .await?
            .map(|record| {
                reported_as_properties(
                    &record,
                    &[
                        ("Name", "name"),
                        ("DisplayName", "displayName"),
                        ("Description", "description"),
                        ("RecordType", "recordType"),
                        ("RecordVersion", "recordVersion"),
                    ],
                )
            }),
    )
}

/// Wait until that service reports the registry a record is declared in out of the statuses a
/// registry SETTLES in, so the record's create reaches a registry that can take it.
///
/// Returns as soon as it is no longer settling, and gives up after [`REGISTRY_READY_CHECKS`]
/// looks. A registry that service does not hold, and a read it refused, end the wait at once:
/// neither says the registry is coming up, and what either of them means for the record is what
/// that service answers the CREATE with.
async fn await_registry_ready(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
) {
    for _ in 0..REGISTRY_READY_CHECKS {
        match read_agent_registry(ctx, region, identifier).await {
            Ok(Some(registry)) => {
                let status = reported_text(&registry, STATUS_MEMBER).unwrap_or_default();
                if !REGISTRY_SETTLING.contains(&status.as_str()) {
                    return;
                }
            }
            Ok(None) | Err(_) => return,
        }
        ::tokio::time::sleep(REGISTRY_READY_CHECK_INTERVAL).await;
    }
}

/// The registry record that service holds under `physical_resource_id`, or `None` when it holds
/// none.
async fn read_agent_registry(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    read_record(
        ctx,
        region,
        GET_REGISTRY,
        &registry_uri(registry_id_of(physical_resource_id)),
    )
    .await
}

/// The record that service holds under `physical_resource_id`, or `None` when it holds none.
async fn read_agent_registry_record(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    read_record(
        ctx,
        region,
        GET_REGISTRY_RECORD,
        &record_uri(physical_resource_id),
    )
    .await
}

/// The ONE read both resources' reads are: that service's own `GET` of the resource, with the
/// not-found it models read as the resource being gone rather than as a refused read.
async fn read_record(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        AGENT_REGISTRY_SIGNING_NAME,
        region,
        operation,
        "GET",
        uri,
        None,
    )
    .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == AGENT_REGISTRY_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The attributes one reported registry gives the resource: the member that service answers each
/// published attribute in, read off its own report of the registry.
fn reported_registry_attributes(registry: &Value) -> BTreeMap<String, String> {
    reported_attributes(
        registry,
        &[
            (AGENT_REGISTRY_REGISTRY_ARN_ATTRIBUTE, REGISTRY_ARN_MEMBER),
            (AGENT_REGISTRY_REGISTRY_ID_ATTRIBUTE, REGISTRY_ID_MEMBER),
            (AGENT_REGISTRY_STATUS_ATTRIBUTE, STATUS_MEMBER),
            (AGENT_REGISTRY_STATUS_REASON_ATTRIBUTE, STATUS_REASON_MEMBER),
        ],
    )
}

/// The attributes one reported record gives the resource, read the same way.
fn reported_record_attributes(record: &Value) -> BTreeMap<String, String> {
    reported_attributes(
        record,
        &[
            (AGENT_REGISTRY_RECORD_ARN_ATTRIBUTE, RECORD_ARN_MEMBER),
            (AGENT_REGISTRY_RECORD_ID_ATTRIBUTE, RECORD_ID_MEMBER),
            (AGENT_REGISTRY_REGISTRY_ARN_ATTRIBUTE, REGISTRY_ARN_MEMBER),
            (AGENT_REGISTRY_STATUS_ATTRIBUTE, STATUS_MEMBER),
            (AGENT_REGISTRY_STATUS_REASON_ATTRIBUTE, STATUS_REASON_MEMBER),
            (AGENT_REGISTRY_CREATED_BY_ATTRIBUTE, CREATED_BY_MEMBER),
            (
                AGENT_REGISTRY_CREATED_BY_AUTO_DETECTION_ATTRIBUTE,
                CREATED_BY_AUTO_DETECTION_MEMBER,
            ),
        ],
    )
}

/// One reported resource as the attributes its type publishes: `members` are the text members
/// read under the attribute each is published as, and the two instants of that service's clock
/// are rendered beside them.
///
/// EVERY published attribute is answered, including the ones the report carries no value for: a
/// resource that exists publishes what its type declares, so an absent value is published as the
/// empty one rather than left for the stand-in the naming rules computed before the resource
/// existed to go on standing in for it.
fn reported_attributes(reported: &Value, members: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for (attribute, member) in members {
        attributes.insert(
            (*attribute).to_string(),
            reported
                .get(*member)
                .filter(|value| !value.is_null())
                .map(attribute_text)
                .unwrap_or_default(),
        );
    }
    // A CloudFormation attribute is text and a timestamp is a value on the wire, so each instant
    // is rendered the one way this crate renders a reported one ([`instant_text`]).
    for (attribute, member) in [
        (AGENT_REGISTRY_CREATED_AT_ATTRIBUTE, CREATED_AT_MEMBER),
        (AGENT_REGISTRY_UPDATED_AT_ATTRIBUTE, UPDATED_AT_MEMBER),
    ] {
        attributes.insert(
            attribute.to_string(),
            reported
                .get(member)
                .and_then(instant_text)
                .unwrap_or_default(),
        );
    }
    attributes
}

/// One declared property as the member it travels as: the structure re-cased member by member
/// ([`lower_camel_members`]), with each value then read as the type that member is modelled as
/// ([`modelled_declaration`]) — a template states every property value as a scalar of the
/// author's own choosing, while `AutoDetectionConfiguration.enabled` is a boolean on the wire.
fn declared_member(member: &str, declared: &Value) -> Result<Value, Refusal> {
    let recased = lower_camel_members(declared, 0)?;
    Ok(modelled_declaration(member, &recased, &agent_registry_modelled))
}

/// What the Agent Registry control plane models one member as, where that is not TEXT: whether
/// auto-detection is requested for the registry is the one boolean any property of either type
/// reaches (`AutoDetectionConfiguration$enabled`).
fn agent_registry_modelled(member: &str) -> ModelledScalar {
    match member {
        "enabled" => ModelledScalar::Boolean,
        _ => ModelledScalar::AsWritten,
    }
}

/// The tag set a create carries, where the resource carries tags at all: the declaration's own
/// beside the ones CloudFormation gives the resource, as the MAP that member takes.
fn insert_tags(
    request: &mut Map<String, Value>,
    resource: &StoredResource,
    propagated: &[(String, String)],
) {
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
}

/// The `@idempotencyToken` a create of this resource carries: [`CLIENT_TOKEN_CHARS`] characters
/// derived from what that create asks for ([`crate::state::create_idempotency_token`]), so the
/// create a replacement makes is not the create it supersedes presented again.
fn client_token(resource: &StoredResource) -> String {
    crate::state::create_idempotency_token(resource, CLIENT_TOKEN_CHARS)
}

/// The identifier a create answered, or the refusal for an answer that carried none: there would
/// be no handle a client could call that service with, and nothing for the stack to publish, so
/// that is a failed create rather than a created resource.
fn answered_identifier(
    answered: &Value,
    member: &str,
    operation: &str,
) -> Result<String, Refusal> {
    match reported_text(answered, member) {
        Some(identifier) => Ok(identifier),
        None => Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{operation} answered no {member}"),
        }),
    }
}

/// One registry's URI, addressed by the `RegistryId` that service minted.
fn registry_uri(registry_id: &str) -> String {
    format!("{REGISTRIES_URI}/{registry_id}")
}

/// The records collection of one registry, which a record's create is bound to.
fn records_uri(registry_id: &str) -> String {
    format!("{}/{RECORDS_SEGMENT}", registry_uri(registry_id))
}

/// One record's URI, addressed by the registry and the record the record's ARN names.
///
/// `RegistryIdentifier` and `RecordIdentifier` each accept the ARN or the bare id, and both are
/// `@httpLabel`s — a single path segment each — so the two BARE ids the ARN carries are what
/// address the record, an ARN's own `:` and `/` being no part of one segment.
fn record_uri(record_arn: &str) -> String {
    let (registry_id, record_id) = record_identity_of(record_arn);
    format!("{}/{record_id}", records_uri(registry_id))
}

/// The `RegistryId` one `RegistryIdentifier` names: the segment after the ARN's own
/// `registry/` path, and the identifier itself where it is already the bare id that model's
/// pattern admits.
fn registry_id_of(identifier: &str) -> &str {
    let after_path = identifier
        .split_once(&format!("{AGENT_REGISTRY_REGISTRY_PATH}/"))
        .map_or(identifier, |(_, rest)| rest);
    after_path
        .split_once('/')
        .map_or(after_path, |(registry_id, _)| registry_id)
}

/// The registry and the record one `RegistryRecordArn` names: its `registry/<id>` path, and the
/// `record/<id>` nested under it. An identifier carrying no record path names no record, so the
/// record id is the identifier itself — the bare form that model's `RecordIdentifier` admits.
fn record_identity_of(record_arn: &str) -> (&str, &str) {
    let record_id = record_arn
        .split_once(&format!("{AGENT_REGISTRY_RECORD_PATH}/"))
        .map_or(record_arn, |(_, record_id)| record_id);
    (registry_id_of(record_arn), record_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two identifiers a call on a record is addressed by, read off the forms this
    /// service's own `RegistryIdentifier` and `RecordIdentifier` admit: the ARN of a record,
    /// the ARN of a registry, and either one's bare id.
    #[test]
    fn an_identifier_is_read_down_to_the_ids_a_call_is_addressed_by() {
        let registry_arn = "arn:aws:agent-registry:us-east-1:000000000000:registry/abc123def456";
        let record_arn = format!("{registry_arn}/record/rec123456789");
        let cases: &[(&str, &str, &str)] = &[
            (registry_arn, "abc123def456", registry_arn),
            (&record_arn, "abc123def456", "rec123456789"),
            ("abc123def456", "abc123def456", "abc123def456"),
        ];
        for (identifier, registry_id, record_id) in cases {
            let read = record_identity_of(identifier);
            assert_eq!(
                read,
                (*registry_id, *record_id),
                "case {identifier:?}: expected ({registry_id:?}, {record_id:?}), got {read:?}"
            );
        }
    }

    /// A declared property reaches the member it travels as re-cased member by member, with the
    /// one boolean of either type read as the boolean that member takes however the template
    /// spelled it.
    #[test]
    fn a_declared_property_is_the_member_it_travels_as() {
        let cases: &[(&str, Value, Value)] = &[
            (
                "autoDetectionConfiguration",
                ::serde_json::json!({"Scope": "ACCOUNT", "Enabled": "true"}),
                ::serde_json::json!({"scope": "ACCOUNT", "enabled": true}),
            ),
            (
                "autoDetectionConfiguration",
                ::serde_json::json!({"Scope": "ORGANIZATION", "Enabled": false}),
                ::serde_json::json!({"scope": "ORGANIZATION", "enabled": false}),
            ),
            (
                "discoveryConfiguration",
                ::serde_json::json!({"AuthorizerType": "AWS_IAM"}),
                ::serde_json::json!({"authorizerType": "AWS_IAM"}),
            ),
            (
                "name",
                Value::String("catalog".to_string()),
                Value::String("catalog".to_string()),
            ),
        ];
        for (member, declared, expected) in cases {
            let built = declared_member(member, declared)
                .unwrap_or_else(|refusal| panic!("case {member:?}: refused as {refusal:?}"));
            assert_eq!(
                built, *expected,
                "case {member:?}: expected {expected:?}, got {built:?}"
            );
        }
    }
}
