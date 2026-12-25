// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arm of Amazon EC2's INSTANCE CONNECT ENDPOINT: the endpoint an
//! `AWS::EC2::InstanceConnectEndpoint` declares, which lets a client "connect to an instance
//! without requiring the instance to have a public IPv4 address". One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`.
//!
//! `CreateInstanceConnectEndpoint` makes it in the subnet the declaration names, Amazon EC2
//! MINTS the `eice-…` id every later call on one takes — which is what this type's `Ref`
//! returns, so that id is the resource's physical id and
//! [`super::super::template::identity_is_service_assigned`] names the type —
//! `DescribeInstanceConnectEndpoints` reports it and `DeleteInstanceConnectEndpoint` takes it
//! away.
//!
//! ## What travels onto the call
//!
//! Every property of the type is a member of that create under the name of the same spelling,
//! in the form Amazon EC2's query protocol gives it: a list is indexed from 1 directly under
//! the member's name, and the security groups travel under the singular `SecurityGroupId.N`
//! that member's own `@xmlName` fixes. A property outside that catalogue is REFUSED rather
//! than dropped ([`refuse_unmapped_properties`]), so a stack never reports an endpoint
//! configured differently from its declaration.
//!
//! The tags CloudFormation gives the endpoint ride on the create itself, as that call's own
//! `TagSpecifications` member under the resource type EC2 tags one of these under.
//!
//! ## The span the create opens
//!
//! "The endpoint is created in the `create-in-progress` state" — a non-terminal
//! `Ec2InstanceConnectEndpointState` — and Amazon EC2 reports it `create-complete` once the
//! network interface behind it is up, so the resource's creation is held open until that
//! service reports it there ([`instance_connect_endpoint_readiness`]) and the values the type
//! publishes are read off the endpoint again once it is
//! ([`instance_connect_endpoint_ready_attributes`]). The delete is the mirror: it leaves the
//! endpoint `delete-in-progress` and that service goes on reporting it until the take-down is
//! through ([`instance_connect_endpoint_removal`]), which is what keeps a teardown from
//! deleting the subnet the endpoint still sits in.

use super::*;

// The one wording of what a provider reports for a resource that did not reach the state its
// owning service serves it from, held beside the wait it ends
// ([`super::lifecycle_progress`]) so no arm words that report differently.
use super::lifecycle_progress::unstabilised_reason;

/// `AWS::EC2::InstanceConnectEndpoint`: the EC2 Instance Connect Endpoint
/// `CreateInstanceConnectEndpoint` makes. "Ref returns the ID of the EC2 Instance Connect
/// Endpoint", which is the `eice-…` id that service mints.
pub(crate) const EC2_INSTANCE_CONNECT_ENDPOINT: &str = "AWS::EC2::InstanceConnectEndpoint";

/// Every property the type publishes, which is what a declaration may state: the subnet the
/// endpoint is placed in, whether the client's own address is preserved, the security groups
/// it is associated with, the caller's idempotency token and the tags it carries.
const INSTANCE_CONNECT_ENDPOINT_PROPERTIES: &[&str] = &[
    CLIENT_TOKEN_PROPERTY,
    "PreserveClientIp",
    "SecurityGroupIds",
    "SubnetId",
    TAGS_PROPERTY,
];

/// The properties that are SCALAR members of `CreateInstanceConnectEndpoint`, each under the
/// member of the same name.
const INSTANCE_CONNECT_ENDPOINT_SCALARS: &[&str] = &["PreserveClientIp", "SubnetId"];

/// The one LIST member of that call, as `(property, wire member)`: the security groups travel
/// under the singular name that member's own `@xmlName` (`SecurityGroupId`) fixes, indexed
/// from 1 as Amazon EC2's query protocol carries a list.
const INSTANCE_CONNECT_ENDPOINT_LISTS: &[(&str, &str)] = &[("SecurityGroupIds", "SecurityGroupId")];

/// The property that carries the caller's own idempotency token, which is a member of that
/// create ("unique, case-sensitive identifier that you provide to ensure the idempotency of
/// the request") and the one property of this type that is not part of the endpoint's
/// configuration.
const CLIENT_TOKEN_PROPERTY: &str = "ClientToken";

/// How many characters the token a declaration states none carries
/// ([`client_token`]).
const CLIENT_TOKEN_CHARS: usize = 32;

