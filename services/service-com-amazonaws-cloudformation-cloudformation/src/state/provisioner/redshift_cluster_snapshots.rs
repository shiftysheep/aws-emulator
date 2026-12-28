// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arm of Amazon Redshift's manual CLUSTER SNAPSHOT: the snapshot an
//! `AWS::Redshift::Snapshot` declares of a cluster. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`.
//!
//! The type states the snapshot's own identifier (`SnapshotIdentifier`, read through
//! `super::template::declared_name_property`), so the identifier the snapshot is taken under is
//! the one CloudFormation generated for a declaration that states none. What identifies the
//! RESOURCE is the ARN Amazon Redshift minted for the snapshot
//! (`Snapshot$SnapshotArn`), which is what this type's `Ref` returns and what every name its
//! ARN is read off answers — so that ARN becomes this resource's physical id, and the calls
//! that address the snapshot read the identifier back out of it
//! ([`addressed_snapshot_identifier`]). That identifier is the handle every call of that
//! service on a manual snapshot takes: `DescribeClusterSnapshots`, `ModifyClusterSnapshot`,
//! `RestoreFromClusterSnapshot` and `DeleteClusterSnapshot` each address one by it.
//!
//! The snapshot is taken in the service that OWNS it, which is the whole point of provisioning
//! it: a client's own `DescribeClusterSnapshots` after the stack reports `CREATE_COMPLETE` has
//! to report the snapshot the template declared, and a restore from it is a call on the
//! snapshot that service really holds.
//!
//! `CreateClusterSnapshot` answers the snapshot `creating` — that member's own documentation
//! says the create "returns status as `creating`" — and nothing can be restored from one in
//! that status, so the resource's creation is held open until Amazon Redshift reports it
//! `available` ([`cluster_snapshot_readiness`]); the DELETE waits for that same status, since
//! "the snapshot must be in the available state" to be deleted.

use super::*;

/// `AWS::Redshift::Snapshot`: the manual snapshot of a provisioned cluster that
/// `CreateClusterSnapshot` takes under the identifier the declaration states,
/// `DescribeClusterSnapshots` reports, `ModifyClusterSnapshot` re-dates and
/// `DeleteClusterSnapshot` removes — identified by the ARN Amazon Redshift minted for it, which
/// is what this type's `Ref` returns.
pub(crate) const REDSHIFT_SNAPSHOT: &str = "AWS::Redshift::Snapshot";

/// The member Amazon Redshift reports the ARN it minted for a snapshot under
/// (`smithy_query(query="shape", shape="Snapshot")`).
const SNAPSHOT_ARN_MEMBER: &str = "SnapshotArn";

/// The identifier the calls on a snapshot address it by, read off this resource's physical id.
///
/// A snapshot is identified by the ARN that service minted for it, and an Amazon Redshift
/// snapshot ARN is `arn:aws:redshift:<region>:<account>:snapshot:<cluster>/<snapshot>` — so the
/// identifier is the text past the last separator of that path. A physical id that is NOT an
/// ARN is the identifier itself, which is what a resource carries while its create is in flight
/// and what one whose create reported no ARN keeps ([`super::addressed_identifier`] is the same
/// reading for the families whose ARN ends at the identifier).
fn addressed_snapshot_identifier(physical_resource_id: &str) -> &str {
    let addressed = addressed_identifier(physical_resource_id);
    addressed.rsplit('/').next().unwrap_or(addressed)
}

/// The property the type states the snapshot's own identifier in, which is this resource's
/// physical id and the member every call below addresses the snapshot by.
pub(crate) const SNAPSHOT_IDENTIFIER_PROPERTY: &str = "SnapshotIdentifier";

/// The error code Amazon Redshift answers for a snapshot it does not hold:
/// `ClusterSnapshotNotFoundFault`'s own `awsQueryError` code
/// (`smithy_query(query="operation", operation="DeleteClusterSnapshot")`), which is what an
/// awsQuery client branches on.
const CLUSTER_SNAPSHOT_NOT_FOUND: &str = "ClusterSnapshotNotFound";

