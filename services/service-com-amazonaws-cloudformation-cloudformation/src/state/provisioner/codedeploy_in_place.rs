// SPDX-License-Identifier: CC0-1.0

//! Applying a CHANGED declaration to a CodeDeploy resource the stack ALREADY has, and
//! reconciling the tags it carries.
//!
//! One file of [`super`]'s per-type arms, beside the CREATE, delete and read arms of the same
//! three types ([`super::network_and_delivery::certificates_and_dns`]): what a changed
//! declaration asks of CodeDeploy is a concern of its own, and the catalogues saying how each
//! property reaches that service are already stated once beside the creates, so the arms here
//! send the declaration through the same reading.
//!
//! ## The rule this file carries
//!
//! A property the owning service publishes a call to write on a resource that EXISTS is
//! applied to the resource the stack created rather than replacing it: an
//! `AWS::CodeDeploy::DeploymentGroup` whose instance-selection, deployment-style, rollback or
//! trigger configuration changes is changed where it stands by `UpdateDeploymentGroup` — the
//! call a client makes for the same change — so the group keeps its `deploymentGroupId` and
//! everything CodeDeploy recorded about it. An `AWS::CodeDeploy::Application`'s only mutable
//! property is its tag set, which every type's tags reach that service by the tagging calls
//! below rather than by any update of the resource itself, so a tag-only change asks nothing
//! else of CodeDeploy and the application keeps its `applicationId`.
//!
//! The properties that CANNOT be changed on either resource — an application's
//! `ComputePlatform`, a group's `ApplicationName`, and each resource's own NAME — are stated
//! as such where every type's create-only properties are
//! ([`crate::state::template::replacement_properties`]), so a declaration restating one of
//! them REPLACES the resource and never reaches here.

use super::*;

/// Apply a CHANGED `AWS::CodeDeploy::Application` declaration to the application the stack
/// already has.
///
/// `UpdateApplication` is the one call CodeDeploy publishes about an application that exists,
/// and the only thing it takes is a NEW NAME — which is this resource's identity and so a
/// replacement rather than a change ([`crate::state::template::name_property`]) — so a change
/// that reaches here states no member of any call: what is left of the type is its
/// `ComputePlatform`, which that service fixes when the application is created and this
/// emulator therefore reports as create-only, and its `Tags`, which are reconciled through
/// CodeDeploy's own tagging calls ([`retag_codedeploy_application`]) exactly as every other
/// type's are.
///
/// The application keeps the `applicationId` CodeDeploy minted for it, because nothing of it
/// is created again.
pub(super) fn update_codedeploy_application() -> Created {
    Created::default()
}

/// Apply a CHANGED `AWS::CodeDeploy::DeploymentGroup` declaration to the group the stack
/// already has, through CodeDeploy's own `UpdateDeploymentGroup`.
///
/// That call takes the group's identity — the application it belongs to and the name it
/// carries now (`currentDeploymentGroupName`) — beside every member the create takes, so the
/// declaration travels through the SAME reading the create sends it through
/// ([`codedeploy_request`] over [`CODEDEPLOY_DEPLOYMENT_GROUP_MEMBERS`]) and the group is
/// changed where it stands: it keeps the `deploymentGroupId` that service minted and the
/// stack goes on publishing the name it was created under.
///
/// The group's `Deployment` property is no member of that call, exactly as it is no member of
/// the create: it is an application revision to deploy to the group, so a declaration that
/// states a revision the group was not last deployed with is a `CreateDeployment` of its own
/// — the same second call a client makes ([`create_codedeploy_deployment`]).
///
/// Its `Tags` are no member either; the set the group is to end up carrying is reconciled in
/// [`retag_codedeploy_deployment_group`].
pub(super) async fn update_codedeploy_deployment_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let asked = StoredResource {
        properties: declared.clone(),
        ..resource.clone()
    };
    let application = codedeploy_application_of(&asked)?;
    let mut request = codedeploy_request(
        declared,
        CODEDEPLOY_DEPLOYMENT_GROUP_MEMBERS,
        CODEDEPLOY_DEPLOYMENT_GROUP_PROPERTIES_NOT_SENT,
        CODEDEPLOY_DEPLOYMENT_GROUP,
    )?;
    request.insert(
        "applicationName".to_string(),
        Value::String(application.clone()),
    );
    request.insert(
        "currentDeploymentGroupName".to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    call_codedeploy(
        ctx,
        region,
        "UpdateDeploymentGroup",
        &Value::Object(request),
    )
    .await?;
    // The revision the declaration asks for, where it asks for one this group was not last
    // deployed with: deploying the same revision again would be a second deployment nothing
    // declared.
    let revision = declared.get("Deployment");
    if let Some(revision) = revision.filter(|revision| {
        resource.properties.get("Deployment") != Some(*revision)
    }) {
        create_codedeploy_deployment(
            ctx,
            region,
            &application,
            &resource.physical_resource_id,
            revision,
        )
        .await?;
    }
    // The group's identity is the pair the stack already records, so there is no identifier to
    // adopt from the answer.
    Ok(Created::attributes(BTreeMap::new()))
}

