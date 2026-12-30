// SPDX-License-Identifier: CC0-1.0

//! The two Amazon EKS types a stack declares ON a cluster beside its add-ons and node
//! groups: the managed CAPABILITY whose software that service runs for the cluster, and the
//! cluster CERTIFICATE AUTHORITY a stack appends as the successor signer.
//!
//! ## Why each resource is really created
//!
//! A capability is the resource every other call about that software resolves:
//! `DescribeCapability` and `ListCapabilities` report it, `UpdateCapability` re-points it and
//! `DeleteCapability` removes it, and the Kubernetes custom resources the capability installs
//! exist on the cluster only because Amazon EKS provisioned them for it. A stack that
//! reported the resource created while nothing created anything publishes a capability that
//! resolves to nothing: the read-back answers `ResourceNotFoundException` and no controller
//! is reconciling anything in the cluster.
//!
//! A certificate authority is the same: `DescribeCertificateAuthority` and
//! `ListCertificateAuthorities` report it, `ActivateCertificateAuthority` promotes it to the
//! cluster's signer and `DeleteCertificateAuthority` takes it out of the trust bundle — and
//! the cluster trusts the authority's certificate only because Amazon EKS distributed it.
//!
//! ## The properties
//!
//! `AWS::EKS::Capability` publishes the members `CreateCapability` takes
//! ([`EKS_CAPABILITY_MAPPED_PROPERTIES`]): the cluster it is created on, the capability's own
//! name, which kind of capability it is, the role it acts through, the configuration that
//! kind takes, what becomes of its resources when it is deleted, and the tags. The cluster is
//! that create's `@httpLabel` and the name is the resource's physical id; the rest travel as
//! its own members.
//!
//! `AWS::EKS::CertificateAuthority` publishes only the cluster it is appended to
//! ([`EKS_CERTIFICATE_AUTHORITY_MAPPED_PROPERTIES`]): `CreateCertificateAuthority` takes that
//! cluster as its `@httpLabel` and nothing else, and ANSWERS the id it minted — so the
//! resource's physical id is that id rather than anything a naming rule could compute
//! ([`crate::state::template::identity_is_service_assigned`] names the type).
//!
//! Both creates are ASYNCHRONOUS. A capability is reported `CREATING` while Amazon EKS
//! provisions the infrastructure that runs it and `ACTIVE` once it is running, and an
//! appended certificate authority reports its distribution `IN_PROGRESS` until that service
//! has distributed its trust to the cluster's managed components — before which the authority
//! cannot be activated at all — so each resource's creation is held open until that service
//! reports it settled, and each deletion until that service no longer holds the resource.

use super::*;

/// The resource type of a managed capability of a cluster.
pub(crate) const EKS_CAPABILITY: &str = "AWS::EKS::Capability";

/// The resource type of a cluster certificate authority.
pub(crate) const EKS_CERTIFICATE_AUTHORITY: &str = "AWS::EKS::CertificateAuthority";

/// The URI segment a cluster's capabilities hang off, as that model's `@http` traits declare
/// it: `POST /clusters/{clusterName}/capabilities` creates one and
/// `GET`/`POST`/`DELETE /clusters/{clusterName}/capabilities/{capabilityName}` reads, updates
/// and removes it
/// (`smithy_query(query="operation",operation="CreateCapability,DescribeCapability,\
/// UpdateCapability,DeleteCapability")` on that service's model).
const EKS_CAPABILITIES_PATH: &str = "capabilities";

/// The URI segment a cluster's certificate authorities hang off, from the same traits:
/// `POST /clusters/{clusterName}/certificate-authorities` appends one and
/// `GET`/`DELETE /clusters/{clusterName}/certificate-authorities/{certificateAuthorityId}`
/// reads and removes it.
const EKS_CERTIFICATE_AUTHORITIES_PATH: &str = "certificate-authorities";

/// The member each of those answers the resource under.
const EKS_CAPABILITY_MEMBER: &str = "capability";
/// See [`EKS_CAPABILITY_MEMBER`].
const EKS_CERTIFICATE_AUTHORITY_MEMBER: &str = "certificateAuthority";

/// The `CapabilityStatus` a capability is running and available in: "`ACTIVE` – The
/// capability is running and available" (`Capability$status`).
const EKS_CAPABILITY_ACTIVE: &str = "ACTIVE";

/// The `CapabilityStatus` a created capability starts in, which that create answers with:
/// "`CREATING` – The capability is being created" (same member).
const EKS_CAPABILITY_CREATING: &str = "CREATING";

/// The `CertificateAuthorityDistributionStatus` an appended authority's trust has reached
/// every managed component in: "A successor CA can only be activated after its distribution
/// status is `COMPLETE`" (`CertificateAuthority$distributionStatus`).
const EKS_CA_DISTRIBUTION_COMPLETE: &str = "COMPLETE";

/// The `CertificateAuthorityDistributionStatus` an appended authority starts in, while Amazon
/// EKS distributes its trust: "`IN_PROGRESS`" of that same member.
const EKS_CA_DISTRIBUTION_IN_PROGRESS: &str = "IN_PROGRESS";