/// The property the type carries its own tag list in, which travels as the merged set this arm
/// pushes rather than as a member of the walk.
const TAGS_PROPERTY: &str = "Tags";

/// The property stating how long a manual snapshot is kept, which is the one member
/// `ModifyClusterSnapshot` carries beside the identifier.
const RETENTION_PROPERTY: &str = "ManualSnapshotRetentionPeriod";

/// The status a snapshot Amazon Redshift has finished taking is reported in: `available` is
/// the one a delete and a restore are accepted in (`Snapshot$Status`).
const SNAPSHOT_AVAILABLE: &str = "available";

/// The status a snapshot is still being TAKEN in, in which it holds no restorable copy yet:
/// `creating` is what the create answers (`Snapshot$Status` — `CreateClusterSnapshot` "returns
/// status as `creating`").
const SNAPSHOT_CREATING: &str = "creating";

/// The members `CreateClusterSnapshot` takes, from Amazon Redshift's own model
/// (`smithy_query(query="operation", operation="CreateClusterSnapshot")`), with the tag list's
/// element name from its list shape's member `@xmlName`
/// (`smithy_query(query="shape", shape="TagList")`).
///
/// This is the catalogue the declaration of the type is walked against: every property of the
/// type is one of these members' own names, so a property the catalogue does not carry is
/// refused rather than dropped ([`query_members`]).
const CREATE_CLUSTER_SNAPSHOT_MEMBERS: &[(&str, QueryMember)] = &[
    ("ClusterIdentifier", QueryMember::Scalar),
    (RETENTION_PROPERTY, QueryMember::Scalar),
    (SNAPSHOT_IDENTIFIER_PROPERTY, QueryMember::Scalar),
    (TAGS_PROPERTY, QueryMember::List("Tag")),
];

/// The declared properties the walk does NOT turn into a create member: the identifier this arm
/// pushes (it is the resource's physical id) and the tag list this arm merges with the ones
/// CloudFormation propagates.
const CLUSTER_SNAPSHOT_PROPERTIES_NOT_SENT: &[&str] =
    &[SNAPSHOT_IDENTIFIER_PROPERTY, TAGS_PROPERTY];

/// The SCALAR values Amazon Redshift reports for a snapshot that this resource publishes: the
/// ARN that service minted for it, read off the record it answered with under the name its own
/// `Snapshot` structure spells (`smithy_query(query="shape", shape="Snapshot")`).
///
/// The create's answer carries only what is true of a snapshot still being taken, so the rest
/// of the record is read again once that service reports the backup done
/// ([`cluster_snapshot_ready_attributes`]) rather than published as it was for an instant.
const CLUSTER_SNAPSHOT_REPORTED_ATTRIBUTES: &[&str] = &[SNAPSHOT_ARN_MEMBER];

/// The attributes one answered `<Snapshot>` record gives the resource, read off the owning
/// service's own report of it.
fn reported_attributes(answered: &str) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    let reported = xml_scalar_children(answered, "Snapshot");
    for attribute in CLUSTER_SNAPSHOT_REPORTED_ATTRIBUTES {
        if let Some(value) = reported.get(*attribute).and_then(scalar_text) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    attributes
}