/// The property the type publishes its tag set as, and the `ResourceType` a
/// `TagSpecification` of this create may name
/// (`smithy_query(query="shape", shape="ResourceType")` lists `instance-connect-endpoint`).
const TAGS_PROPERTY: &str = "Tags";
const INSTANCE_CONNECT_ENDPOINT_RESOURCE_TYPE: &str = "instance-connect-endpoint";

/// The error code Amazon EC2 answers for an endpoint this account does not hold, which a
/// delete, a removal read and a drift read all judge "already gone" on — the CODE, never a
/// message, which carries the request's own id.
const INVALID_INSTANCE_CONNECT_ENDPOINT_ID_NOT_FOUND: &str =
    "InvalidInstanceConnectEndpointId.NotFound";

/// The `Ec2InstanceConnectEndpointState` members this module branches on, as that enum spells
/// them (`smithy_query(query="shape", shape="Ec2InstanceConnectEndpointState")`): the state a
/// create leaves the endpoint in, the one it reaches when it is up, the one nothing brings it
/// out of, and the two of a take-down.
const STATE_CREATE_IN_PROGRESS: &str = "create-in-progress";
const STATE_CREATE_COMPLETE: &str = "create-complete";
const STATE_CREATE_FAILED: &str = "create-failed";
const STATE_DELETE_COMPLETE: &str = "delete-complete";
const STATE_DELETE_FAILED: &str = "delete-failed";

/// The elements Amazon EC2's answers carry one endpoint's record under: the set a describe
/// reports them in, with the element one entry sits under.
const REPORTED_ENDPOINT_SET: &str = "instanceConnectEndpointSet";
const REPORTED_ENDPOINT_ENTRY: &str = "item";

/// The attributes the type publishes, as `(attribute, member of the reported record)`.
///
/// Source: the type's own "Return values" section. Every one of them is a value only Amazon EC2
/// can report — the id and the ARN it minted, the DNS names it assigned, the Availability Zone
/// and VPC the subnet placed the endpoint in, the account that owns it, the instant it was
/// created at and the state it is in — so each is read off that service's own answer. The
/// network interface ids the type also publishes are a LIST, which a string-valued attribute
/// map cannot carry, so they are left out rather than reported as one of themselves.
const INSTANCE_CONNECT_ENDPOINT_ATTRIBUTES: &[(&str, &str)] = &[
    ("Arn", "instanceConnectEndpointArn"),
    ("AvailabilityZone", "availabilityZone"),
    ("CreatedAt", "createdAt"),
    ("DnsName", "dnsName"),
    ("FipsDnsName", "fipsDnsName"),
    ("Id", "instanceConnectEndpointId"),
    ("OwnerId", "ownerId"),
    ("State", "state"),
    ("StateMessage", "stateMessage"),
    ("SubnetId", "subnetId"),
    ("VpcId", "vpcId"),
];

/// The scalar properties `DescribeInstanceConnectEndpoints` reports back under the names the
/// type declares, as `(property, member)`, for drift detection: every member the answer spells
/// with an initial lower-case letter is reported under its own name once
/// [`ec2_reported_entry`] has capitalised it.
///
/// The SCALAR members only, which is the position every arm whose properties are not all
/// scalars is in ([`super::drift`] documents it): the security groups and the tags are lists on
/// the wire, so they are left out rather than compared against a flattened reading of
/// themselves.
const INSTANCE_CONNECT_ENDPOINT_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("PreserveClientIp", "PreserveClientIp"),
    ("SubnetId", "SubnetId"),
];