/// Bring the tags of the application a resource record names to the ones this deployment gives
/// it, through CodeDeploy's own `TagResource` and `UntagResource`.
///
/// `CreateApplication`'s `tags` list applies to the application that call creates and to none
/// that already exists, and `UpdateApplication` carries no tag member at all — so this is the
/// one place the set an application is to end up carrying, the tags CloudFormation gives the
/// resource included ([`tags_of`]), is reconciled.
pub(super) async fn retag_codedeploy_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    if resource.physical_resource_id.is_empty() {
        return Ok(());
    }
    let arn = codedeploy_application_arn(region, &resource.physical_resource_id);
    reconcile_codedeploy_tags(ctx, region, &arn, declared, propagated).await
}

/// The same for the deployment group a resource record names, addressed by the ARN CodeDeploy
/// knows it under — which carries the pair that identifies a group, its application and its own
/// name.
///
/// `CreateDeploymentGroup`'s `tags` list applies to the group that call creates and to none
/// that already exists, and `UpdateDeploymentGroup` carries no tag member at all, so this is
/// the one place the set a group is to end up carrying is reconciled.
pub(super) async fn retag_codedeploy_deployment_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    if resource.physical_resource_id.is_empty() {
        return Ok(());
    }
    let asked = StoredResource {
        properties: declared.clone(),
        ..resource.clone()
    };
    let arn = codedeploy_deployment_group_arn(
        region,
        &codedeploy_application_of(&asked)?,
        &resource.physical_resource_id,
    );
    reconcile_codedeploy_tags(ctx, region, &arn, declared, propagated).await
}

/// CodeDeploy's ARN namespace, which its own model carries as `awsService.arnNamespace`
/// (`codedeploy`) — the service segment of every ARN it forms.
const CODEDEPLOY_ARN_NAMESPACE: &str = "codedeploy";

/// The ARN of one APPLICATION, which is what every tagging call of that service addresses one
/// by: `arn:aws:codedeploy:<region>:<account>:application:<applicationName>`, the form the
/// CodeDeploy User Guide gives an application resource — built around the name the application
/// is keyed by, which is this resource's physical id.
fn codedeploy_application_arn(region: &str, application_name: &str) -> String {
    ::emulator_server::emulator_arn(
        CODEDEPLOY_ARN_NAMESPACE,
        region,
        &format!("application:{application_name}"),
    )
}

/// The ARN of one DEPLOYMENT GROUP:
/// `arn:aws:codedeploy:<region>:<account>:deploymentgroup:<applicationName>/<deploymentGroupName>`,
/// the form that same guide gives a deployment-group resource — a group being named INSIDE its
/// application, which is why its ARN carries both names.
fn codedeploy_deployment_group_arn(
    region: &str,
    application_name: &str,
    deployment_group_name: &str,
) -> String {
    ::emulator_server::emulator_arn(
        CODEDEPLOY_ARN_NAMESPACE,
        region,
        &format!("deploymentgroup:{application_name}/{deployment_group_name}"),
    )
}

/// The reconciliation both arms above perform, over the ARN each addresses its resource by:
/// the tags CodeDeploy holds for it, read through `ListTagsForResource`, brought to the set
/// this deployment gives the resource by that service's `TagResource` and `UntagResource`.
///
/// Written once because a tag set is a map from key to value and the arithmetic is the same
/// for both types ([`tag_delta`]): only the ARN differs. A key outside the set is one this
/// deployment no longer gives the resource and is dropped, one in it with another value is
/// re-valued, and where the two sets already agree nothing is called at all — which is what
/// makes this safe to ask on every deployment. A resource CodeDeploy no longer holds has no
/// tags to reconcile.
///
/// Every one of those three calls spells its members in UPPER camel (`ResourceArn`, `Tags`,
/// `TagKeys`), which is this service's one departure from the lower-camel members the rest of
/// its API takes (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,\
/// UntagResource")`).
async fn reconcile_codedeploy_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let listed = match call_codedeploy(
        ctx,
        region,
        "ListTagsForResource",
        &serde_json::json!({ "ResourceArn": arn }),
    )
    .await
    {
        Ok(answer) => answer,
        Err(refusal)
            if refusal.code == APPLICATION_DOES_NOT_EXIST
                || refusal.code == DEPLOYMENT_GROUP_DOES_NOT_EXIST =>
        {
            return Ok(())
        }
        Err(refusal) => return Err(refusal),
    };
    let held: Vec<(String, String)> = listed
        .get("Tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    Some((
                        tag.get(UPPER_CASED_TAG.0).and_then(scalar_text)?,
                        tag.get(UPPER_CASED_TAG.1).and_then(scalar_text)?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        call_codedeploy(
            ctx,
            region,
            "TagResource",
            &serde_json::json!({
                "ResourceArn": arn,
                "Tags": tags_as_list(&added, UPPER_CASED_TAG),
            }),
        )
        .await?;
    }
    if !removed.is_empty() {
        call_codedeploy(
            ctx,
            region,
            "UntagResource",
            &serde_json::json!({
                "ResourceArn": arn,
                "TagKeys": tag_keys_as_list(&removed),
            }),
        )
        .await?;
    }
    Ok(())
}