/// Take the snapshot an `AWS::Redshift::Snapshot` declares, under the identifier the
/// declaration states.
///
/// The snapshot is taken in the service that OWNS it, so the cluster the declaration names is
/// resolved by Amazon Redshift exactly as it is for a client's own call: an identifier it holds
/// no cluster under, or a cluster in a state it will not snapshot, is that service's refusal —
/// which fails the resource and rolls the stack back rather than publishing a snapshot nothing
/// holds.
///
/// What the create ANSWERS replaces the identity CloudFormation had computed: the snapshot's
/// ARN is Amazon Redshift's to mint and it is what this type's `Ref` returns, so it becomes
/// this resource's physical id — and the calls that address the snapshot afterwards read the
/// identifier back out of it ([`addressed_snapshot_identifier`]).
pub(crate) async fn create_cluster_snapshot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut parameters = query_members(
        &resource.properties,
        CREATE_CLUSTER_SNAPSHOT_MEMBERS,
        // Every property of this type is its member's own name.
        &[],
        CLUSTER_SNAPSHOT_PROPERTIES_NOT_SENT,
        REDSHIFT_SNAPSHOT,
    )?;
    parameters.push((
        SNAPSHOT_IDENTIFIER_PROPERTY.to_string(),
        addressed_snapshot_identifier(&resource.physical_resource_id).to_string(),
    ));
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
        "CreateClusterSnapshot",
        &parameters,
    )
    .await?;
    let attributes = reported_attributes(&answered);
    let Some(arn) = attributes.get(SNAPSHOT_ARN_MEMBER).cloned() else {
        // The create answered 2xx without the ARN its output models. That ARN is this
        // resource's identity, so this is reported as a failure rather than recorded as a
        // resource identified by nothing.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "Amazon Redshift answered no {SNAPSHOT_ARN_MEMBER} for the snapshot it took"
            ),
        });
    };
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Whether Amazon Redshift has finished taking the snapshot this provisioner asked for.
///
/// The create answers the snapshot `creating`, in which it holds no restorable copy and no
/// restore of it is accepted, so the resource's creation is finished once that service reports
/// it `available`. A snapshot that is neither — one that service no longer holds, or one in a
/// status it will not come out of — is the resource's own failure.
pub(crate) async fn cluster_snapshot_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(reported) = describe_cluster_snapshot(ctx, region, physical_resource_id).await?
    else {
        return Ok(Readiness::Failed(format!(
            "Amazon Redshift holds no snapshot named {physical_resource_id}"
        )));
    };
    let status = reported
        .get("Status")
        .and_then(scalar_text)
        .unwrap_or_default();
    if status == SNAPSHOT_AVAILABLE {
        return Ok(Readiness::Ready);
    }
    if status == SNAPSHOT_CREATING {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(format!(
        "Amazon Redshift reports the snapshot {physical_resource_id} in status {status}"
    )))
}

/// Every value Amazon Redshift reports for the snapshot now that it reports the backup DONE:
/// what that service decided about it, which is what this resource publishes.
///
/// Read once the snapshot is `available` ([`cluster_snapshot_readiness`]), because that is when
/// the record is settled: the create answers a snapshot still being taken, whose status,
/// elapsed time and transferred size are all true for an instant only. Every SCALAR member of
/// the record is published — the type's read-only values are the ones that service fills in
/// — and nothing is composed here: a member it does not report gives no attribute.
pub(crate) async fn cluster_snapshot_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let mut attributes = BTreeMap::new();
    let Some(reported) = describe_cluster_snapshot(ctx, region, physical_resource_id).await? else {
        return Ok(attributes);
    };
    let Some(members) = reported.as_object() else {
        return Ok(attributes);
    };
    for (member, value) in members {
        if let Some(text) = scalar_text(value) {
            attributes.insert(member.clone(), text);
        }
    }
    Ok(attributes)
}

/// How often this module checks whether a snapshot it is waiting on has finished being taken,
/// and how many times.
///
/// The product is the longest a stack's deletion waits for ONE snapshot: an upper bound on the
/// wait, not a duration anything is owed. Amazon Redshift reports a snapshot `creating` and
/// makes it available a moment later (its own transition span), so the check is far shorter
/// than that moment and the whole wait is a small multiple of it — enough that a loaded machine
/// still gets there, and bounded so a `DeleteStack` of several snapshots cannot hold its
/// request open.
const SNAPSHOT_CHECK_INTERVAL: ::std::time::Duration = ::std::time::Duration::from_millis(25);
/// See [`SNAPSHOT_CHECK_INTERVAL`].
const SNAPSHOT_CHECKS: usize = 240;