/// The `CertificateAuthorityDistributionStatus` one being taken out of the cluster's trust
/// bundle is reported in, which is what a removal still under way reads as.
const EKS_CA_DISTRIBUTION_DELETING: &str = "DELETING";

/// The property naming the capability itself, which is also the name CloudFormation's uniform
/// return-value naming records for the resource.
const EKS_CAPABILITY_NAME_PROPERTY: &str = "CapabilityName";

/// The first segment of the resource part of a capability's ARN, which is what says an
/// identifier IS one of those ARNs ([`capability_name_in`]).
const EKS_CAPABILITY_ARN_RESOURCE: &str = "capability";

/// The property naming the cluster a capability is created on, which is the create's
/// `@httpLabel` and the label every later call on the capability is addressed by.
const EKS_CAPABILITY_CLUSTER_NAME_PROPERTY: &str = "ClusterName";

/// The property carrying the tag set, which the create takes as the tag MAP `TagMap` models
/// and which is the one property a change to reaches the capability through a call of its
/// own ([`retag_eks_capability`]).
const EKS_CAPABILITY_TAGS_PROPERTY: &str = "Tags";

/// The property carrying the configuration the capability's own kind takes, whose members are
/// `CapabilityConfigurationRequest`'s own nested structures
/// (`smithy_query(query="shape",shape="CapabilityConfigurationRequest")`) — the Argo CD
/// settings and the ACK ones — each spelled by that model in lower camel case, which is the
/// one difference between the property document and the member document
/// ([`camel_cased`] is the walk that makes it).
const EKS_CAPABILITY_CONFIGURATION_PROPERTY: &str = "Configuration";

/// The `AWS::EKS::Capability` properties `CreateCapability` takes under its own member name,
/// as (property, member) pairs — each a SCALAR of the declaration.
///
/// Source: the type's properties against the `CreateCapabilityRequest` shape
/// (`smithy_query(query="operation",operation="CreateCapability")`). The Amazon EKS model
/// spells its members in lower camel case and renames none of these, so the only difference
/// is the first character's case. `CapabilityName` is not here because the capability's name
/// is its physical resource id, which the create below sends; `ClusterName` is not because
/// that create binds it to its URI; `Tags` is not because the call takes a tag MAP; and
/// `Configuration` is not because its value is a nested document rather than a scalar.
const EKS_CAPABILITY_MEMBERS: &[(&str, &str)] = &[
    ("DeletePropagationPolicy", "deletePropagationPolicy"),
    ("RoleArn", "roleArn"),
    ("Type", "type"),
];

/// Every property of the type this arm applies, on the terms
/// [`super::network_and_delivery::EKS_CLUSTER_MAPPED_PROPERTIES`] records: a declared
/// property this list does not carry is REFUSED rather than dropped, because a capability
/// created with less than its declaration asked for is not the capability the template
/// declared.
const EKS_CAPABILITY_MAPPED_PROPERTIES: &[&str] = &[
    EKS_CAPABILITY_NAME_PROPERTY,
    EKS_CAPABILITY_CLUSTER_NAME_PROPERTY,
    EKS_CAPABILITY_CONFIGURATION_PROPERTY,
    "DeletePropagationPolicy",
    "RoleArn",
    EKS_CAPABILITY_TAGS_PROPERTY,
    "Type",
];

/// The properties a capability can take a NEW VALUE for while it goes on existing: the
/// members `UpdateCapability` takes beside the two labels that address it — the role it acts
/// through, the configuration of its own kind and the delete propagation policy
/// (`smithy_query(query="operation",operation="UpdateCapability")`) — and the `Tags`, which
/// travel through that service's own tagging calls.
///
/// A declaration that restates anything else — the cluster, the name, the kind of capability
/// — asks for a DIFFERENT capability, which the deployment replaces rather than reaching
/// [`update_eks_capability`] with.
const EKS_CAPABILITY_IN_PLACE_PROPERTIES: &[&str] = &[
    EKS_CAPABILITY_CONFIGURATION_PROPERTY,
    "DeletePropagationPolicy",
    "RoleArn",
    EKS_CAPABILITY_TAGS_PROPERTY,
];

/// The create-only properties of the type BESIDE its name, which is create-only for every
/// type whose owning service cannot rename the resource
/// ([`crate::state::template::name_is_create_only`]): the cluster the capability lives in,
/// which every call on one binds as its URI label, and WHICH kind of capability it is, which
/// `UpdateCapability` takes no member for.
pub(crate) const EKS_CAPABILITY_REPLACEMENT_PROPERTIES: &[&str] =
    &[EKS_CAPABILITY_CLUSTER_NAME_PROPERTY, "Type"];

/// The one property `AWS::EKS::CertificateAuthority` publishes: the cluster the authority is
/// appended to, which is `CreateCertificateAuthority`'s only member besides the idempotency
/// token it mints itself.
pub(crate) const EKS_CERTIFICATE_AUTHORITY_CLUSTER_NAME_PROPERTY: &str = "ClusterName";

