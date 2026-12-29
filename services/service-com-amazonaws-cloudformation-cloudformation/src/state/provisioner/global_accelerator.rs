// SPDX-License-Identifier: CC0-1.0

//! The AWS GLOBAL ACCELERATOR resources a stack declares: the accelerator an
//! `AWS::GlobalAccelerator::Accelerator` declares, the listener an
//! `AWS::GlobalAccelerator::Listener` declares, the endpoint group an
//! `AWS::GlobalAccelerator::EndpointGroup` declares and the cross-account attachment an
//! `AWS::GlobalAccelerator::CrossAccountAttachment` declares — each created in Global
//! Accelerator itself and removed by that service's own delete.
//!
//! One file of [`super`]'s per-type arms and of its catalogue, dispatched to by its
//! `Provisioner::GlobalAccelerator` variant, which carries which of the four the
//! declaration is ([`Resource`]).
//!
//! ## Why the resources are really created
//!
//! `CreateAccelerator`, `CreateListener`, `CreateEndpointGroup` and
//! `CreateCrossAccountAttachment` each take NO identifier for the resource — a listener is
//! addressed by the `AcceleratorArn` it hangs off, an endpoint group by the `ListenerArn` —
//! and each answers the ARN Global Accelerator MINTED for it. That ARN is what the type's
//! `Ref` returns, the value of its own published ARN attribute, and the handle every later
//! call of that service takes (`DescribeAccelerator`, `ListListeners`,
//! `DescribeEndpointGroup`, `DescribeCrossAccountAttachment`, each one's delete and
//! update). So it is read off the create's own answer and becomes the resource's physical
//! id ([`super::super::template::identity_is_service_assigned`] names all four), replacing
//! the stand-in the naming rules computed. A stack that reported any of them as created
//! while nothing created it publishes an ARN that resolves to nothing: no accelerator to
//! add listeners to, no listener to read endpoint groups off, and no attachment to share
//! an endpoint through.
//!
//! ## The properties
//!
//! Every property of these four types is the member of the SAME name on the create it is
//! carried onto — Global Accelerator spells its own members in upper camel case, which is
//! how a resource type spells a property — so the evaluated property document IS the
//! request. Two things are added on the way out: the `@idempotencyToken` each create
//! requires and no type publishes a property for ([`idempotency_token`]), and, for the two
//! taggable types, the declaration's own `Tags` beside the ones CloudFormation propagates,
//! as the `[{Key, Value}]` list those creates take.
//!
//! "All property values in a template are strings", while the model types a port, a
//! threshold, a traffic dial percentage and the two switches as numbers and booleans — so
//! every member the owning model types as one of those is read in that spelling before the
//! request is sent ([`globalaccelerator_scalar`], through the one shared walk
//! [`modelled_declaration`]).
//!
//! A declared property no arm maps is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): an accelerator reported created without the static
//! addresses its declaration asked for is the shallow success these arms exist to avoid.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here judges a declared value: a port range that names no port, a protocol
//! outside the value set, a health-check interval that is neither of the two the service
//! accepts, an accelerator name outside its own character rules and an attachment name past
//! its length are each that service's own refusal — so a declaration outside one of them is
//! refused BY Global Accelerator, and that refusal is what fails the resource and rolls the
//! stack back rather than publishing an ARN for a resource nothing holds.
//!
//! ## Deleting an accelerator
//!
//! "If the value is set to true, an accelerator cannot be deleted. If set to false, the
//! accelerator can be deleted" (`Accelerator$Enabled`), so the delete of an accelerator is
//! the pair a client makes: `UpdateAccelerator` with `Enabled` false, then
//! `DeleteAccelerator` ([`delete_global_accelerator_resource`]). The listeners and endpoint
//! groups below it are removed first by the deployment's own reverse dependency order,
//! which is what `AssociatedListenerFoundException` and
//! `AssociatedEndpointGroupFoundException` would otherwise refuse.
//!
//! ## What has no arm here
//!
//! There is no UPDATE arm for any of the four: a changed declaration is reported as NOT
//! APPLIED ([`super::in_place_changes::Provisioner::update`]'s `Ok(None)`) until an arm
//! calls that service's own `UpdateAccelerator`, `UpdateListener`, `UpdateEndpointGroup` or
//! `UpdateCrossAccountAttachment`, rather than a stack reporting a change nothing made.

use super::*;

