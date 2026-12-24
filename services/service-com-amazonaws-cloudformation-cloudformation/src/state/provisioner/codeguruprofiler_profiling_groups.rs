// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon CodeGuru Profiler's own control plane: the
//! profiling group an `AWS::CodeGuruProfiler::ProfilingGroup` declares. One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`.
//!
//! ## Why the resource is really created
//!
//! `CreateProfilingGroup` takes the group's NAME, the compute platform its profiled application
//! runs on, the agent orchestration the group starts under and the group's tags, and answers the
//! `ProfilingGroupDescription` that service recorded — the ARN it identifies the group by among
//! it. A stack that reported the resource created while nothing created it would publish a name
//! and an ARN resolving to nothing: no group for that service's own `DescribeProfilingGroup` to
//! read, no tag set for its `ListTagsForResource` to answer and nothing for a profiling agent to
//! report into.
//!
//! The identity is the DECLARATION's: "Ref returns the profiling group name", which is the
//! `profilingGroupName` every later call of that service on a group binds as its URI label, so
//! the name CloudFormation's naming rules settled on is the resource's physical id and nothing
//! about it is that service's to mint. The one value that service decides is the ARN, read off
//! the create's own answer rather than recomputed here
//! ([`template::CODEGURUPROFILER_PROFILING_GROUP_ARN_ATTRIBUTE`]).
//!
//! ## The properties
//!
//! `ProfilingGroupName` IS the name the resource is created under, `ComputePlatform` the
//! `computePlatform` member of that create and `Tags` the `TagsMap` of its own `tags` member
//! ([`tags_as_map`]). The two properties beside them are resources of the group in that service
//! rather than members of its create, so each is applied by its own call after it:
//! `AgentPermissions` is the principals `PutPermission` grants the `agentPermissions` action
//! group, and `AnomalyDetectionNotificationConfiguration` the channels
//! `AddNotificationChannels` adds.
//!
//! A declared property no arm carries is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): a group reported created without the permissions or the
//! channels its declaration asked for is the shallow success this arm exists to avoid.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value against that service's own rules: a name outside the
//! spelling `ProfilingGroupName` admits, a name already taken in the account, a tag set past
//! that service's published limits and a principal it does not grant to are each refused BY that
//! service, and that refusal is what fails the resource and rolls the stack back — which is what
//! a client calling it directly would see. The one value judged BEFORE the call is the compute
//! platform, which the resource provider's own model validation holds to the set the type's
//! schema publishes ([`crate::state::provisioning`]'s model-validation stage), so a value
//! outside it fails the resource with the schema validator's sentence and nothing is asked of
//! that service at all.

use super::*;

/// Amazon CodeGuru Profiler's signing name, from its own model (`sigv4Name:
/// codeguru-profiler`, which is also its `awsService.arnNamespace`). It speaks `restJson1`, so
/// its calls ride on [`call_rest_json_named`], each on the URI its own operation's `@http`
/// binding declares, naming the operation so a refusal is reported the way that service's own
/// SDK raises it.
pub(super) const CODEGURUPROFILER_SIGNING_NAME: &str = "codeguru-profiler";

/// The collection `CreateProfilingGroup` is bound to (`POST /profilingGroups`). ONE group is
/// addressed under it by its own name (`GET`/`PUT`/`DELETE /profilingGroups/{profilingGroupName}`),
/// its resource-based policy under that group's own `policy/{actionGroup}` sub-resource and its
/// notification configuration under `notificationConfiguration`; the tag plane addresses one by
/// the ARN that service minted, under its own collection (`/tags/{resourceArn}`).
const PROFILING_GROUPS_URI: &str = "/profilingGroups";
const POLICY_SEGMENT: &str = "policy";
const NOTIFICATION_CONFIGURATION_SEGMENT: &str = "notificationConfiguration";

/// The operations this module calls, as that service's own model names them.
const CREATE_PROFILING_GROUP: &str = "CreateProfilingGroup";
const DESCRIBE_PROFILING_GROUP: &str = "DescribeProfilingGroup";
const DELETE_PROFILING_GROUP: &str = "DeleteProfilingGroup";
const PUT_PERMISSION: &str = "PutPermission";
const ADD_NOTIFICATION_CHANNELS: &str = "AddNotificationChannels";