/// Every property of that type this arm applies, on the same terms as the capability's list
/// above. It is the whole of the type's writable surface: everything else the authority
/// publishes is a value Amazon EKS computes for it.
const EKS_CERTIFICATE_AUTHORITY_MAPPED_PROPERTIES: &[&str] =
    &[EKS_CERTIFICATE_AUTHORITY_CLUSTER_NAME_PROPERTY];

/// The create-only properties of the certificate authority: the cluster it is appended to.
/// That service publishes no call that moves an authority to another cluster — the cluster is
/// the URI label of every call on one — so a declaration naming another cluster asks for a
/// DIFFERENT authority, which CloudFormation replaces. (The type declares no name of its own,
/// so [`crate::state::template::name_is_create_only`] has nothing to catch here.)
pub(crate) const EKS_CERTIFICATE_AUTHORITY_REPLACEMENT_PROPERTIES: &[&str] =
    &[EKS_CERTIFICATE_AUTHORITY_CLUSTER_NAME_PROPERTY];

/// The `Fn::GetAtt` attribute an `AWS::EKS::Capability` publishes that only Amazon EKS can
/// produce: the ARN it minted for the capability (`Capability$arn`), which is the handle that
/// service's own tagging calls take for one.
const EKS_CAPABILITY_ARN_ATTRIBUTE: &str = "Arn";
/// The member a reported capability carries that ARN under.
const EKS_CAPABILITY_ARN_MEMBER: &str = "arn";

/// The OTHER values the type publishes that only Amazon EKS can produce, as
/// `(attribute, member)` pairs: the status the capability is in and the version of the
/// software that service installed for it (`Capability$status`, `Capability$version`).
///
/// The two instants a capability carries (`createdAt`, `modifiedAt`) are not here, nor is its
/// `health`: a timestamp and a structure are not values `Fn::GetAtt` reports as a string, so
/// reporting one would be worse than reporting none — the same rule the rest of this
/// emulator's return values are carried under ([`super::super::template::return_values`]).
const EKS_CAPABILITY_REPORTED_ATTRIBUTES: &[(&str, &str)] =
    &[("Status", "status"), ("Version", "version")];

/// The members a described capability reports under this type's own property names, as
/// `(property, member)` pairs, for drift detection.
///
/// Only the scalars that ARE a property of the declaration: the cluster it is on, its own
/// name, which kind it is, the role it acts through and the delete propagation policy in
/// force. The configuration comes back as that service's own `CapabilityConfigurationResponse`
/// rather than as the request shape a declaration states, so it is not evidence of a declared
/// value ([`super::drift`]), and `Tags` is left out for the same reason as everywhere else
/// here.
const EKS_CAPABILITY_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    (EKS_CAPABILITY_NAME_PROPERTY, "capabilityName"),
    (EKS_CAPABILITY_CLUSTER_NAME_PROPERTY, "clusterName"),
    ("DeletePropagationPolicy", "deletePropagationPolicy"),
    ("RoleArn", "roleArn"),
    ("Type", "type"),
];

/// The members a described certificate authority reports under this type's own property
/// names: the cluster is not among them — that service reports the authority itself, the
/// cluster being the label the read was addressed by — so the only declared value a read
/// could confirm is one the read already knew. The row set is therefore empty of everything
/// but the authority's own id, which the record carries as its physical id rather than as a
/// property, and the drift read reports the document as the authority that service holds.
const EKS_CERTIFICATE_AUTHORITY_REPORTED_PROPERTIES: &[(&str, &str)] = &[];

