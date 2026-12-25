// SPDX-License-Identifier: CC0-1.0

//! Which deployment TARGETS a deployment group resolves, and the id each of them
//! is reported under.
//!
//! The one place a deployment's target snapshot is built from its group: what the
//! group selects per compute platform ([`deployment_targets`]) and, for the one
//! platform whose target the group alone cannot name, the id read out of the
//! revision itself ([`name_lambda_targets`]). How a resolved target is then
//! REPORTED — its status, its per-platform detail and the ARN of the resource it
//! names — is [`super::deployment_target_records`]'s, which every reader of a
//! target answers from.

use super::*;

/// The deployment targets `group` selects, as this emulator can resolve them,
/// in resolution order.
///
/// CodeDeploy resolves a deployment's targets from its deployment group, and a
/// deployment that resolves none runs to `Failed` rather than reporting success
/// for a revision that reached nothing (the AWS CodeDeploy User Guide's "Error
/// codes" gives that failure the [`ERROR_CODE_NO_INSTANCES`] code). What this
/// emulator can resolve, per compute platform
/// (`smithy_query(query="shape",shape="ComputePlatform")`), and the id each
/// target is reported under (the format the model states per platform, see
/// [`DeploymentTargetSnapshot`]):
///
/// * `ECS`: the group's `ecsServices` — one target per cluster/service pair,
///   reported as `<clustername>:<servicename>`.
/// * `Lambda`: a Lambda deployment has exactly one target, the alias of the
///   function the revision's AppSpec names — whatever the revision holds, there
///   is one of them — so a Lambda group never resolves none. That function and
///   that alias live inside the revision, so the target is resolved without an id
///   here and NAMED from the revision's own AppSpec ([`name_lambda_targets`]); a
///   revision that declares neither leaves it unnamed (see
///   [`DeploymentTargetSnapshot::target_id`]).
/// * `Server` (EC2/on-premises): the instances the group selects, reported under
///   their instance ids. Two selectors resolve, each against the records that
///   hold the instances it names: the on-premises registry this service keeps,
///   through the group's `onPremisesInstanceTagFilters` and `onPremisesTagSet`
///   (see [`group_selects_instance`]), the account's Amazon EC2 fleet,
///   through the group's `ec2TagFilters` and `ec2TagSet` — those instances
///   belong to Amazon EC2, so they are RESOLVED from that service before this is
///   called and handed in as `ec2_fleet` ([`ec2_fleet`]) — and the MEMBERSHIP of
///   the group's `autoScalingGroups`, which belongs to Amazon EC2 Auto Scaling and
///   is resolved from that service the same way and handed in as
///   `auto_scaling_fleet` ([`auto_scaling_groups::member_instances`]). An instance
///   two of those selectors take in is ONE target: the fleet is a set of hosts,
///   not a count of the ways each was selected. What a deployment then
///   DOES on each of those instances is the agent's work on that host
///   ([`instance_lifecycle`], driven by [`agent_deployment`]).
///
/// A target of a blue/green deployment group carries the `TargetLabel` of the
/// environment it belongs to: the instances the group selects are the ORIGINAL
/// environment, which the model's `InstanceTarget$instanceLabel` calls `BLUE`
/// ("whether the instance is an original target (BLUE) or a replacement target
/// (GREEN)"). The replacement environment is provisioned from EC2 inventory this
/// emulator does not keep, so it resolves no `GREEN` target; an in-place
/// deployment has no two environments, so its targets carry no label at all.
///
/// Every target comes back in wave zero; which wave actually deploys to it is
/// the resolved deployment configuration's to decide
/// ([`target_waves::assign_waves`]).
pub fn deployment_targets(
    state: &ComAmazonawsCodedeployCodedeploy20141006State,
    group: &DeploymentGroup,
    ec2_fleet: &[ec2_fleet::Ec2Instance],
    auto_scaling_fleet: &[String],
) -> Vec<DeploymentTargetSnapshot> {
    match group.compute_platform.as_str() {
        "ECS" => group
            .ecs_services
            .iter()
            .map(|service| DeploymentTargetSnapshot {
                target_id: Some(format!(
                    "{}:{}",
                    service.cluster_name.clone().unwrap_or_default(),
                    service.service_name.clone().unwrap_or_default()
                )),
                target_type: DEPLOYMENT_TARGET_TYPE_ECS.to_string(),
                ..DeploymentTargetSnapshot::default()
            })
            .collect(),
        // Lambda: one target per deployment, named inside the revision; see the
        // note above.
        "Lambda" => vec![DeploymentTargetSnapshot {
            target_type: DEPLOYMENT_TARGET_TYPE_LAMBDA.to_string(),
            ..DeploymentTargetSnapshot::default()
        }],
        // Server (EC2/on-premises), which is what `computePlatform` holds here
        // when it is neither of the two above — the member is the modelled enum
        // Server | Lambda | ECS. A value outside that enum could not reach the
        // store, and would resolve nothing either: a platform this emulator
        // cannot target has no targets to report.
        _ => {
            let instance_label = group_is_blue_green(group).then(|| TARGET_LABEL_BLUE.to_string());
            let on_premises = state
                .on_premises_instance_order
                .iter()
                .filter_map(|name| state.on_premises_instances.get(name))
                .filter(|instance| group_selects_instance(group, &instance.tags))
                .map(|instance| instance.instance_name.clone());
            let ec2 = ec2_fleet
                .iter()
                .map(|instance| instance.instance_id.clone());
            let scaled = auto_scaling_fleet.iter().cloned();
            let mut selected: ::std::collections::HashSet<String> =
                ::std::collections::HashSet::new();
            on_premises
                .chain(ec2)
                .chain(scaled)
                .filter(|instance_id| selected.insert(instance_id.clone()))
                .map(|instance_id| DeploymentTargetSnapshot {
                    target_id: Some(instance_id),
                    target_type: DEPLOYMENT_TARGET_TYPE_INSTANCE.to_string(),
                    instance_label: instance_label.clone(),
                    ..DeploymentTargetSnapshot::default()
                })
                .collect()
        }
    }
}