/// Which of the four Global Accelerator resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the four share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::GlobalAccelerator::Accelerator`.
    Accelerator,
    /// `AWS::GlobalAccelerator::Listener`.
    Listener,
    /// `AWS::GlobalAccelerator::EndpointGroup`.
    EndpointGroup,
    /// `AWS::GlobalAccelerator::CrossAccountAttachment`.
    CrossAccountAttachment,
}

/// The resource-type names of the four, which the registry of recognised types, the
/// return-value catalogue and this file's own dispatch each key an entry by.
///
/// The namespace segment is that service's own CloudFormation namespace
/// (`awsService.cloudFormationName: GlobalAccelerator`).
pub const GLOBALACCELERATOR_ACCELERATOR: &str = "AWS::GlobalAccelerator::Accelerator";
pub const GLOBALACCELERATOR_LISTENER: &str = "AWS::GlobalAccelerator::Listener";
pub const GLOBALACCELERATOR_ENDPOINT_GROUP: &str = "AWS::GlobalAccelerator::EndpointGroup";
pub const GLOBALACCELERATOR_CROSS_ACCOUNT_ATTACHMENT: &str =
    "AWS::GlobalAccelerator::CrossAccountAttachment";

/// Which of the four a resource type names, or `None` for a type this family holds no arm
/// for.
pub(crate) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        GLOBALACCELERATOR_ACCELERATOR => Some(Resource::Accelerator),
        GLOBALACCELERATOR_LISTENER => Some(Resource::Listener),
        GLOBALACCELERATOR_ENDPOINT_GROUP => Some(Resource::EndpointGroup),
        GLOBALACCELERATOR_CROSS_ACCOUNT_ATTACHMENT => Some(Resource::CrossAccountAttachment),
        _ => None,
    }
}

/// Global Accelerator's signing name, from its own model (`sigv4Name: globalaccelerator`,
/// which is also its `awsService.arnNamespace`), and the `X-Amz-Target` prefix its RPC wire
/// names the service by (the service shape `GlobalAccelerator_V20180706`). It speaks
/// `awsJson1_1`, so every call of this family rides that one in-process JSON-RPC wire.
const GLOBALACCELERATOR_SIGNING_NAME: &str = "globalaccelerator";
const GLOBALACCELERATOR_TARGET_PREFIX: &str = "GlobalAccelerator_V20180706";

/// The ARN namespace those identities carry, which is the same name. Global Accelerator is
/// a GLOBAL service and its ARNs carry no Region, which is why the stand-in forms built
/// from this one are region-less ([`GLOBALACCELERATOR_ARN_REGION`]).
pub const GLOBALACCELERATOR_ARN_NAMESPACE: &str = "globalaccelerator";
pub const GLOBALACCELERATOR_ARN_REGION: &str = "";

/// The operations these arms call, as Global Accelerator's own model names them.
const CREATE_ACCELERATOR: &str = "CreateAccelerator";
const DESCRIBE_ACCELERATOR: &str = "DescribeAccelerator";
const UPDATE_ACCELERATOR: &str = "UpdateAccelerator";
const DELETE_ACCELERATOR: &str = "DeleteAccelerator";
const CREATE_LISTENER: &str = "CreateListener";
const DESCRIBE_LISTENER: &str = "DescribeListener";
const DELETE_LISTENER: &str = "DeleteListener";
const CREATE_ENDPOINT_GROUP: &str = "CreateEndpointGroup";
const DESCRIBE_ENDPOINT_GROUP: &str = "DescribeEndpointGroup";
const DELETE_ENDPOINT_GROUP: &str = "DeleteEndpointGroup";
const CREATE_CROSS_ACCOUNT_ATTACHMENT: &str = "CreateCrossAccountAttachment";
const DESCRIBE_CROSS_ACCOUNT_ATTACHMENT: &str = "DescribeCrossAccountAttachment";
const DELETE_CROSS_ACCOUNT_ATTACHMENT: &str = "DeleteCrossAccountAttachment";

/// The error code that service answers for a resource of each kind it does not hold — each
/// one the modelled 404 of that kind's own read and delete — judged on the CODE and never on
/// a message carrying the request's own values.
const ACCELERATOR_NOT_FOUND: &str = "AcceleratorNotFoundException";
const LISTENER_NOT_FOUND: &str = "ListenerNotFoundException";
const ENDPOINT_GROUP_NOT_FOUND: &str = "EndpointGroupNotFoundException";
const ATTACHMENT_NOT_FOUND: &str = "AttachmentNotFoundException";