/// Create the capability an `AWS::EKS::Capability` declares, in Amazon EKS — so a client that
/// deployed the stack and then calls `eks describe-capability` for the declared name reads it
/// back `ACTIVE`, and finds it in `eks list-capabilities`, rather than a
/// `ResourceNotFoundException` for a capability nothing created.
///
/// The capability's own name is what the declaration states, or the name CloudFormation
/// computed for it ([`eks_capability_identity_of`]), and the cluster is the create's URI
/// label; the rest of the declaration is that create's own members, with the declared tags
/// beside the ones CloudFormation gives the resource as the tag MAP the call takes.
///
/// The ARN Amazon EKS minted is this type's own identity — "Ref returns the capability ARN" —
/// so it REPLACES the stand-in the naming rules computed, and it is read off the capability
/// that service created rather than composed here. The create leaves the capability
/// `CREATING`, and [`eks_capability_readiness`] is what the resource's creation is held open
/// on.
pub(crate) async fn create_eks_capability(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, EKS_CAPABILITY_MAPPED_PROPERTIES)?;
    let identity = eks_capability_identity_of(resource)?;
    let cluster_name = identity.cluster_name.clone();
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    request.insert(
        "capabilityName".to_string(),
        Value::String(identity.name.clone()),
    );
    copy_members(&properties, EKS_CAPABILITY_MEMBERS, &mut request);
    if let Some(configuration) = properties.get(EKS_CAPABILITY_CONFIGURATION_PROPERTY) {
        request.insert(
            "configuration".to_string(),
            camel_cased(configuration, 0)?,
        );
    }
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert("tags".to_string(), Value::Object(tags));
    }
    let answered = call_rest_json(
        ctx,
        EKS_SIGNING_NAME,
        region,
        "POST",
        &format!(
            "{EKS_CLUSTERS_URI}/{}/{EKS_CAPABILITIES_PATH}",
            percent_encoded(&cluster_name)
        ),
        Some(&Value::Object(request)),
    )
    .await?;
    let arn = answered
        .get(EKS_CAPABILITY_MEMBER)
        .and_then(|capability| capability.get(EKS_CAPABILITY_ARN_MEMBER))
        .and_then(Value::as_str)
        .filter(|arn| !arn.is_empty())
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: "Amazon EKS answered CreateCapability without an arn".to_string(),
        })?
        .to_string();
    let mut attributes = eks_capability_attributes(
        answered
            .get(EKS_CAPABILITY_MEMBER)
            .unwrap_or(&Value::Null),
    );
    attributes.insert(EKS_CAPABILITY_ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        // "Ref returns the capability ARN": the identity Amazon EKS minted, which carries the
        // cluster, the kind of capability, the capability's own name and the identifier that
        // service drew for it.
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// The attributes an `AWS::EKS::Capability` publishes that only Amazon EKS can produce, read
/// off the capability record that service reported.
///
/// One reading for both the create and the read that follows the capability becoming `ACTIVE`,
/// so the values a stack reports for a capability cannot depend on which call last looked at
/// it. A value that service does not report is left out rather than invented: the stand-in the
/// naming rules computed stays in place, which is what says the value is not available.
fn eks_capability_attributes(capability: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for (attribute, member) in EKS_CAPABILITY_REPORTED_ATTRIBUTES {
        if let Some(value) = reported_text(capability, member) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    attributes
}

/// The values the capability publishes once Amazon EKS reports it running: its `Status` is not
/// the one the create answered, and the `Version` of the software that service installed is
/// filled in as it provisions the capability, so both are read off the capability itself —
/// with the ARN beside them, so every value the type publishes is the one that service reports.
pub(crate) async fn eks_capability_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &EksChildIdentity,
) -> Result<BTreeMap<String, String>, Refusal> {
    let Some(capability) = read_eks_capability(ctx, region, identity).await? else {
        return Ok(BTreeMap::new());
    };
    let mut attributes = eks_capability_attributes(&capability);
    if let Some(arn) = reported_text(&capability, EKS_CAPABILITY_ARN_MEMBER) {
        attributes.insert(EKS_CAPABILITY_ARN_ATTRIBUTE.to_string(), arn);
    }
    Ok(attributes)
}

/// Whether Amazon EKS has finished creating the capability a stack declared.
///
/// The create is asynchronous: the capability is reported [`EKS_CAPABILITY_CREATING`] while
/// that service "provisions and manages the infrastructure required to run the capability"
/// and [`EKS_CAPABILITY_ACTIVE`] once it "is running and available", which is the state the
/// resource's creation is finished in. Every other status is one no wait brings it out of —
/// one whose create failed, one being updated or deleted out of this stack's reach, one
/// running degraded — so the resource fails with the state that service reports rather than
/// completing as software the cluster cannot use. A capability that service no longer holds
/// is in the same position, nothing being left to create it.
pub(crate) async fn eks_capability_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &EksChildIdentity,
) -> Result<Readiness, Refusal> {
    let Some(capability) = read_eks_capability(ctx, region, identity).await? else {
        return Ok(Readiness::Failed(format!(
            "Amazon EKS holds no capability {} on cluster {}",
            identity.name, identity.cluster_name
        )));
    };
    match capability
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        EKS_CAPABILITY_ACTIVE => Ok(Readiness::Ready),
        EKS_CAPABILITY_CREATING => Ok(Readiness::Pending(EKS_CAPABILITY_CREATING.to_string())),
        other => Ok(Readiness::Failed(format!(
            "Amazon EKS reports capability {} on cluster {} as {other}",
            identity.name, identity.cluster_name
        ))),
    }
}

/// The capability as Amazon EKS reports it, for drift detection: `DescribeCapability`'s own
/// record, read by the same pair the delete uses. One that service no longer holds was
/// deleted.
pub(crate) async fn describe_eks_capability(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let identity = eks_capability_identity_of(resource)?;
    Ok(read_eks_capability(ctx, region, &identity)
        .await?
        .map(|capability| {
            reported_as_properties(&capability, EKS_CAPABILITY_REPORTED_PROPERTIES)
        }))
}

/// Delete the capability a stack created, addressed by the cluster that holds it and the
/// capability's own name — the two `@httpLabel`s of that delete. A capability Amazon EKS no
/// longer holds — and a cluster it no longer holds, which took the capability with it — is
/// already in the state the delete asks for, judged on the CODE and never on a message.
pub(crate) async fn delete_eks_capability(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let uri = eks_capability_identity_of(resource)?.uri(EKS_CAPABILITIES_PATH);
    delete_eks_child(ctx, region, &uri).await
}