/// Name the LAMBDA targets of a deployment from the shift its revision declares.
///
/// What a Lambda deployment deploys to is the function its revision's AppSpec
/// names AND the alias that AppSpec shifts traffic on
/// ([`appspec::declared_shift`]) — one function hosts several aliases, and a
/// deployment moves exactly one of them — so the target is IDENTIFIED by both
/// ([`lambda_target_id`]) and named here, once, when the deployment is recorded.
/// A revision that declares none leaves it unnamed: this service holds no other
/// record of which function the deployment went to, and a target it cannot name
/// is not one a client can fetch by id.
pub fn name_lambda_targets(
    targets: &mut [DeploymentTargetSnapshot],
    declared: Option<&appspec::LambdaTrafficShift>,
) {
    let Some(declared) = declared else {
        return;
    };
    for target in targets
        .iter_mut()
        .filter(|target| target.target_type == DEPLOYMENT_TARGET_TYPE_LAMBDA)
    {
        target.target_id = Some(lambda_target_id(declared));
    }
}

/// The id the target of a Lambda deployment performing `declared` is reported
/// under, and the one id a reader of that target accepts.
///
/// A Lambda deployment target is the alias traffic is shifted ON, not the
/// function alone: the resource it names is the alias-qualified function, whose
/// ARN is `function:<functionName>:<alias>`
/// ([`super::deployment_target_records::deployment_target_arn`]), and the
/// qualifier is what distinguishes the several aliases one function hosts. So the
/// id is the function name and the alias, in the `<functionName>:<alias>` form
/// that qualified ARN carries — the same pair form an Amazon ECS target is
/// reported under (`smithy_query(query="doc",shape="BatchGetDeploymentTargetsInput",member="targetIds")`)
/// — so the ids `ListDeploymentTargets` hands out are ids `GetDeploymentTarget`
/// and `BatchGetDeploymentTargets` resolve.
pub(super) fn lambda_target_id(declared: &appspec::LambdaTrafficShift) -> String {
    format!("{}:{}", declared.function_name, declared.alias_name)
}

/// How many deployment targets `group` selects, as this emulator can resolve
/// them: the targets it resolves ([`deployment_targets`]), counted.
#[cfg(test)]
pub(super) fn deployment_target_count(
    state: &ComAmazonawsCodedeployCodedeploy20141006State,
    group: &DeploymentGroup,
) -> usize {
    deployment_targets(state, group, &[], &[]).len()
}

/// Whether `group` deploys blue/green, which is what gives its targets an
/// environment label (`smithy_query(query="shape",shape="DeploymentType")`:
/// IN_PLACE | BLUE_GREEN).
pub(super) fn group_is_blue_green(group: &DeploymentGroup) -> bool {
    group
        .deployment_style
        .as_ref()
        .and_then(|style| style.deployment_type.as_deref())
        == Some(DEPLOYMENT_TYPE_BLUE_GREEN)
}