/// The member each create answers the record it made in, and the member of that record
/// carrying the ARN this service minted — which is also the member every later call on the
/// resource addresses it by.
const ACCELERATOR_RECORD: &str = "Accelerator";
const LISTENER_RECORD: &str = "Listener";
const ENDPOINT_GROUP_RECORD: &str = "EndpointGroup";
const ATTACHMENT_RECORD: &str = "CrossAccountAttachment";

/// The published `Fn::GetAtt` attribute names of the four types, each spelled as the member
/// Global Accelerator reports it under.
///
/// `Ipv4Addresses` and `Ipv6Addresses` are deliberately absent: each is a documented LIST
/// return value, and the attribute map is string-valued, so they are left uncarried exactly
/// as every other list-valued return value this catalogue does not hold is.
/// The published `Fn::GetAtt` attribute names of the four types, each spelled as the member
/// Global Accelerator reports it under.
///
/// `Ipv4Addresses` and `Ipv6Addresses` are documented LIST return values, so each is published
/// as the ONE value carrying the whole list ([`LIST_SEPARATOR`]), which is what lets a template
/// read an entry of it with `Fn::Select` ("for attributes that return a list, use Fn::Select")
/// and what lets an accelerator with no address of a family publish the EMPTY list rather than
/// no attribute at all ([`crate::state::template::published_list_attribute_names`] names them).
pub const ACCELERATOR_ARN_ATTRIBUTE: &str = "AcceleratorArn";
pub const DNS_NAME_ATTRIBUTE: &str = "DnsName";
pub const DUAL_STACK_DNS_NAME_ATTRIBUTE: &str = "DualStackDnsName";
pub const IPV4_ADDRESSES_ATTRIBUTE: &str = "Ipv4Addresses";
pub const IPV6_ADDRESSES_ATTRIBUTE: &str = "Ipv6Addresses";
pub const LISTENER_ARN_ATTRIBUTE: &str = "ListenerArn";
pub const ENDPOINT_GROUP_ARN_ATTRIBUTE: &str = "EndpointGroupArn";
pub const ATTACHMENT_ARN_ATTRIBUTE: &str = "AttachmentArn";

/// Every attribute each of the four types publishes, in the sorted order a resource's own
/// attribute map holds them in — the TYPE's half of the catalogue, read without a resource
/// ([`crate::state::template::published_attribute_names`]).
pub const ACCELERATOR_ATTRIBUTES: &[&str] = &[
    ACCELERATOR_ARN_ATTRIBUTE,
    DNS_NAME_ATTRIBUTE,
    DUAL_STACK_DNS_NAME_ATTRIBUTE,
    IPV4_ADDRESSES_ATTRIBUTE,
    IPV6_ADDRESSES_ATTRIBUTE,
];
pub const LISTENER_ATTRIBUTES: &[&str] = &[LISTENER_ARN_ATTRIBUTE];
pub const ENDPOINT_GROUP_ATTRIBUTES: &[&str] = &[ENDPOINT_GROUP_ARN_ATTRIBUTE];
pub const ATTACHMENT_ATTRIBUTES: &[&str] = &[ATTACHMENT_ARN_ATTRIBUTE];

/// Those of them that are LIST-valued, which is what says how a template reads an entry of one.
pub const ACCELERATOR_LIST_ATTRIBUTES: &[&str] =
    &[IPV4_ADDRESSES_ATTRIBUTE, IPV6_ADDRESSES_ATTRIBUTE];

/// The list-valued attributes one of these types publishes — the empty slice for a type with
/// none, and for a type outside this family.
pub(crate) fn list_attribute_names(resource_type: &str) -> &'static [&'static str] {
    match resource_of(resource_type) {
        Some(Resource::Accelerator) => ACCELERATOR_LIST_ATTRIBUTES,
        _ => &[],
    }
}

/// The attributes one of these types publishes, or `None` for a type outside this family.
pub(crate) fn attribute_names(resource_type: &str) -> Option<&'static [&'static str]> {
    Some(match resource_of(resource_type)? {
        Resource::Accelerator => ACCELERATOR_ATTRIBUTES,
        Resource::Listener => LISTENER_ATTRIBUTES,
        Resource::EndpointGroup => ENDPOINT_GROUP_ATTRIBUTES,
        Resource::CrossAccountAttachment => ATTACHMENT_ATTRIBUTES,
    })
}