/// Apply a CHANGED declaration of the type to the snapshot the stack already has.
///
/// `ModifyClusterSnapshot` "modifies the settings for a snapshot" — its retention period, and
/// nothing else — so a deployment that states that differently reaches that service as that one
/// call, on the snapshot the stack took. A change to WHAT the snapshot is of is refused rather
/// than quietly dropped: a snapshot is a copy of one cluster's data at one instant, and this
/// emulator takes no replacement, so the stack never reports a snapshot of a cluster other than
/// the one its declaration names.
pub(crate) async fn update_cluster_snapshot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    if resource.properties.get("ClusterIdentifier") != declared.get("ClusterIdentifier") {
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not change the ClusterIdentifier property of an existing \
                 {REDSHIFT_SNAPSHOT}, which Amazon Redshift answers by taking another snapshot; \
                 the resource was left as it is."
            ),
        });
    }
    let Some(retention) = declared.get(RETENTION_PROPERTY) else {
        // The declaration no longer states a retention period, which that call has no way to
        // unset: a member a request omits leaves the snapshot's own value in place.
        if resource.properties.get(RETENTION_PROPERTY).is_some() {
            return Err(Refusal {
                code: NOT_IMPLEMENTED.to_string(),
                message: format!(
                    "this emulator does not apply the removal of the {RETENTION_PROPERTY} \
                     property of an existing {REDSHIFT_SNAPSHOT}, which Amazon Redshift's \
                     ModifyClusterSnapshot has no member to unset; the resource was left as it \
                     is."
                ),
            });
        }
        return Ok(Some(Created::attributes(BTreeMap::new())));
    };
    let parameters = vec![
        (
            SNAPSHOT_IDENTIFIER_PROPERTY.to_string(),
            addressed_snapshot_identifier(&resource.physical_resource_id).to_string(),
        ),
        (RETENTION_PROPERTY.to_string(), attribute_text(retention)),
    ];
    let answered = call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "ModifyClusterSnapshot",
        &parameters,
    )
    .await?;
    Ok(Some(Created::attributes(reported_attributes(&answered))))
}

/// Delete the snapshot a stack took, addressed by the identifier inside this resource's
/// physical id. A snapshot Amazon Redshift no longer holds (`ClusterSnapshotNotFound`) is
/// already in the state the delete asks for.
///
/// "The snapshot must be in the available state" to be deleted, so a snapshot still being taken
/// is one that service refuses the delete of: the delete waits for it to be available first —
/// the position a rollback of a stack whose snapshot was still `creating` is in — and gives up
/// waiting after a bounded number of checks, which leaves the refusal that service answers as
/// this resource's reported failure rather than inventing one here.
pub(crate) async fn delete_cluster_snapshot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    for _ in 0..SNAPSHOT_CHECKS {
        match cluster_snapshot_readiness(ctx, region, physical_resource_id).await {
            Ok(Readiness::Pending(_)) => {}
            Ok(_) | Err(_) => break,
        }
        ::tokio::time::sleep(SNAPSHOT_CHECK_INTERVAL).await;
    }
    let parameters = vec![(
        SNAPSHOT_IDENTIFIER_PROPERTY.to_string(),
        addressed_snapshot_identifier(physical_resource_id).to_string(),
    )];
    match call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "DeleteClusterSnapshot",
        &parameters,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == CLUSTER_SNAPSHOT_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The snapshot's configuration as Amazon Redshift reports it, for drift detection and for the
/// readiness walk above. A snapshot it no longer holds (`ClusterSnapshotNotFound`) was deleted,
/// as is an answer that carries no record of one at all.
///
/// A snapshot is reported as a STRUCTURE whose scalar members carry the cluster it was taken
/// of, its retention period and its status, so those members are the actual configuration the
/// declared one is compared against ([`super::drift`]).
pub(crate) async fn describe_cluster_snapshot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let parameters = vec![(
        SNAPSHOT_IDENTIFIER_PROPERTY.to_string(),
        addressed_snapshot_identifier(physical_resource_id).to_string(),
    )];
    match call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "DescribeClusterSnapshots",
        &parameters,
    )
    .await
    {
        Ok(answered) => {
            let reported = xml_scalar_children(&answered, "Snapshot");
            Ok((!reported.is_empty()).then(|| Value::Object(reported)))
        }
        Err(refusal) if refusal.code == CLUSTER_SNAPSHOT_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}
