// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arm of Amazon Redshift's USAGE LIMIT: the limit an
//! `AWS::Redshift::UsageLimit` declares on one feature of one cluster. One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`.
//!
//! A usage limit carries no name of its own: Amazon Redshift MINTS its identifier
//! (`UsageLimit$UsageLimitId`) when it creates one, and `DescribeUsageLimits`,
//! `ModifyUsageLimit` and `DeleteUsageLimit` each address one by it. What identifies the
//! RESOURCE is the ARN Amazon Redshift holds the limit under
//! (`arn:aws:redshift:<region>:<account>:usagelimit:<identifier>`), which is what this type's
//! `Ref` returns and what every name its ARN is read off answers — so that ARN becomes this
//! resource's physical id ([`create_usage_limit`]), replacing the one the naming rules computed
//! before the resource existed, and the calls that address the limit read the identifier back
//! out of it by the helper every ARN-identified family of this front door shares
//! ([`super::addressed_identifier`]).
//!
//! The type's properties are `CreateUsageLimit`'s own members ([`CREATE_USAGE_LIMIT_MEMBERS`]):
//! the cluster the limit is on, the feature and the kind of limit it bounds, the amount and the
//! period it is measured over, what that service does when the limit is breached, and the tag
//! list this arm merges with the tags CloudFormation propagates. The cluster is resolved by
//! Amazon Redshift exactly as it is for a client's own call, so an identifier it holds no
//! cluster under is that service's refusal on this resource rather than a limit on nothing.
//!
//! Only the amount and the breach action can change on a limit that exists —
//! `ModifyUsageLimit` carries those two beside the id — so a declaration restating the cluster,
//! the feature, the kind or the period asks for a different limit and is refused rather than
//! silently dropped ([`update_usage_limit`]).

use super::*;

/// `AWS::Redshift::UsageLimit`: the "usage limit object for a cluster" that
/// `CreateUsageLimit` creates under an identifier Amazon Redshift mints,
/// `DescribeUsageLimits` reports, `ModifyUsageLimit` changes and `DeleteUsageLimit` removes —
/// identified by the ARN that service holds it under, which is what this type's `Ref` returns.
pub(crate) const REDSHIFT_USAGE_LIMIT: &str = "AWS::Redshift::UsageLimit";

/// The ARN Amazon Redshift holds a usage limit under:
/// `arn:aws:redshift:<region>:<account>:usagelimit:<identifier>`.
///
/// The resource-type segment is the one the Amazon Redshift Cluster Management Guide's ARN
/// construction reference gives a usage limit, beside the `cluster`, `snapshot`,
/// `parametergroup` and `subnetgroup` segments that service's other resources carry; the
/// account and the partition are the emulator's own, from the one helper every ARN this
/// emulator mints is built by.
fn usage_limit_arn(region: &str, usage_limit_id: &str) -> String {
    ::emulator_server::emulator_arn(
        // Amazon Redshift's own ARN namespace, which its model carries as
        // `awsService.arnNamespace` and which is its signing name too.
        REDSHIFT_SIGNING_NAME,
        region,
        &format!("usagelimit:{usage_limit_id}"),
    )
}

/// The member Amazon Redshift reports the identifier it minted for a limit under, which is the
/// identifier inside this resource's physical id and the member every call below addresses the
/// limit by.
const USAGE_LIMIT_ID_MEMBER: &str = "UsageLimitId";

/// The error code Amazon Redshift answers for a usage limit it does not hold:
/// `UsageLimitNotFoundFault`'s own `awsQueryError` code
/// (`smithy_query(query="operation", operation="DeleteUsageLimit")`), which is what an
/// awsQuery client branches on.
const USAGE_LIMIT_NOT_FOUND: &str = "UsageLimitNotFound";

/// The property the type carries its own tag list in, which travels as the merged set this arm
/// pushes rather than as a member of the walk.
const TAGS_PROPERTY: &str = "Tags";

