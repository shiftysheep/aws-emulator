// SPDX-License-Identifier: CC0-1.0

//! The TAGS AWS Systems Manager holds on a resource a stack already created, brought to the
//! set the deployment in flight gives it. One file of [`super`]'s per-type arms, reached by
//! [`super::Provisioner::retag`].
//!
//! That service takes a tag set on the call that CREATES a resource of these types
//! (`PutParameter$Tags`, `CreateDocument$Tags`, `CreateMaintenanceWindow$Tags`,
//! `CreateOpsItem$Tags`), and that set applies to the resource THAT CALL creates: no call
//! that changes a resource which already exists carries one — `PutParameter` refuses tags
//! beside `Overwrite` outright, and `UpdateDocument`, `UpdateMaintenanceWindow` and
//! `UpdateOpsItem` publish no tag member at all. "To add tags to an existing Systems Manager
//! parameter, use the AddTagsToResource operation" (`PutParameter$Tags`), so the tags of such
//! a resource are that service's own `AddTagsToResource` ("adds or overwrites one or more
//! tags for the specified resource") and `RemoveTagsFromResource` ("removes tag keys from the
//! specified resource"), and `ListTagsForResource` reads the set that is in force — which is
//! what makes this reconciliation a DELTA rather than a blind write.
//!
//! One arm for every type of this emulator whose tags live in that tag plane, because the
//! arithmetic and the three calls are the same for all of them: all three address a resource
//! by the pair `(ResourceType, ResourceId)` (`smithy_query(query="operation",
//! operation="AddTagsToResource,ListTagsForResource,RemoveTagsFromResource")`), so only that
//! pair is per type ([`tagged_resource`]).

use super::*;

/// The two members every call of this tag plane addresses its resource by: the
/// `ResourceTypeForTagging` value naming the kind of resource, and the id of the one resource
/// of that kind — "for the Document and Parameter values, use the name of the resource"
/// (`AddTagsToResourceRequest$ResourceId`).
const RESOURCE_TYPE_MEMBER: &str = "ResourceType";
const RESOURCE_ID_MEMBER: &str = "ResourceId";

/// The three operations of that tag plane, by name.
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const ADD_TAGS_TO_RESOURCE: &str = "AddTagsToResource";
const REMOVE_TAGS_FROM_RESOURCE: &str = "RemoveTagsFromResource";

/// The member `ListTagsForResource` answers the set in force under
/// (`ListTagsForResourceResult$TagList`), whose entries are the same `[{Key, Value}]`
/// structures a declaration's own `Tags` property is written as.
const TAG_LIST_MEMBER: &str = "TagList";

/// The member `AddTagsToResource` takes the tags to write under, and the one
/// `RemoveTagsFromResource` takes the keys to drop under.
const TAGS_MEMBER: &str = "Tags";
const TAG_KEYS_MEMBER: &str = "TagKeys";

/// The error code Systems Manager answers a tag call whose `(ResourceType, ResourceId)` names
/// no resource this Region holds with ("The resource ID isn't valid. Verify that you entered
/// the correct ID and try again").
const INVALID_RESOURCE_ID: &str = "InvalidResourceId";

/// The `ResourceTypeForTagging` value a resource of this type is tagged under and the
/// `ResourceId` that names the one resource — and `None` for every type whose tags do NOT
/// live in this tag plane, which is what decides whether [`retag_ssm_resource`] is the arm at
/// all.
///
/// The id is read off the identifier the STACK published for the resource rather than
/// remembered beside it, so the id the tagging calls use and the one `Ref` returns cannot
/// drift apart: a parameter's and a document's are their names, a maintenance window's is the
/// `mw-…` id its create minted, and an OpsItem's is the `oi-…` id inside the ARN its create
/// answered ([`ssm_ops_items::minted_id`]) — "for an OpsItem, use the ID of the resource"
/// (`AddTagsToResourceRequest$ResourceId`).
fn tagged_resource(
    provisioner: Provisioner,
    resource: &StoredResource,
) -> Option<(&'static str, String)> {
    let published = resource.physical_resource_id.as_str();
    Some(match provisioner {
        Provisioner::SsmParameter => ("Parameter", published.to_string()),
        Provisioner::SsmDocument => ("Document", published.to_string()),
        Provisioner::SsmMaintenanceWindow => ("MaintenanceWindow", published.to_string()),
        Provisioner::SsmOpsItem => ("OpsItem", ssm_ops_items::minted_id(published).to_string()),
        _ => return None,
    })
}