/// The resource path each kind's ARN carries, as that service's own minting builds them:
/// `accelerator/<uuid>`, then `/listener/<id>` and `/endpoint-group/<id>` nested under it,
/// and `attachment/<uuid>` for an attachment.
pub const ACCELERATOR_ARN_PATH: &str = "accelerator";
pub const LISTENER_ARN_PATH: &str = "listener";
pub const ENDPOINT_GROUP_ARN_PATH: &str = "endpoint-group";
pub const ATTACHMENT_ARN_PATH: &str = "attachment";

/// The property that says whether an accelerator carries a second, dual-stack DNS name, and
/// the one value of it that means it does (`IpAddressType`'s own value set: `IPV4` or
/// `DUAL_STACK`). A dual-stack accelerator "also [has] a second DNS name,
/// `DualStackDnsName`" (`Accelerator$DnsName`), so that attribute is published for one and
/// for no other.
pub const IP_ADDRESS_TYPE_PROPERTY: &str = "IpAddressType";
pub const DUAL_STACK_IP_ADDRESS_TYPE: &str = "DUAL_STACK";

/// The member each create carries its `@idempotencyToken` in, and the member the two
/// taggable types' creates take their tag list in.
const IDEMPOTENCY_TOKEN_MEMBER: &str = "IdempotencyToken";
const TAGS_MEMBER: &str = "Tags";

/// The member `CreateAccelerator` reports the accelerator's static address sets in, and the
/// members of one such set: the address family it holds and the addresses themselves
/// (`IpSet$IpFamily`, `IpSet$IpAddresses`).
const IP_SETS_MEMBER: &str = "IpSets";
const IP_FAMILY_MEMBER: &str = "IpFamily";
const IP_ADDRESSES_MEMBER: &str = "IpAddresses";

/// The two address families an accelerator's sets are reported under
/// (`IpSet$IpFamily`: `IPv4` or `IPv6`).
const IPV4_FAMILY: &str = "IPv4";
const IPV6_FAMILY: &str = "IPv6";

/// What the ONE value a list-valued attribute is published as joins its entries with — the
/// same comma `Fn::Select` reads such an attribute's entries back on
/// ([`crate::state::template::published_list_attribute_names`]).
const LIST_SEPARATOR: &str = ",";

/// The member `UpdateAccelerator` takes the switch that makes an accelerator deletable in.
const ENABLED_MEMBER: &str = "Enabled";

/// How many characters the `@idempotencyToken` this family sends carries, inside that
/// member's own `@length` 0..255 (`IdempotencyToken`), which fixes no pattern.
const IDEMPOTENCY_TOKEN_CHARS: usize = 32;

/// Every property of each type these arms carry onto the owning API, so a declaration
/// stating one outside the set is REFUSED rather than reported as created without it.
///
/// Each set is that type's own published property set, and each entry is a member of the
/// same name on the create it reaches.
fn mapped_properties(resource_kind: Resource) -> &'static [&'static str] {
    match resource_kind {
        Resource::Accelerator => &[
            "Enabled",
            IP_ADDRESS_TYPE_PROPERTY,
            "IpAddresses",
            "Name",
            TAGS_MEMBER,
        ],
        Resource::Listener => &["AcceleratorArn", "ClientAffinity", "PortRanges", "Protocol"],
        Resource::EndpointGroup => &[
            "EndpointConfigurations",
            "EndpointGroupRegion",
            "HealthCheckIntervalSeconds",
            "HealthCheckPath",
            "HealthCheckPort",
            "HealthCheckProtocol",
            "ListenerArn",
            "PortOverrides",
            "ThresholdCount",
            "TrafficDialPercentage",
        ],
        Resource::CrossAccountAttachment => &["Name", "Principals", "Resources", TAGS_MEMBER],
    }
}