/// The error code Amazon CodeGuru Profiler answers for a profiling group it does not hold — the
/// modelled 404 of its read and its delete — judged on the CODE and never on a message carrying
/// the request's own values.
const PROFILER_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The members `CreateProfilingGroup` takes the group's identity and its compute platform as,
/// and the member its tags travel in.
const PROFILING_GROUP_NAME_MEMBER: &str = "profilingGroupName";
const COMPUTE_PLATFORM_MEMBER: &str = "computePlatform";
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` `CreateProfilingGroup` requires, bound to its query string
/// (`clientToken`, a `ClientToken`: `@length(min: 1, max: 64)` with pattern `^[\w-]+$`), and how
/// many characters the token this provisioner sends carries.
///
/// It is DERIVED from the resource's own computed physical id — a function of the stack and the
/// resource's logical id — so a retry of the same deployment of the same declaration asks for
/// the group that create already stored ("prevent the accidental creation of duplicate profiling
/// groups if there are failures and retries") rather than conflicting with it. Derived rather
/// than sent as that id: a group name admits 255 characters while the token admits 64.
const CLIENT_TOKEN_PARAMETER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The member the created group's ARN is answered in, which is also the handle that service's own
/// tagging calls address a group by (`ProfilingGroupDescription$arn`).
const PROFILING_GROUP_ARN_MEMBER: &str = "arn";

/// The declared properties this layer applies: the group's own name, the platform it profiles,
/// the principals its agent-permissions action group grants and the channels it notifies, beside
/// the tags the group carries.
const PROFILING_GROUP_PROPERTIES: &[&str] = &[
    PROFILING_GROUP_NAME_PROPERTY,
    COMPUTE_PLATFORM_PROPERTY,
    AGENT_PERMISSIONS_PROPERTY,
    ANOMALY_DETECTION_NOTIFICATION_CONFIGURATION_PROPERTY,
    "Tags",
];

/// The properties that type publishes, as a template spells them.
///
/// Visible to the rest of this service's state because the model-validation stage holds the
/// declared compute platform to the set the type's schema publishes for it, and the replacement
/// catalogue records that a group cannot take a new one while it goes on existing.
pub(in crate::state) const PROFILING_GROUP_NAME_PROPERTY: &str = "ProfilingGroupName";
pub(in crate::state) const COMPUTE_PLATFORM_PROPERTY: &str = "ComputePlatform";
const AGENT_PERMISSIONS_PROPERTY: &str = "AgentPermissions";
const ANOMALY_DETECTION_NOTIFICATION_CONFIGURATION_PROPERTY: &str =
    "AnomalyDetectionNotificationConfiguration";

/// The member `AgentPermissions` states the principals under, and the member `PutPermission`
/// takes them as.
const PRINCIPALS_PROPERTY: &str = "Principals";
const PRINCIPALS_MEMBER: &str = "principals";

/// The one action group `PutPermission` grants a profiling group's permissions for, as that
/// service's `ActionGroup` enumerates it: `agentPermissions`, which covers the agent-facing
/// operations ("grants permission to the actions required for an application to send profiling
/// data").
const AGENT_PERMISSIONS_ACTION_GROUP: &str = "agentPermissions";

/// The member `AnomalyDetectionNotificationConfiguration` states the channels under, and the
/// member `AddNotificationChannels` takes them as, beside the two members of ONE channel as
/// `(the member that call takes, the property the type publishes)` pairs — the order
/// [`reported_as_properties`] renames a document's keys in (`Channel$id`/`Channel$uri` against
/// the type's `ChannelId`/`ChannelUri`).
const CHANNELS_PROPERTY: &str = "Channels";
const CHANNELS_MEMBER: &str = "channels";
const CHANNEL_MEMBERS: &[(&str, &str)] = &[("id", "ChannelId"), ("uri", "ChannelUri")];

/// The member one `Channel` carries the events it publishes in, and the ONE value that list may
/// hold: `Channel$eventPublishers` is REQUIRED and `@length(min: 1, max: 1)`, while
/// `EventPublisher` declares a single value ("Anomaly detection is the only event publisher in
/// Profiler"). The type publishes no property for it, so a channel the stack adds carries that
/// one publisher — there is no other list the call would take.
const EVENT_PUBLISHERS_MEMBER: &str = "eventPublishers";
const ANOMALY_DETECTION_PUBLISHER: &str = "AnomalyDetection";

/// Create the profiling group an `AWS::CodeGuruProfiler::ProfilingGroup` declares, so a client
/// that deployed the stack finds the group in Amazon CodeGuru Profiler's own
/// `DescribeProfilingGroup` and `ListProfilingGroups` — and can read its tags back off the ARN
/// the stack published — rather than reading nothing back for it.
///
/// The group is recorded in the service that OWNS it, so everything about it is that service's to
/// decide: a name already taken in the account is its conflict, a tag set past its published
/// limits its refusal, and either fails the resource and rolls the stack back rather than
/// publishing a name for a group nothing holds.
///
/// The ARN comes back off that create's own answer and is the resource's one published
/// attribute; the physical id stays the name the declaration asked for, which is what every call
/// of that service on the group takes.
pub(super) async fn create_codeguruprofiler_profiling_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, PROFILING_GROUP_PROPERTIES)?;
    let name = resource.physical_resource_id.clone();
    let mut request = Map::new();
    request.insert(
        PROFILING_GROUP_NAME_MEMBER.to_string(),
        Value::String(name.clone()),
    );
    if let Some(platform) = resource.properties.get(COMPUTE_PLATFORM_PROPERTY) {
        request.insert(COMPUTE_PLATFORM_MEMBER.to_string(), platform.clone());
    }
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    let answered = call_rest_json_named(
        ctx,
        CODEGURUPROFILER_SIGNING_NAME,
        region,
        CREATE_PROFILING_GROUP,
        "POST",
        &format!(
            "{PROFILING_GROUPS_URI}?{CLIENT_TOKEN_PARAMETER}={}",
            percent_encoded(&client_token(resource))
        ),
        Some(&Value::Object(request)),
    )
    .await?;
    // The create answers the group's own description as its payload, so the ARN that service
    // identifies the group by is read straight off it.
    let Some(arn) = reported_text(&answered, PROFILING_GROUP_ARN_MEMBER) else {
        // Nothing addresses a group's tags by an ARN nothing answered, so this is reported as a
        // failure rather than recorded as a resource publishing an ARN this module invented.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{CREATE_PROFILING_GROUP} answered no {PROFILING_GROUP_ARN_MEMBER}"),
        });
    };
    grant_agent_permissions(ctx, region, &name, &resource.properties).await?;
    add_notification_channels(ctx, region, &name, &resource.properties).await?;
    let mut attributes = BTreeMap::new();
    attributes.insert(
        template::CODEGURUPROFILER_PROFILING_GROUP_ARN_ATTRIBUTE.to_string(),
        arn,
    );
    Ok(Created {
        // The identity is the declaration's own name, which the naming rules already computed.
        physical_resource_id: None,
        attributes,
    })
}

/// Delete the profiling group a stack created, by the name it was created under — this
/// resource's physical id. A group that service no longer holds (its modelled 404) is already in
/// the state the delete asks for.
pub(super) async fn delete_codeguruprofiler_profiling_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        CODEGURUPROFILER_SIGNING_NAME,
        region,
        DELETE_PROFILING_GROUP,
        "DELETE",
        &profiling_group_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == PROFILER_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The group's configuration as Amazon CodeGuru Profiler reports it, for drift detection: that
/// service's own `DescribeProfilingGroup`, addressed by the name that is this resource's physical
/// id. A group it no longer holds was deleted, which for a READ is what
/// [`Provisioner::actual_configuration`] reports as `DELETED`.
///
/// The members it reports under the names this type declares are the group's own name and the
/// platform it profiles; a property that read does not carry is not evidence of anything
/// ([`super::drift`]), which is why the permissions, the channels and the tags — none of which
/// a group's description answers — are not read as drift.
pub(super) async fn describe_codeguruprofiler_profiling_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let described = match call_rest_json_named(
        ctx,
        CODEGURUPROFILER_SIGNING_NAME,
        region,
        DESCRIBE_PROFILING_GROUP,
        "GET",
        &profiling_group_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(described) => described,
        Err(refusal) if refusal.code == PROFILER_RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    Ok(Some(reported_as_properties(
        &described,
        &[
            (PROFILING_GROUP_NAME_PROPERTY, "name"),
            (COMPUTE_PLATFORM_PROPERTY, COMPUTE_PLATFORM_MEMBER),
        ],
    )))
}

/// Grant the principals a declaration's `AgentPermissions` states the agent-permissions action
/// group of the group just created, through that service's own `PutPermission` — the one call
/// that writes a profiling group's resource-based policy ("if a profiling group doesn't have a
/// resource-based policy, one is created for it").
///
/// A declaration stating no such property grants nothing: a new group has no policy at all, which
/// is the state that property's absence asks for. A refusal is that service's own and fails the
/// resource, so a group is never reported created carrying permissions nothing granted.
async fn grant_agent_permissions(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    properties: &Value,
) -> Result<(), Refusal> {
    let Some(principals) = properties
        .get(AGENT_PERMISSIONS_PROPERTY)
        .and_then(|declared| declared.get(PRINCIPALS_PROPERTY))
    else {
        return Ok(());
    };
    let mut request = Map::new();
    request.insert(PRINCIPALS_MEMBER.to_string(), principals.clone());
    call_rest_json_named(
        ctx,
        CODEGURUPROFILER_SIGNING_NAME,
        region,
        PUT_PERMISSION,
        "PUT",
        &format!(
            "{}/{POLICY_SEGMENT}/{AGENT_PERMISSIONS_ACTION_GROUP}",
            profiling_group_uri(name)
        ),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(())
}

/// Add the channels a declaration's `AnomalyDetectionNotificationConfiguration` states to the
/// group just created, through that service's own `AddNotificationChannels`.
///
/// Each declared channel is the `Channel` that call takes once its members are spelled the way
/// that model spells them ([`CHANNEL_MEMBERS`]); a declaration stating no channels notifies
/// nobody, which is the state a new group is already in. A refusal — a channel URI that service
/// will not notify, or more channels than a group may carry — is that service's own and fails the
/// resource.
async fn add_notification_channels(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    properties: &Value,
) -> Result<(), Refusal> {
    let Some(Value::Array(declared)) = properties
        .get(ANOMALY_DETECTION_NOTIFICATION_CONFIGURATION_PROPERTY)
        .and_then(|declared| declared.get(CHANNELS_PROPERTY))
    else {
        return Ok(());
    };
    if declared.is_empty() {
        return Ok(());
    }
    let channels: Vec<Value> = declared
        .iter()
        .map(|channel| {
            let mut members = match reported_as_properties(channel, CHANNEL_MEMBERS) {
                Value::Object(members) => members,
                // [`reported_as_properties`] answers an object; this arm keeps the mapping total
                // rather than indexing into a value it did not produce.
                _ => Map::new(),
            };
            members.insert(
                EVENT_PUBLISHERS_MEMBER.to_string(),
                Value::Array(vec![Value::String(ANOMALY_DETECTION_PUBLISHER.to_string())]),
            );
            Value::Object(members)
        })
        .collect();
    let mut request = Map::new();
    request.insert(CHANNELS_MEMBER.to_string(), Value::Array(channels));
    call_rest_json_named(
        ctx,
        CODEGURUPROFILER_SIGNING_NAME,
        region,
        ADD_NOTIFICATION_CHANNELS,
        "POST",
        &format!(
            "{}/{NOTIFICATION_CONFIGURATION_SEGMENT}",
            profiling_group_uri(name)
        ),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(())
}

/// The URI one profiling group is addressed at: the collection, then the group's own name as a
/// single path segment ([`percent_encoded`]) so a name reaches that operation's `@httpLabel` as
/// ONE value rather than as extra URI structure.
fn profiling_group_uri(name: &str) -> String {
    format!("{PROFILING_GROUPS_URI}/{}", percent_encoded(name))
}

/// The `@idempotencyToken` the CREATE of this resource carries: [`CLIENT_TOKEN_CHARS`]
/// characters derived from the resource's own computed physical id, which is a function of the
/// stack and the resource's logical id — so the same declaration of the same stack asks for the
/// same profiling group rather than conflicting with the one it already created.
fn client_token(resource: &StoredResource) -> String {
    crate::state::stable_identifier_digits(&resource.physical_resource_id, CLIENT_TOKEN_CHARS)
}