/// Whether Amazon EKS has finished removing the capability a stack deleted.
///
/// `DeleteCapability` answers with the capability `DELETING` and that service goes on
/// reporting it in that status while the infrastructure it runs on is torn down, so the
/// capability is still there when the delete answers and the deletion is finished once that
/// service no longer holds it. Judged by the ONE reading every child of a cluster is judged
/// by ([`eks_child_removal_of`]); only the read that answers for it is this type's own.
pub(crate) async fn eks_capability_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &EksChildIdentity,
) -> Result<Removal, Refusal> {
    Ok(eks_child_removal_of(
        read_eks_capability(ctx, region, identity).await?,
    ))
}

/// Apply a CHANGED `AWS::EKS::Capability` declaration to the capability the stack already
/// has, through `UpdateCapability` — so the capability keeps its name, its ARN and the
/// Kubernetes resources Amazon EKS installed for it.
///
/// That call takes the role the capability acts through, the configuration of its own kind
/// and the delete propagation policy, each under its own member name; a changed `Tags` list
/// travels separately, through that service's own tagging calls
/// ([`retag_eks_capability`]). A declaration restating anything else asks for a DIFFERENT
/// capability, which the deployment replaces rather than reaching here
/// ([`EKS_CAPABILITY_REPLACEMENT_PROPERTIES`]).
///
/// `Ok(None)` is a change no call of that service makes to the capability that exists, which
/// the deployment then reports as NOT APPLIED rather than as a success that dropped the
/// caller's change.
pub(crate) async fn update_eks_capability(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let changed = changed_properties(&resource.properties, declared);
    if changed
        .iter()
        .any(|property| !EKS_CAPABILITY_IN_PLACE_PROPERTIES.contains(&property.as_str()))
    {
        return Ok(None);
    }
    // The tag set is the one change this call carries no member for.
    if changed
        .iter()
        .all(|property| property == EKS_CAPABILITY_TAGS_PROPERTY)
    {
        return Ok(Some(Created::default()));
    }
    let identity = eks_capability_identity_of(resource)?;
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    for (property, member) in EKS_CAPABILITY_MEMBERS {
        // `Type` is create-only: the update takes no member for which kind of capability it
        // is, so only the two members it does take travel here.
        if *property == "Type" {
            continue;
        }
        if let Some(value) = properties.get(*property) {
            request.insert((*member).to_string(), value.clone());
        }
    }
    if let Some(configuration) = properties.get(EKS_CAPABILITY_CONFIGURATION_PROPERTY) {
        request.insert(
            "configuration".to_string(),
            camel_cased(configuration, 0)?,
        );
    }
    call_rest_json(
        ctx,
        EKS_SIGNING_NAME,
        region,
        "POST",
        &identity.uri(EKS_CAPABILITIES_PATH),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Some(Created::default()))
}

/// Bring the tags of the capability a resource record names to the ones this deployment gives
/// it, through Amazon EKS's own `TagResource` and `UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the create sent, whose `tags` map applies to the capability
/// that call creates and to no capability that already exists, `UpdateCapability` carrying no
/// tag member at all. So a key outside it is one this deployment no longer gives the
/// capability and is removed, one in it with another value is re-valued, and where the two
/// sets agree nothing is called at all.
///
/// Those two calls address the capability by the ARN Amazon EKS minted for it, which is what
/// the describe reports; a capability that service no longer holds has no tags to reconcile.
pub(crate) async fn retag_eks_capability(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let identity = eks_capability_identity_of(resource)?;
    let Some(capability) = read_eks_capability(ctx, region, &identity).await? else {
        return Ok(());
    };
    let Some(arn) = capability
        .get(EKS_CAPABILITY_ARN_MEMBER)
        .and_then(Value::as_str)
        .filter(|arn| !arn.is_empty())
        .map(percent_encoded)
    else {
        return Ok(());
    };
    // `Capability$tags` is a MAP of tag key to value, which is the shape the shared reading
    // of a reported tag map takes.
    let held = reported_tag_map(&capability, "tags");
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        call_rest_json(
            ctx,
            EKS_SIGNING_NAME,
            region,
            "POST",
            &format!("{EKS_TAGS_URI}/{arn}"),
            Some(&serde_json::json!({ "tags": tags_as_map(&added) })),
        )
        .await?;
    }
    if !removed.is_empty() {
        // `UntagResource$tagKeys` is an `@httpQuery` list, so the keys travel in the query
        // string one parameter each, percent-encoded as every value written into a URI here
        // is.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_rest_json(
            ctx,
            EKS_SIGNING_NAME,
            region,
            "DELETE",
            &format!("{EKS_TAGS_URI}/{arn}?{keys}"),
            None,
        )
        .await?;
    }
    Ok(())
}