/// The members `CreateUsageLimit` takes, from Amazon Redshift's own model
/// (`smithy_query(query="operation", operation="CreateUsageLimit")`), with the tag list's
/// element name from its list shape's member `@xmlName`
/// (`smithy_query(query="shape", shape="TagList")`).
///
/// This is the catalogue the declaration of the type is walked against: every property of the
/// type is one of these members' own names, so a property the catalogue does not carry is
/// refused rather than dropped ([`query_members`]).
const CREATE_USAGE_LIMIT_MEMBERS: &[(&str, QueryMember)] = &[
    ("Amount", QueryMember::Scalar),
    ("BreachAction", QueryMember::Scalar),
    ("ClusterIdentifier", QueryMember::Scalar),
    ("FeatureType", QueryMember::Scalar),
    ("LimitType", QueryMember::Scalar),
    ("Period", QueryMember::Scalar),
    (TAGS_PROPERTY, QueryMember::List("Tag")),
];

/// The members `ModifyUsageLimit` takes beside the id
/// (`smithy_query(query="operation", operation="ModifyUsageLimit")`): the amount the limit
/// bounds and what Amazon Redshift does when it is breached.
const MODIFY_USAGE_LIMIT_MEMBERS: &[(&str, QueryMember)] = &[
    ("Amount", QueryMember::Scalar),
    ("BreachAction", QueryMember::Scalar),
];

/// The properties of the type Amazon Redshift fixes when it creates the limit: WHAT is
/// bounded, on which cluster, and over which period. That service publishes no call that
/// re-points an existing limit, so a declaration restating one of them asks for a different
/// limit.
const USAGE_LIMIT_CREATE_ONLY_PROPERTIES: &[&str] =
    &["ClusterIdentifier", "FeatureType", "LimitType", "Period"];

/// The declared property the walk does NOT turn into a create member: the tag list this arm
/// merges with the ones CloudFormation propagates. The type states no name property at all —
/// the identifier is the one Amazon Redshift mints — so there is none to leave out.
const USAGE_LIMIT_PROPERTIES_NOT_SENT: &[&str] = &[TAGS_PROPERTY];

/// Create the usage limit an `AWS::Redshift::UsageLimit` declares.
///
/// The limit is created in the service that OWNS it, so the cluster the declaration names is
/// resolved by Amazon Redshift exactly as it is for a client's own call: an identifier it holds
/// no cluster under, or a second limit on the same feature of the same cluster, is that
/// service's refusal — which fails the resource and rolls the stack back rather than publishing
/// a limit nothing holds.
///
/// What the create ANSWERS replaces the identity CloudFormation had computed: the limit's id is
/// Amazon Redshift's to mint, and the ARN that service holds the limit under — built around
/// that id — is what this type's `Ref` returns, so it becomes this resource's physical id and
/// the calls that address the limit afterwards read the id back out of it.
pub(crate) async fn create_usage_limit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut parameters = query_members(
        &resource.properties,
        CREATE_USAGE_LIMIT_MEMBERS,
        // Every property of this type is its member's own name.
        &[],
        USAGE_LIMIT_PROPERTIES_NOT_SENT,
        REDSHIFT_USAGE_LIMIT,
    )?;
    push_tag_list(
        &mut parameters,
        TAGS_PROPERTY,
        "Tag",
        &tags_of(&resource.properties, propagated),
    );
    let answered = call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "CreateUsageLimit",
        &parameters,
    )
    .await?;
    let Some(usage_limit_id) =
        xml_element(&answered, USAGE_LIMIT_ID_MEMBER).filter(|id| !id.is_empty())
    else {
        // The create answered 2xx without the identifier its output models. That identifier is
        // this resource's identity, so this is reported as a failure rather than recorded as a
        // resource identified by nothing.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "Amazon Redshift answered no {USAGE_LIMIT_ID_MEMBER} for the usage limit it \
                 created"
            ),
        });
    };
    Ok(Created {
        physical_resource_id: Some(usage_limit_arn(region, &usage_limit_id)),
        attributes: BTreeMap::from([(USAGE_LIMIT_ID_MEMBER.to_string(), usage_limit_id)]),
    })
}