/// Create the Global Accelerator resource a declaration of one of the four types asks for,
/// so a client that deployed the stack reads it back through that service's own reads — and
/// can call `ListListeners`, `ListEndpointGroups` or `DescribeCrossAccountAttachment` with
/// the ARN the stack published — rather than being told the resource does not exist.
///
/// The declaration IS the request, member for member, with the tags CloudFormation gives
/// the resource beside the declaration's own for the two types whose create takes a tag
/// list, and the `@idempotencyToken` CloudFormation supplies.
///
/// The identity is Global Accelerator's: the ARN it answered becomes this resource's
/// physical id and the value of the type's own ARN attribute, and the DNS names an
/// accelerator announces are read off that same answer rather than computed here.
pub(super) async fn create_global_accelerator_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, mapped_properties(resource_kind))?;
    let mut request = declared_request(resource, resource_kind);
    if takes_tags(resource_kind) {
        let tags = tags_of(&resource.properties, propagated);
        if !tags.is_empty() {
            request.insert(TAGS_MEMBER.to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
        }
    }
    request.insert(
        IDEMPOTENCY_TOKEN_MEMBER.to_string(),
        Value::String(idempotency_token(resource)),
    );
    let answered = call_globalaccelerator(
        ctx,
        region,
        create_operation(resource_kind),
        &Value::Object(request),
    )
    .await?;
    let record = answered
        .get(record_member(resource_kind))
        .cloned()
        .unwrap_or(Value::Null);
    let Some(arn) = reported_text(&record, handle_member(resource_kind)) else {
        // The create answered 2xx without the ARN its output models. Nothing addresses one
        // of these resources by an identity nothing minted, so this is reported as a
        // failure rather than recorded with a physical id this module invented.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "{} answered no {}",
                create_operation(resource_kind),
                handle_member(resource_kind)
            ),
        });
    };
    let mut attributes = BTreeMap::new();
    attributes.insert(handle_member(resource_kind).to_string(), arn.clone());
    if resource_kind == Resource::Accelerator {
        // Both DNS names are values only that service produces, so each is read off its own
        // answer; a `DualStackDnsName` it reports no value for is not an attribute the
        // accelerator has, which is the case for every accelerator that is not dual-stack.
        for (attribute, reported) in reported_attributes(
            &record,
            &[
                (DNS_NAME_ATTRIBUTE, DNS_NAME_ATTRIBUTE),
                (DUAL_STACK_DNS_NAME_ATTRIBUTE, DUAL_STACK_DNS_NAME_ATTRIBUTE),
            ],
        ) {
            attributes.insert(attribute, reported);
        }
        // ...and the static addresses that service allocated, each family's set published as
        // the one value carrying the whole list. A family the accelerator holds no set for
        // publishes the EMPTY list, which is a value it HAS.
        for (attribute, family) in [
            (IPV4_ADDRESSES_ATTRIBUTE, IPV4_FAMILY),
            (IPV6_ADDRESSES_ATTRIBUTE, IPV6_FAMILY),
        ] {
            attributes.insert(attribute.to_string(), reported_addresses(&record, family));
        }
    }
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Remove the Global Accelerator resource a stack created, by the ARN it was created under
/// — this resource's physical id.
///
/// An accelerator is DISABLED first, because "if the value is set to true, an accelerator
/// cannot be deleted": that is the pair a client makes, and the one
/// `UpdateAccelerator`/`DeleteAccelerator` sequence this emulator's own delete refuses
/// without. A resource that service no longer holds (its modelled 404) is already in the
/// state the delete asks for, judged on the CODE and never on a message carrying the
/// request's own values.
pub(super) async fn delete_global_accelerator_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    if resource_kind == Resource::Accelerator {
        let mut disable = handle_request(resource_kind, physical_resource_id);
        disable.insert(ENABLED_MEMBER.to_string(), Value::Bool(false));
        match call_globalaccelerator(ctx, region, UPDATE_ACCELERATOR, &Value::Object(disable)).await
        {
            Ok(_) => {}
            // One that service no longer holds has nothing left to disable, and the delete
            // below answers the same way.
            Err(refusal) if refusal.code == ACCELERATOR_NOT_FOUND => return Ok(()),
            Err(refusal) => return Err(refusal),
        }
    }
    let request = handle_request(resource_kind, physical_resource_id);
    match call_globalaccelerator(
        ctx,
        region,
        delete_operation(resource_kind),
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == not_found_code(resource_kind) => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as Global Accelerator reports it, for drift detection: that
/// service's own read of the resource, by the ARN the stack published, projected onto the
/// property names the type declares those members as.
///
/// One it no longer holds was deleted, which for a READ is what
/// [`Provisioner::actual_configuration`] reports as `DELETED`.
///
/// A property that identifies the resource's PARENT (a listener's `AcceleratorArn`, an
/// endpoint group's `ListenerArn`) is not among them: neither read reports it, and a
/// property the actual document does not carry is not evidence of anything
/// ([`super::drift`]). Neither are the two taggable types' `Tags`: this family calls no
/// tag read, so a tag set is never read as drift rather than compared against one it
/// cannot see.
pub(super) async fn describe_global_accelerator_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = handle_request(resource_kind, physical_resource_id);
    let answered = match call_globalaccelerator(
        ctx,
        region,
        read_operation(resource_kind),
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == not_found_code(resource_kind) => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let record = answered
        .get(record_member(resource_kind))
        .cloned()
        .unwrap_or(Value::Null);
    Ok(Some(reported_as_properties(
        &record,
        reported_properties(resource_kind),
    )))
}

/// The addresses of one FAMILY out of the accelerator record that service answered, as the ONE
/// value a list-valued attribute is published as: the set's own addresses joined, and the
/// EMPTY value for a family the accelerator holds no set for.
fn reported_addresses(record: &Value, family: &str) -> String {
    record
        .get(IP_SETS_MEMBER)
        .and_then(Value::as_array)
        .map(|sets| {
            sets.iter()
                .filter(|set| reported_text(set, IP_FAMILY_MEMBER).as_deref() == Some(family))
                .filter_map(|set| set.get(IP_ADDRESSES_MEMBER).and_then(Value::as_array))
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<&str>>()
                .join(LIST_SEPARATOR)
        })
        .unwrap_or_default()
}

/// The declaration as the owning call takes it: every property of the type but its tags,
/// under the member of the same name, each value read in the spelling the model types that
/// member as.
///
/// The tag set is left out here: it is merged with the tags CloudFormation propagates and
/// carried as the list each taggable create takes
/// ([`create_global_accelerator_resource`]).
fn declared_request(resource: &StoredResource, resource_kind: Resource) -> Map<String, Value> {
    let mut request = Map::new();
    let Some(properties) = resource.properties.as_object() else {
        return request;
    };
    for property in mapped_properties(resource_kind) {
        if *property == TAGS_MEMBER {
            continue;
        }
        let Some(value) = properties.get(*property) else {
            continue;
        };
        request.insert(
            (*property).to_string(),
            modelled_declaration(property, value, &globalaccelerator_scalar),
        );
    }
    request
}

/// What Global Accelerator's own model types one member of these calls as, where that is not
/// text.
///
/// Source: that service's own shapes — `PortNumber`, `HealthCheckPort`,
/// `HealthCheckIntervalSeconds`, `ThresholdCount` and `EndpointWeight` are integers,
/// `TrafficDialPercentage` is a float, and `GenericBoolean` carries the two switches
/// (`smithy_query(query="shape", shape="PortRange,PortOverride,EndpointConfiguration")` and
/// each create's own input).
fn globalaccelerator_scalar(member: &str) -> ModelledScalar {
    match member {
        "FromPort" | "ToPort" | "ListenerPort" | "EndpointPort" | "HealthCheckPort"
        | "HealthCheckIntervalSeconds" | "ThresholdCount" | "Weight"
        | "TrafficDialPercentage" => ModelledScalar::Number,
        "Enabled" | "ClientIPPreservationEnabled" => ModelledScalar::Boolean,
        _ => ModelledScalar::AsWritten,
    }
}

/// Whether this kind's create takes a tag list of its own: the accelerator's and the
/// attachment's do (`CreateAccelerator$Tags`, `CreateCrossAccountAttachment$Tags`), and
/// neither a listener's nor an endpoint group's does — those types publish no `Tags`
/// property at all.
fn takes_tags(resource_kind: Resource) -> bool {
    matches!(
        resource_kind,
        Resource::Accelerator | Resource::CrossAccountAttachment
    )
}

/// The `@idempotencyToken` a create of this family carries: [`IDEMPOTENCY_TOKEN_CHARS`]
/// characters derived from the resource's own computed physical id, which is a function of
/// the stack and the resource's logical id — so a retried deployment of the same
/// declaration asks for the resource the first attempt made instead of a second one.
fn idempotency_token(resource: &StoredResource) -> String {
    crate::state::stable_identifier_digits(
        &resource.physical_resource_id,
        IDEMPOTENCY_TOKEN_CHARS,
    )
}

/// The request one addressed call of this family carries: the one member that names the
/// resource, holding the ARN that service minted.
fn handle_request(resource_kind: Resource, arn: &str) -> Map<String, Value> {
    let mut request = Map::new();
    request.insert(
        handle_member(resource_kind).to_string(),
        Value::String(arn.to_string()),
    );
    request
}

/// The member every call on one resource of this kind addresses it by, which is also the
/// member of the record its create answers that carries the minted ARN and the name of the
/// type's own published ARN attribute.
fn handle_member(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Accelerator => ACCELERATOR_ARN_ATTRIBUTE,
        Resource::Listener => LISTENER_ARN_ATTRIBUTE,
        Resource::EndpointGroup => ENDPOINT_GROUP_ARN_ATTRIBUTE,
        Resource::CrossAccountAttachment => ATTACHMENT_ARN_ATTRIBUTE,
    }
}