/// The pair that addresses one capability — the cluster that holds it and its own name, the
/// two `@httpLabel`s of every call of that service on one — read off the record the stack
/// holds for the resource.
///
/// The record's physical id is the ARN rather than the name
/// ([`create_eks_capability`]), so the name is read from the declaration's own
/// `CapabilityName`, and from the `CapabilityName` the uniform return-value naming records for
/// the resource where the declaration states none (the name CloudFormation computed for it,
/// which is the name the create was issued under).
pub(crate) fn eks_capability_identity_of(
    resource: &StoredResource,
) -> Result<EksChildIdentity, Refusal> {
    let mut identity = eks_capability_identity(
        &resource.resource_type,
        Some(&resource.properties),
        &resource.physical_resource_id,
    )?;
    if identity.name == resource.physical_resource_id {
        if let Some(computed) = resource
            .attributes
            .get(EKS_CAPABILITY_NAME_PROPERTY)
            .filter(|name| !name.is_empty())
        {
            identity.name = computed.clone();
        }
    }
    Ok(identity)
}

/// The same pair from the declaration and the identifier alone, for the lifecycle reads that
/// are given no more than those ([`crate::state::provisioner::Provisioner::readiness`]): the
/// cluster from the property that names it, and the name from the declaration's own
/// `CapabilityName`, or out of the ARN the record carries where the declaration states none —
/// `capability/<cluster>/<type>/<name>/<id>` is the form Amazon EKS publishes a capability's
/// ARN in, so the name is the fourth segment of its resource part.
pub(crate) fn eks_capability_identity(
    resource_type: &str,
    properties: Option<&Value>,
    physical_resource_id: &str,
) -> Result<EksChildIdentity, Refusal> {
    let mut identity = eks_child_identity(resource_type, properties, physical_resource_id)?;
    if let Some(declared) = properties
        .and_then(|properties| properties.get(EKS_CAPABILITY_NAME_PROPERTY))
        .and_then(scalar_text)
        .filter(|name| !name.is_empty())
        .or_else(|| capability_name_in(physical_resource_id))
    {
        identity.name = declared;
    }
    Ok(identity)
}

/// The capability's own name inside the ARN Amazon EKS minted for it, or `None` for an
/// identifier that is not one of those ARNs — the stand-in a declaration carries before the
/// create has reported the real one among them.
fn capability_name_in(physical_resource_id: &str) -> Option<String> {
    let resource = physical_resource_id
        .strip_prefix(crate::state::template::ARN_PREFIX)?
        // partition, service, region, account, resource: the resource part is the last of the
        // five fields an ARN's body carries, and a capability's carries no colon of its own.
        .splitn(5, ':')
        .last()?;
    let segments: Vec<&str> = resource.split('/').collect();
    match segments.as_slice() {
        [EKS_CAPABILITY_ARN_RESOURCE, _cluster, _capability_type, name, _id] => {
            Some((*name).to_string())
        }
        _ => None,
    }
}

/// The capability Amazon EKS holds under `identity`, or `None` when it holds none
/// (`ResourceNotFoundException`, judged on the CODE and never on a message) — which a cluster
/// that service no longer holds answers too, a deleted cluster taking its capabilities with
/// it.
async fn read_eks_capability(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &EksChildIdentity,
) -> Result<Option<Value>, Refusal> {
    read_eks_child(
        ctx,
        region,
        identity,
        EKS_CAPABILITIES_PATH,
        EKS_CAPABILITY_MEMBER,
    )
    .await
}

/// Append the certificate authority an `AWS::EKS::CertificateAuthority` declares to the
/// cluster it names, in Amazon EKS — so a client that deployed the stack and then calls
/// `eks describe-certificate-authority` for the published id reads the authority back, and
/// finds it in `eks list-certificate-authorities`, rather than a `ResourceNotFoundException`
/// for an authority nothing appended.
///
/// The cluster is that create's one `@httpLabel` and it takes no member of its own, so there
/// is nothing else to send. What it ANSWERS is the authority's identity: the id Amazon EKS
/// minted is the resource's physical id, replacing the one the naming rules computed, because
/// it is what every later call on the authority takes and what a `Ref` resolves to.
///
/// The append leaves the authority's trust distribution `IN_PROGRESS`, and
/// [`eks_certificate_authority_readiness`] is what the resource's creation is held open on.
pub(crate) async fn create_eks_certificate_authority(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, EKS_CERTIFICATE_AUTHORITY_MAPPED_PROPERTIES)?;
    let cluster_name =
        required_property(resource, EKS_CERTIFICATE_AUTHORITY_CLUSTER_NAME_PROPERTY)?;
    let answered = call_rest_json(
        ctx,
        EKS_SIGNING_NAME,
        region,
        "POST",
        &format!(
            "{EKS_CLUSTERS_URI}/{}/{EKS_CERTIFICATE_AUTHORITIES_PATH}",
            percent_encoded(&cluster_name)
        ),
        Some(&Value::Object(Map::new())),
    )
    .await?;
    let id = answered
        .get(EKS_CERTIFICATE_AUTHORITY_MEMBER)
        .and_then(|authority| authority.get("id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: "Amazon EKS answered CreateCertificateAuthority without an id".to_string(),
        })?
        .to_string();
    Ok(Created {
        physical_resource_id: Some(id),
        attributes: BTreeMap::new(),
    })
}