/// Create the endpoint an `AWS::EC2::InstanceConnectEndpoint` declares, in Amazon EC2 — so a
/// client that deployed the stack reads it back through that service's own
/// `DescribeInstanceConnectEndpoints` for the identity the stack published, rather than holding
/// an id nothing created.
///
/// The declaration IS the request, each property under the member of the same name in the form
/// that member's own wire shape takes, with the tags CloudFormation gives the endpoint on the
/// create's `TagSpecifications`. Everything the declaration states is resolved in the service
/// that OWNS the endpoint: a subnet it holds none of, a security group of another VPC and an
/// account already at its endpoint limit are all that service's refusals, which fail the
/// resource and roll the stack back.
pub(super) async fn create_instance_connect_endpoint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, INSTANCE_CONNECT_ENDPOINT_PROPERTIES)?;
    let properties = &resource.properties;
    let mut parameters: Vec<(String, String)> = Vec::new();
    for member in INSTANCE_CONNECT_ENDPOINT_SCALARS {
        if let Some(value) = declared_list_member(properties, member) {
            parameters.push(((*member).to_string(), attribute_text(value)));
        }
    }
    for (property, member) in INSTANCE_CONNECT_ENDPOINT_LISTS {
        if let Some(value) = declared_list_member(properties, property) {
            push_identifier_list(&mut parameters, member, value);
        }
    }
    parameters.push((CLIENT_TOKEN_PROPERTY.to_string(), client_token(resource)));
    let tags = tags_of(properties, propagated);
    if !tags.is_empty() {
        parameters.push((
            "TagSpecification.1.ResourceType".to_string(),
            INSTANCE_CONNECT_ENDPOINT_RESOURCE_TYPE.to_string(),
        ));
        for (index, (key, value)) in tags.iter().enumerate() {
            let position = index + 1;
            parameters.push((format!("TagSpecification.1.Tag.{position}.Key"), key.clone()));
            parameters.push((
                format!("TagSpecification.1.Tag.{position}.Value"),
                value.clone(),
            ));
        }
    }
    let answered = call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "CreateInstanceConnectEndpoint",
        &parameters,
    )
    .await?;
    let endpoint_id = xml_element(&answered, "instanceConnectEndpointId")
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: "CreateInstanceConnectEndpoint answered no instanceConnectEndpointId"
                .to_string(),
        })?;
    let reported = xml_attributes(&answered);
    Ok(Created {
        physical_resource_id: Some(endpoint_id),
        attributes: reported,
    })
}

/// The attributes an ANSWERED create carries, read element by element off that answer: the
/// create reports exactly one endpoint, so each element of the record appears once.
fn xml_attributes(answered: &str) -> BTreeMap<String, String> {
    INSTANCE_CONNECT_ENDPOINT_ATTRIBUTES
        .iter()
        .filter_map(|(attribute, element)| {
            xml_element(answered, element)
                .filter(|reported| !reported.is_empty())
                .map(|reported| ((*attribute).to_string(), reported))
        })
        .collect()
}

/// The `@idempotencyToken` the create carries where the declaration states none: characters
/// derived from the resource's own computed name, so a second attempt at one deployment's
/// create carries the token the first one did while two endpoints never share one.
///
/// A declaration that states its own `ClientToken` carries that one: it is a property of the
/// type, so the caller's value is what the create takes.
fn client_token(resource: &StoredResource) -> String {
    declared_list_member(&resource.properties, CLIENT_TOKEN_PROPERTY)
        .map(attribute_text)
        .filter(|stated| !stated.is_empty())
        .unwrap_or_else(|| {
            crate::state::stable_identifier_digits(
                &resource.physical_resource_id,
                CLIENT_TOKEN_CHARS,
            )
        })
}

/// The declared property `property`, or `None` where the declaration states it as nothing.
///
/// A property stated as JSON `null` is one the declaration does not state, so nothing is sent
/// for it: the owning service's own default is what a member nobody set carries.
fn declared_list_member<'a>(properties: &'a Value, property: &str) -> Option<&'a Value> {
    properties.get(property).filter(|value| !value.is_null())
}

/// Write one LIST of identifiers into an Amazon EC2 query form body: each entry indexed from 1
/// directly under the member's own name (`SecurityGroupId.1`), which is that protocol's
/// flattened list form. A value the template did not write as a list is the one-entry list of
/// itself, so a single id a template spells without the sequence syntax is not dropped.
fn push_identifier_list(parameters: &mut Vec<(String, String)>, member: &str, declared: &Value) {
    let entries: Vec<&Value> = match declared {
        Value::Array(values) => values.iter().collect(),
        single => vec![single],
    };
    for (index, value) in entries.iter().enumerate() {
        let position = index + 1;
        parameters.push((format!("{member}.{position}"), attribute_text(value)));
    }
}

/// Whether Amazon EC2 has finished bringing up the endpoint a stack created.
///
/// `CreateInstanceConnectEndpoint` answers the endpoint `create-in-progress`, in which no
/// client can connect through it, and that service reports it `create-complete` once it can —
/// so the resource's creation is finished once it reports it there. An endpoint it settled in
/// `create-failed` is not coming up, so the resource fails on the state message it reported
/// rather than waiting the window out.
pub(super) async fn instance_connect_endpoint_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(endpoint) = reported_endpoint(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(unstabilised_reason(
            EC2_INSTANCE_CONNECT_ENDPOINT,
            physical_resource_id,
            None,
        )));
    };
    let state = reported_text(&endpoint, "state").unwrap_or_default();
    match state.as_str() {
        STATE_CREATE_COMPLETE => Ok(Readiness::Ready),
        STATE_CREATE_FAILED => Ok(Readiness::Failed(unstabilised_reason(
            EC2_INSTANCE_CONNECT_ENDPOINT,
            physical_resource_id,
            reported_text(&endpoint, "stateMessage").as_deref(),
        ))),
        // `create-in-progress`, and every other state that service reports an endpoint in
        // flight in.
        _ => Ok(Readiness::Pending(match state.is_empty() {
            true => STATE_CREATE_IN_PROGRESS.to_string(),
            false => state,
        })),
    }
}