/// The member a create and a read of this kind wrap the resource's record in.
fn record_member(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Accelerator => ACCELERATOR_RECORD,
        Resource::Listener => LISTENER_RECORD,
        Resource::EndpointGroup => ENDPOINT_GROUP_RECORD,
        Resource::CrossAccountAttachment => ATTACHMENT_RECORD,
    }
}

/// The create, the read and the delete each kind is served by.
fn create_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Accelerator => CREATE_ACCELERATOR,
        Resource::Listener => CREATE_LISTENER,
        Resource::EndpointGroup => CREATE_ENDPOINT_GROUP,
        Resource::CrossAccountAttachment => CREATE_CROSS_ACCOUNT_ATTACHMENT,
    }
}

fn read_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Accelerator => DESCRIBE_ACCELERATOR,
        Resource::Listener => DESCRIBE_LISTENER,
        Resource::EndpointGroup => DESCRIBE_ENDPOINT_GROUP,
        Resource::CrossAccountAttachment => DESCRIBE_CROSS_ACCOUNT_ATTACHMENT,
    }
}

fn delete_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Accelerator => DELETE_ACCELERATOR,
        Resource::Listener => DELETE_LISTENER,
        Resource::EndpointGroup => DELETE_ENDPOINT_GROUP,
        Resource::CrossAccountAttachment => DELETE_CROSS_ACCOUNT_ATTACHMENT,
    }
}