/// Bring the tags of the AWS Systems Manager resource `resource` names to the set this
/// deployment gives it, through that service's own `AddTagsToResource` and
/// `RemoveTagsFromResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this
/// deployment no longer gives the resource and is removed, and one in it with another value is
/// re-valued. Where the two sets already agree nothing is called at all, which is what makes
/// this safe to ask on every deployment.
///
/// A resource that service no longer holds under the published id (`InvalidResourceId`) has no
/// tags to reconcile, exactly as one whose stack never got as far as creating it has none.
pub(super) async fn retag_ssm_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    provisioner: Provisioner,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some((resource_type, resource_id)) = tagged_resource(provisioner, resource) else {
        return Ok(());
    };
    if resource_id.is_empty() {
        return Ok(());
    }
    let Some(held) = listed_tags(ctx, region, resource_type, &resource_id).await? else {
        return Ok(());
    };
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    // Neither call may carry a key in the namespace Amazon Web Services keeps for the tags IT
    // sets ([`is_reserved_tag_key`]), so the halves this applies are the keys a tagging call
    // may name — the same bound the Amazon RDS reconciliation beside it holds its two halves to
    // ([`rds_tags::retag_rds_resource`]).
    //
    // The tags in that namespace are set from INSIDE the services that own them: the three
    // `aws:cloudformation:*` records a resource carries travel with the create that made it and
    // state whose the resource is, which is fixed for as long as it is the same resource. They
    // are not a deployment's to write or to drop, so a stack is not failed over a tag
    // CloudFormation adds of its own accord, and one a resource carries that this deployment
    // did not give it stays where it is.
    let added: Vec<(String, String)> = added
        .into_iter()
        .filter(|(key, _)| !is_reserved_tag_key(key))
        .collect();
    let removed: Vec<String> = removed
        .into_iter()
        .filter(|key| !is_reserved_tag_key(key))
        .collect();
    if !added.is_empty() {
        let mut request = addressed(resource_type, &resource_id);
        request.insert(
            TAGS_MEMBER.to_string(),
            tags_as_list(&added, UPPER_CASED_TAG),
        );
        call_ssm(
            ctx,
            region,
            ADD_TAGS_TO_RESOURCE,
            &Value::Object(request),
        )
        .await?;
    }
    if !removed.is_empty() {
        let mut request = addressed(resource_type, &resource_id);
        request.insert(TAG_KEYS_MEMBER.to_string(), tag_keys_as_list(&removed));
        call_ssm(
            ctx,
            region,
            REMOVE_TAGS_FROM_RESOURCE,
            &Value::Object(request),
        )
        .await?;
    }
    Ok(())
}

/// The tag set Systems Manager reports for the resource the pair names, as the ordered pairs
/// the reconciliation compares ([`tag_delta`]) — and `None` when that service holds no
/// resource under the pair at all.
///
/// `TagList` is answered as a list of `Tag` structures spelling `Key` and `Value`, which is the
/// same shape a declaration's own `Tags` property is written in, so one reader serves both
/// sides ([`declared_key_value_pairs`]).
async fn listed_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_type: &str,
    resource_id: &str,
) -> Result<Option<Vec<(String, String)>>, Refusal> {
    let request = Value::Object(addressed(resource_type, resource_id));
    match call_ssm(ctx, region, LIST_TAGS_FOR_RESOURCE, &request).await {
        Ok(answered) => Ok(Some(declared_key_value_pairs(
            answered.get(TAG_LIST_MEMBER),
        ))),
        // Judged on the error CODE, never on the message, which this refusal does not carry.
        Err(refusal) if refusal.code == INVALID_RESOURCE_ID => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The pair every call of this tag plane addresses its resource by, as the two members its
/// request takes them under.
fn addressed(resource_type: &str, resource_id: &str) -> Map<String, Value> {
    let mut request = Map::new();
    request.insert(
        RESOURCE_TYPE_MEMBER.to_string(),
        Value::String(resource_type.to_string()),
    );
    request.insert(
        RESOURCE_ID_MEMBER.to_string(),
        Value::String(resource_id.to_string()),
    );
    request
}