/// The attributes the endpoint publishes now that Amazon EC2 reports it up: its `State`, which
/// was `create-in-progress` when the create answered, and the DNS names and network placement
/// beside it, read off the endpoint again.
pub(super) async fn instance_connect_endpoint_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(reported_endpoint(ctx, region, physical_resource_id)
        .await?
        .map(|endpoint| {
            reported_attributes(&endpoint, INSTANCE_CONNECT_ENDPOINT_ATTRIBUTES)
        })
        .unwrap_or_default())
}

/// Delete the endpoint a stack created, addressed by the `eice-…` id Amazon EC2 minted for it —
/// this resource's physical id.
///
/// An endpoint that service no longer holds
/// ([`INVALID_INSTANCE_CONNECT_ENDPOINT_ID_NOT_FOUND`], judged on the CODE) is already in the
/// state the delete asks for.
pub(super) async fn delete_instance_connect_endpoint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "DeleteInstanceConnectEndpoint",
        &[(
            "InstanceConnectEndpointId".to_string(),
            physical_resource_id.to_string(),
        )],
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == INVALID_INSTANCE_CONNECT_ENDPOINT_ID_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether Amazon EC2 has finished removing the endpoint a stack deleted.
///
/// `DeleteInstanceConnectEndpoint` does not take the endpoint away while the caller waits:
/// `Ec2InstanceConnectEndpointState` carries a state of its own for one on the way out
/// (`delete-in-progress`) and that service goes on reporting the endpoint in it until the
/// take-down is through. So the removal is finished only in an endpoint it reports
/// `delete-complete` — or one whose take-down it reports `delete-failed`, which nothing is
/// going to finish — or in one it no longer holds at all. Which is what keeps a teardown from
/// deleting the subnet the endpoint is still placed in.
pub(super) async fn instance_connect_endpoint_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    let Some(endpoint) = reported_endpoint(ctx, region, physical_resource_id).await? else {
        return Ok(Removal::Gone);
    };
    let state = reported_text(&endpoint, "state").unwrap_or_default();
    match state.as_str() {
        STATE_DELETE_COMPLETE | STATE_DELETE_FAILED => Ok(Removal::Gone),
        pending => Ok(Removal::Pending(pending.to_string())),
    }
}

/// The endpoint's configuration as Amazon EC2 reports it, for drift detection: that service's
/// own record of the id the stack published, under the property names the type declares those
/// members as. An endpoint it no longer holds was deleted, which is what `None` reports.
pub(super) async fn describe_instance_connect_endpoint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(answered) = endpoint_report(ctx, region, physical_resource_id).await? else {
        return Ok(None);
    };
    let reported = ec2_reported_entry(&answered, REPORTED_ENDPOINT_SET);
    if reported.is_empty() {
        return Ok(None);
    }
    Ok(Some(reported_as_properties(
        &Value::Object(reported),
        INSTANCE_CONNECT_ENDPOINT_REPORTED_PROPERTIES,
    )))
}