/// Whether Amazon EKS has finished distributing the trust of the certificate authority a
/// stack appended.
///
/// The append is asynchronous: "Amazon EKS then distributes the successor CA to the Amazon
/// Web Services managed components in your cluster; you can track this through the CA's
/// `distributionStatus`", and "a successor CA can only be activated after its distribution
/// status is `COMPLETE`" — so the resource's creation is finished once that service reports
/// the distribution [`EKS_CA_DISTRIBUTION_COMPLETE`] and is still under way while it reports
/// [`EKS_CA_DISTRIBUTION_IN_PROGRESS`]. Every other status is one no wait brings it out of —
/// a distribution that failed, one being taken out of the trust bundle — so the resource
/// fails with the state that service reports rather than completing as trust the cluster does
/// not have. An authority that service no longer holds is in the same position.
pub(crate) async fn eks_certificate_authority_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &EksChildIdentity,
) -> Result<Readiness, Refusal> {
    let Some(authority) = read_eks_certificate_authority(ctx, region, identity).await? else {
        return Ok(Readiness::Failed(format!(
            "Amazon EKS holds no certificate authority {} on cluster {}",
            identity.name, identity.cluster_name
        )));
    };
    match authority
        .get("distributionStatus")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        EKS_CA_DISTRIBUTION_COMPLETE => Ok(Readiness::Ready),
        EKS_CA_DISTRIBUTION_IN_PROGRESS => Ok(Readiness::Pending(
            EKS_CA_DISTRIBUTION_IN_PROGRESS.to_string(),
        )),
        other => Ok(Readiness::Failed(format!(
            "Amazon EKS reports certificate authority {} on cluster {} as {other}",
            identity.name, identity.cluster_name
        ))),
    }
}

/// The certificate authority as Amazon EKS reports it, for drift detection:
/// `DescribeCertificateAuthority`'s own record, read by the same pair the delete uses. One
/// that service no longer holds was deleted.
pub(crate) async fn describe_eks_certificate_authority(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let identity = eks_certificate_authority_identity(resource)?;
    Ok(read_eks_certificate_authority(ctx, region, &identity)
        .await?
        .map(|authority| {
            reported_as_properties(&authority, EKS_CERTIFICATE_AUTHORITY_REPORTED_PROPERTIES)
        }))
}

/// Delete the certificate authority a stack appended, addressed by the cluster that holds it
/// and the id Amazon EKS minted — the two `@httpLabel`s of that delete. An authority that
/// service no longer holds — and a cluster it no longer holds, which took the authority with
/// it — is already in the state the delete asks for.
pub(crate) async fn delete_eks_certificate_authority(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let uri = eks_certificate_authority_identity(resource)?.uri(EKS_CERTIFICATE_AUTHORITIES_PATH);
    delete_eks_child(ctx, region, &uri).await
}

/// Whether Amazon EKS has finished taking the certificate authority a stack deleted out of
/// the cluster's trust bundle.
///
/// `DeleteCertificateAuthority` answers with the update that tracks the removal and that
/// service goes on reporting the authority — its distribution
/// [`EKS_CA_DISTRIBUTION_DELETING`] — until the trust is withdrawn, so the authority is still
/// there when the delete answers and the deletion is finished once that service no longer
/// holds it. Which is what keeps a teardown from deleting the CLUSTER the authority is still
/// trusted by while that is going on.
pub(crate) async fn eks_certificate_authority_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &EksChildIdentity,
) -> Result<Removal, Refusal> {
    match read_eks_certificate_authority(ctx, region, identity).await? {
        None => Ok(Removal::Gone),
        Some(authority) => Ok(Removal::Pending(
            authority
                .get("distributionStatus")
                .and_then(Value::as_str)
                .unwrap_or(EKS_CA_DISTRIBUTION_DELETING)
                .to_string(),
        )),
    }
}

/// The certificate authority Amazon EKS holds under `identity`, or `None` when it holds none.
async fn read_eks_certificate_authority(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &EksChildIdentity,
) -> Result<Option<Value>, Refusal> {
    read_eks_child(
        ctx,
        region,
        identity,
        EKS_CERTIFICATE_AUTHORITIES_PATH,
        EKS_CERTIFICATE_AUTHORITY_MEMBER,
    )
    .await
}