/// Apply a CHANGED declaration of the type to the limit the stack already has.
///
/// `ModifyUsageLimit` carries the amount and the breach action beside the id, so a deployment
/// that states either differently reaches that service as that one call, on the limit the stack
/// created, and the limit keeps the id its `Ref` publishes. A change to WHAT is bounded is
/// REFUSED rather than quietly dropped ([`USAGE_LIMIT_CREATE_ONLY_PROPERTIES`]): AWS applies
/// such a change by replacing the limit, and this emulator creates no replacement, so the stack
/// never reports a limit bounding something other than what its declaration asks for. A
/// declaration whose only change is its tags reaches this with nothing to do: the tag set
/// travels on its own ([`Provisioner::retag`]).
pub(crate) async fn update_usage_limit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    if let Some(replaced) = USAGE_LIMIT_CREATE_ONLY_PROPERTIES
        .iter()
        .find(|property| resource.properties.get(**property) != declared.get(**property))
    {
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not change the {replaced} property of an existing \
                 {REDSHIFT_USAGE_LIMIT}, which Amazon Redshift answers by replacing the usage \
                 limit; the resource was left as it is."
            ),
        });
    }
    let mut parameters = query_members(
        declared,
        MODIFY_USAGE_LIMIT_MEMBERS,
        &[],
        // The members the modify does not carry are left out of the walk rather than refused:
        // the check above has already decided that none of them CHANGED.
        &[
            TAGS_PROPERTY,
            "ClusterIdentifier",
            "FeatureType",
            "LimitType",
            "Period",
        ],
        REDSHIFT_USAGE_LIMIT,
    )?;
    parameters.push((
        USAGE_LIMIT_ID_MEMBER.to_string(),
        addressed_identifier(&resource.physical_resource_id).to_string(),
    ));
    let answered = call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "ModifyUsageLimit",
        &parameters,
    )
    .await?;
    let reported = xml_element(&answered, USAGE_LIMIT_ID_MEMBER).unwrap_or_default();
    Ok(Some(Created::attributes(BTreeMap::from([(
        USAGE_LIMIT_ID_MEMBER.to_string(),
        reported,
    )]))))
}

/// Delete the usage limit a stack created, addressed by the id inside this resource's physical
/// id. A limit Amazon Redshift no longer holds (`UsageLimitNotFound`) is already in the state
/// the delete asks for.
pub(crate) async fn delete_usage_limit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let parameters = vec![(
        USAGE_LIMIT_ID_MEMBER.to_string(),
        addressed_identifier(physical_resource_id).to_string(),
    )];
    match call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "DeleteUsageLimit",
        &parameters,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == USAGE_LIMIT_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The limit's configuration as Amazon Redshift reports it, for drift detection. A limit it no
/// longer holds (`UsageLimitNotFound`) was deleted, as is an answer that carries no record of
/// one at all.
///
/// Its scalar members are read the way every other awsQuery record's are, which covers every
/// property a declaration can drift in under the same name (`Amount`, `BreachAction`,
/// `ClusterIdentifier`, `FeatureType`, `LimitType`, `Period`); `Tags` is reported as a
/// structure list rather than as a scalar, so it takes no part in the comparison — the position
/// every other arm whose tags are reconciled on their own is in.
pub(crate) async fn describe_usage_limit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let parameters = vec![(
        USAGE_LIMIT_ID_MEMBER.to_string(),
        addressed_identifier(physical_resource_id).to_string(),
    )];
    match call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "DescribeUsageLimits",
        &parameters,
    )
    .await
    {
        Ok(answered) => {
            // One record per limit, each a `<member>`: `DescribeUsageLimits`' own
            // `UsageLimits` list carries no member `@xmlName`
            // (`smithy_query(query="shape", shape="UsageLimits")`), so the awsQuery default is
            // what each record is written under — unlike the create's answer, whose members are
            // the result's own.
            let reported = xml_scalar_children(&answered, "member");
            Ok((!reported.is_empty()).then(|| Value::Object(reported)))
        }
        Err(refusal) if refusal.code == USAGE_LIMIT_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}