/// The code that service answers for a resource of this kind it does not hold.
fn not_found_code(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Accelerator => ACCELERATOR_NOT_FOUND,
        Resource::Listener => LISTENER_NOT_FOUND,
        Resource::EndpointGroup => ENDPOINT_GROUP_NOT_FOUND,
        Resource::CrossAccountAttachment => ATTACHMENT_NOT_FOUND,
    }
}

/// Which of each type's properties that service's own read reports, as
/// `(property, member)` — every one is spelled identically on both sides.
fn reported_properties(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Accelerator => &[
            ("Enabled", "Enabled"),
            (IP_ADDRESS_TYPE_PROPERTY, IP_ADDRESS_TYPE_PROPERTY),
            ("Name", "Name"),
        ],
        Resource::Listener => &[
            ("ClientAffinity", "ClientAffinity"),
            ("PortRanges", "PortRanges"),
            ("Protocol", "Protocol"),
        ],
        Resource::EndpointGroup => &[
            ("EndpointGroupRegion", "EndpointGroupRegion"),
            ("HealthCheckIntervalSeconds", "HealthCheckIntervalSeconds"),
            ("HealthCheckPath", "HealthCheckPath"),
            ("HealthCheckPort", "HealthCheckPort"),
            ("HealthCheckProtocol", "HealthCheckProtocol"),
            ("PortOverrides", "PortOverrides"),
            ("ThresholdCount", "ThresholdCount"),
            ("TrafficDialPercentage", "TrafficDialPercentage"),
        ],
        Resource::CrossAccountAttachment => &[
            ("Name", "Name"),
            ("Principals", "Principals"),
            ("Resources", "Resources"),
        ],
    }
}

/// Call one Global Accelerator operation in process over the awsJson1_1 wire its model
/// declares, naming the operation so a refusal is reported the way that service's own SDK
/// raises it.
async fn call_globalaccelerator(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    crate::state::provisioning::call_json_rpc_named(
        ctx,
        GLOBALACCELERATOR_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{GLOBALACCELERATOR_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}