/// Amazon EC2's own report of the ONE endpoint `physical_resource_id` names, or `None` for an
/// endpoint it does not hold ([`INVALID_INSTANCE_CONNECT_ENDPOINT_ID_NOT_FOUND`], judged on the
/// CODE and never on a message, which carries the request's own id).
///
/// The one place that call is made and that code is matched: the two readers below differ only
/// in how they SHAPE the answer — one under the wire's member names, one under the type's
/// property names — so neither can come to judge a missing endpoint differently.
async fn endpoint_report(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<String>, Refusal> {
    match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "DescribeInstanceConnectEndpoints",
        &[(
            "InstanceConnectEndpointId.1".to_string(),
            physical_resource_id.to_string(),
        )],
    )
    .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == INVALID_INSTANCE_CONNECT_ENDPOINT_ID_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The record Amazon EC2 reports for ONE endpoint, under the member names its WIRE spells —
/// which is what the attributes and the states above are read by — or `None` where it holds
/// none.
async fn reported_endpoint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(answered) = endpoint_report(ctx, region, physical_resource_id).await? else {
        return Ok(None);
    };
    Ok(
        xml_entry_structures(&answered, REPORTED_ENDPOINT_SET, REPORTED_ENDPOINT_ENTRY)
            .into_iter()
            .next()
            .map(Value::Object),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The type is one a template may DECLARE and one something PROVISIONS: a registered type
    /// the catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", and a recognised type with no provisioner would deploy as
    /// declared-only, reporting a stack resource nothing created.
    #[test]
    fn the_type_is_recognized_and_provisioned() {
        assert!(
            crate::state::resource_types::is_recognized(EC2_INSTANCE_CONNECT_ENDPOINT),
            "case {EC2_INSTANCE_CONNECT_ENDPOINT:?}: expected the catalogue of recognised types \
             to carry it, it does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(EC2_INSTANCE_CONNECT_ENDPOINT).is_some(),
            "case {EC2_INSTANCE_CONNECT_ENDPOINT:?}: expected a provisioner, got none"
        );
    }

    /// The endpoint is addressed by the id Amazon EC2 minted for it, which no naming rule could
    /// compute: the `eice-…` id its create answers with.
    #[test]
    fn the_identity_is_the_one_that_service_assigns() {
        assert!(
            crate::state::template::identity_is_service_assigned(EC2_INSTANCE_CONNECT_ENDPOINT),
            "case {EC2_INSTANCE_CONNECT_ENDPOINT:?}: expected the identity to be the service's \
             to assign, it is not"
        );
    }

    /// Every property an arm maps onto the create, and every property it reports back, is one
    /// the type publishes — so the request a declaration builds and the configuration drift
    /// compares cannot drift from the published list.
    #[test]
    fn mapped_members_are_published_properties() {
        let mapped: Vec<&str> = INSTANCE_CONNECT_ENDPOINT_SCALARS
            .iter()
            .copied()
            .chain(
                INSTANCE_CONNECT_ENDPOINT_LISTS
                    .iter()
                    .map(|(property, _)| *property),
            )
            .chain(
                INSTANCE_CONNECT_ENDPOINT_REPORTED_PROPERTIES
                    .iter()
                    .map(|(property, _)| *property),
            )
            .collect();
        for property in mapped {
            assert!(
                INSTANCE_CONNECT_ENDPOINT_PROPERTIES.contains(&property),
                "case {property:?}: expected it to be a property the type publishes, the \
                 published list is {INSTANCE_CONNECT_ENDPOINT_PROPERTIES:?}"
            );
        }
    }

    /// The token the create carries is the declaration's own where it states one, and a value
    /// derived from the resource's computed name where it does not — the same value on a second
    /// attempt at the same deployment, and a different one per resource.
    #[test]
    fn the_idempotency_token_is_the_declared_one_or_one_derived_per_resource() {
        let stated = declared(
            "eice-stated",
            ::serde_json::json!({"SubnetId": "subnet-1", "ClientToken": "mine"}),
        );
        let derived = declared("eice-derived", ::serde_json::json!({"SubnetId": "subnet-1"}));
        let beside = declared("eice-beside", ::serde_json::json!({"SubnetId": "subnet-1"}));
        let rows: &[(&str, &StoredResource, Option<&str>)] = &[
            ("the declaration's own token", &stated, Some("mine")),
            ("a token derived from the resource", &derived, None),
        ];
        for (case, resource, expected) in rows {
            let token = client_token(resource);
            match expected {
                Some(expected) => assert_eq!(
                    token, *expected,
                    "case {case:?}: expected the declared token, got {token:?}"
                ),
                None => assert_eq!(
                    token.chars().count(),
                    CLIENT_TOKEN_CHARS,
                    "case {case:?}: expected {CLIENT_TOKEN_CHARS} derived characters, got \
                     {token:?}"
                ),
            }
        }
        assert_eq!(
            client_token(&derived),
            client_token(&declared("eice-derived", ::serde_json::json!({}))),
            "case \"a repeat of one resource\": expected one token, got two"
        );
        assert_ne!(
            client_token(&derived),
            client_token(&beside),
            "case \"two resources\": expected two tokens, got one"
        );
    }

    /// One declared resource, as the deployment records it before its create is made.
    fn declared(physical_resource_id: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Endpoint".to_string(),
            resource_type: EC2_INSTANCE_CONNECT_ENDPOINT.to_string(),
            physical_resource_id: physical_resource_id.to_string(),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }
}