/// The pair that addresses one certificate authority: the cluster its declaration names and
/// the id Amazon EKS minted, which is the resource's physical id. The same reading every
/// child of a cluster is addressed by ([`eks_child_identity`]), under this type's own cluster
/// property.
pub(crate) fn eks_certificate_authority_identity(
    resource: &StoredResource,
) -> Result<EksChildIdentity, Refusal> {
    eks_child_identity(
        &resource.resource_type,
        Some(&resource.properties),
        &resource.physical_resource_id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a capability's create carries every property of the declaration under the member
    /// `CreateCapability` takes it as — the scalars under their own names, the configuration
    /// as the nested member document its kind's request shape spells, and nothing for the
    /// cluster or the name, which the URI and the physical id carry.
    ///
    /// Source for the member names: `CreateCapabilityRequest`
    /// (`smithy_query(query="operation",operation="CreateCapability")`), read through
    /// [`EKS_CAPABILITY_MEMBERS`].
    #[test]
    fn a_declared_capability_reaches_the_create_as_its_own_members() {
        // (case, the declared properties, the members the request must carry)
        let rows: &[(&str, Value, Value)] = &[
            (
                "a KRO capability, which takes no configuration at all",
                serde_json::json!({
                    "ClusterName": "platform",
                    "CapabilityName": "kro",
                    "Type": "KRO",
                    "RoleArn": "arn:aws:iam::000000000000:role/kro",
                    "DeletePropagationPolicy": "RETAIN",
                }),
                serde_json::json!({
                    "type": "KRO",
                    "roleArn": "arn:aws:iam::000000000000:role/kro",
                    "deletePropagationPolicy": "RETAIN",
                }),
            ),
            (
                "an ACK capability, whose configuration nests one member",
                serde_json::json!({
                    "ClusterName": "platform",
                    "Type": "ACK",
                    "RoleArn": "arn:aws:iam::000000000000:role/ack",
                    "DeletePropagationPolicy": "RETAIN",
                    "Configuration": { "Ack": { "EnableCrossNamespace": true } },
                }),
                serde_json::json!({
                    "type": "ACK",
                    "roleArn": "arn:aws:iam::000000000000:role/ack",
                    "deletePropagationPolicy": "RETAIN",
                    "configuration": { "ack": { "enableCrossNamespace": true } },
                }),
            ),
            (
                "an Argo CD capability, whose configuration nests a structure and a list",
                serde_json::json!({
                    "ClusterName": "platform",
                    "Type": "ARGOCD",
                    "RoleArn": "arn:aws:iam::000000000000:role/argocd",
                    "DeletePropagationPolicy": "RETAIN",
                    "Configuration": {
                        "ArgoCd": {
                            "Namespace": "argocd",
                            "AwsIdc": { "InstanceArn": "arn:aws:sso:::instance/ssoins-1" },
                            "RbacRoleMappings": [{ "Role": "ADMIN" }],
                        },
                    },
                }),
                serde_json::json!({
                    "type": "ARGOCD",
                    "roleArn": "arn:aws:iam::000000000000:role/argocd",
                    "deletePropagationPolicy": "RETAIN",
                    "configuration": {
                        "argoCd": {
                            "namespace": "argocd",
                            "awsIdc": { "instanceArn": "arn:aws:sso:::instance/ssoins-1" },
                            "rbacRoleMappings": [{ "role": "ADMIN" }],
                        },
                    },
                }),
            ),
        ];
        for (case, declared, expected) in rows {
            let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
            let mut request = Map::new();
            copy_members(&properties, EKS_CAPABILITY_MEMBERS, &mut request);
            if let Some(configuration) = properties.get(EKS_CAPABILITY_CONFIGURATION_PROPERTY) {
                request.insert(
                    "configuration".to_string(),
                    camel_cased(configuration, 0).expect("a bounded property document"),
                );
            }
            let actual = Value::Object(request);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected the members the create takes, got {actual:?}"
            );
        }
    }

    /// RULE: every property either type publishes is one its arm maps, so no declaration of
    /// either is refused for a property the arm would silently drop — and the create-only
    /// ones are properties of the type.
    #[test]
    fn the_mapped_and_create_only_properties_are_properties_of_their_type() {
        // (case, the type's mapped properties, the create-only ones)
        let rows: &[(&str, &[&str], &[&str])] = &[
            (
                EKS_CAPABILITY,
                EKS_CAPABILITY_MAPPED_PROPERTIES,
                EKS_CAPABILITY_REPLACEMENT_PROPERTIES,
            ),
            (
                EKS_CERTIFICATE_AUTHORITY,
                EKS_CERTIFICATE_AUTHORITY_MAPPED_PROPERTIES,
                EKS_CERTIFICATE_AUTHORITY_REPLACEMENT_PROPERTIES,
            ),
        ];
        for (case, mapped, create_only) in rows {
            let mut sorted = mapped.to_vec();
            sorted.sort_unstable();
            assert_eq!(
                &sorted, mapped,
                "case {case:?}: expected the mapped properties in sorted order, got {mapped:?}"
            );
            for property in *create_only {
                assert!(
                    mapped.contains(property),
                    "case {case:?}: expected the create-only {property} among the type's own \
                     properties, got {mapped:?}"
                );
            }
        }
        // The properties a change to is applied in place are properties of the capability,
        // and none of them is one a change to replaces it.
        for property in EKS_CAPABILITY_IN_PLACE_PROPERTIES {
            assert!(
                EKS_CAPABILITY_MAPPED_PROPERTIES.contains(property)
                    && !EKS_CAPABILITY_REPLACEMENT_PROPERTIES.contains(property),
                "case {property:?}: expected an updatable property of the capability, got the \
                 mapped {EKS_CAPABILITY_MAPPED_PROPERTIES:?} and the create-only \
                 {EKS_CAPABILITY_REPLACEMENT_PROPERTIES:?}"
            );
        }
    }
}
