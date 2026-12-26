// SPDX-License-Identifier: CC0-1.0

//! The targets of a deployment as a reader of one meets them: the FORM of a
//! target id per compute platform, the lookup of a stored target by that id, the
//! projection of a stored target into the modelled `DeploymentTarget`, and the
//! ARNs its members carry.
//!
//! Split out of `state.rs` unchanged, so every path into it keeps resolving
//! through `crate::state`.

use super::*;

/// Why a value is not an id a target of `compute_platform` could ever be
/// reported under.
///
/// The FORM of a target id is per compute platform, as the model states it
/// (`smithy_query(query="doc",shape="BatchGetDeploymentTargetsInput",member="targetIds")`):
/// an EC2/on-premises instance id is a resource name, while an Amazon ECS target
/// is "pairs of Amazon ECS clusters and services specified using the format
/// `<clustername>:<servicename>`". A Lambda target is the alias traffic is
/// shifted ON, which is named by the function and that alias
/// ([`target_id_pair`]), so a Lambda target id is a pair too. A value
/// outside its platform's form names no target of ANY deployment on that
/// platform, which is what `InvalidDeploymentTargetIdException` describes — so
/// every operation taking a `targetId` gates the form here before it looks the
/// target up, keeping "that is not a target id" and "no target of this
/// deployment has that id" two different answers, exactly as
/// [`deployment_id_is_well_formed`] does for a deployment id.
pub fn check_deployment_target_id(
    compute_platform: &str,
    target_id: &str,
) -> Result<(), NameRefusal> {
    if target_id.trim().is_empty() {
        return Err(NameRefusal::Missing);
    }
    // The platforms whose targets are named by a PAIR of resource names
    // ([`target_id_pair`]): an Amazon ECS target by its cluster and its service,
    // a Lambda target by its function and the alias traffic moves on. The
    // remaining platforms name a single resource, so the resource-name form
    // answers for them.
    if compute_platform == "ECS" || compute_platform == "Lambda" {
        let Some((first, second)) = target_id_pair(target_id) else {
            return Err(NameRefusal::Malformed);
        };
        return if is_resource_name(first) && is_resource_name(second) {
            Ok(())
        } else {
            Err(NameRefusal::Malformed)
        };
    }
    check_instance_name(target_id)
}

/// The two halves a target id names, where the id is in the SHAPE a platform
/// that identifies its targets by a PAIR reports them under.
///
/// Two platforms do: an Amazon ECS target is "pairs of Amazon ECS clusters and
/// services specified using the format `<clustername>:<servicename>`", and a
/// Lambda deployment moves traffic on ONE alias of one function, so what it
/// deploys to is that alias — reported under the function AND the alias,
/// `<function-name>:<alias-name>`, which is the id the listing hands out and the
/// readers answer under ([`deployment_target_view`]) and the pair the
/// alias-qualified function ARN carries. An id that carries only one of the two
/// halves, or more than two, names no target of such a deployment at all,
/// whatever that deployment holds. Whether each half is a resource NAME is
/// decided separately ([`check_deployment_target_id`]), so "that is not an id of
/// this shape" and "that half is not a name" stay two different answers.
pub fn target_id_pair(target_id: &str) -> Option<(&str, &str)> {
    let (first, second) = target_id.split_once(':')?;
    if first.is_empty() || second.is_empty() || second.contains(':') {
        return None;
    }
    Some((first, second))
}

/// The sentence `target_id` is refused with where a deployment on
/// `compute_platform` names its targets by a SHAPE this one is outside, and
/// `None` where the id has that shape or the platform words no refusal of its
/// own.
///
/// The Lambda platform is the one that does: its target is named by the function
/// and the alias traffic shifts on ([`target_id_pair`]), and CodeDeploy
/// states that shape back rather than answering the one format sentence
/// ([`malformed_target_id_message`]) — the refusal a reader that models
/// `InvalidInstanceNameException` answers before it looks the target up, so a
/// client branching on it tells "the id you passed is not of this shape" from
/// "this target is not part of this deployment". A reader that does not model
/// that error answers every departure from the form as the format refusal
/// `check_deployment_target_id` decides.
pub fn lambda_target_id_shape_refusal(compute_platform: &str, target_id: &str) -> Option<String> {
    (compute_platform == "Lambda" && target_id_pair(target_id).is_none())
        .then(|| lambda_target_id_shape_message(target_id))
}

/// `InvalidInstanceNameException` (HTTP 400): the sentence of
/// [`lambda_target_id_shape_refusal`] — the id the caller sent, bounded by
/// [`echoed`], and the shape a Lambda deployment's target id has to take, which
/// is fixed text.
pub fn lambda_target_id_shape_message(target_id: &str) -> String {
    format!(
        "Invalid id {} for Lambda deployment, valid Id should be in format \
         <function-name>:<alias-name>",
        echoed(target_id)
    )
}

/// Why a request that selects a deployment's targets by the ENVIRONMENT they
/// belong to is refused, or `None` where that deployment can be asked it at all.
///
/// The property selected on is the `TargetLabel` of Blue or Green — the
/// `ServerInstanceLabel` filter of `ListDeploymentTargets`, the
/// `instanceTypeFilter` of the instance-shaped `ListDeploymentInstances` — which
/// is a property of a HOST in one of the two environments a blue/green
/// deployment of hosts has. So there are two ways a deployment has no such
/// property to select on, and CodeDeploy words them apart: a deployment whose
/// targets are not hosts at all ([`deployment_targets_are_hosts`]) is refused
/// for its COMPUTE PLATFORM ([`instance_type_filter_unsupported`]), the filter
/// being one that platform's targets do not carry, while an in-place deployment
/// of hosts — which has one environment rather than two — is refused for its
/// STYLE ([`INSTANCE_TYPE_ON_IN_PLACE_DEPLOYMENT`]). Both are
/// `InvalidDeploymentInstanceTypeException`, and both are the answer rather than
/// the empty page that would suggest the deployment simply holds no target of
/// that environment. The ONE gate both listers go through, so they cannot word
/// one request two ways.
pub fn instance_type_filter_refusal(deployment: &Deployment) -> Option<String> {
    instance_type_filter_refusal_for(&deployment.compute_platform, deployment.is_blue_green())
}

/// [`instance_type_filter_refusal`] over the two properties of the deployment it
/// reads — the compute platform its targets run on and whether it deploys by the
/// blue/green style — so the rule can be asked of a platform and a style
/// directly, over the model's whole `ComputePlatform` catalogue, without a
/// deployment record to carry them.
#[must_use]
pub fn instance_type_filter_refusal_for(
    compute_platform: &str,
    is_blue_green: bool,
) -> Option<String> {
    if !deployment_targets_are_hosts(compute_platform) {
        return Some(instance_type_filter_unsupported(compute_platform));
    }
    (!is_blue_green).then(|| INSTANCE_TYPE_ON_IN_PLACE_DEPLOYMENT.to_string())
}

/// `InvalidDeploymentInstanceTypeException` (HTTP 400): the sentence a filter on
/// the environment a target belongs to is refused with where the deployment's
/// targets are not hosts, naming the compute platform whose targets do not carry
/// it — the one variable part, stated in upper case as CodeDeploy states a
/// platform in this sentence. The platform comes from the deployment's own
/// record, where it is a `ComputePlatform` member, so nothing of the request
/// stands in the sentence. See [`instance_type_filter_refusal`].
pub fn instance_type_filter_unsupported(compute_platform: &str) -> String {
    format!(
        "Instance type filter is not supported for {} deployment.",
        compute_platform.to_uppercase()
    )
}

/// Whether `value` has the form of a CodeDeploy resource name: at least one
/// character, at most [`MAX_NAME_LENGTH`] of them, all from the service's
/// resource-name character set (see [`is_name_character`]).
pub(super) fn is_resource_name(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_NAME_LENGTH
        && value.chars().all(is_name_character)
}

/// The target of `deployment` reported under `target_id`, if it holds one.
///
/// The deployment's targets are the SNAPSHOT its group resolved when it was
/// created, so this is the one lookup every reader of a single target goes
/// through: a target id the snapshot does not hold belongs to no target of this
/// deployment, whatever the fleet looks like now. A target this emulator
/// resolved but cannot NAME ([`DeploymentTargetSnapshot::target_id`]) is reached
/// by no id.
///
/// The match is on the id the deployment RESOLVED the target under, which is the
/// id every reader of it reports ([`deployment_target_view`]) and the id the
/// listing hands out ([`crate::ops::list_deployment_targets`]) — so the ids a
/// client is given are exactly the ids a read accepts, and nothing else names a
/// target. That matters most where the id names more than the resource: a Lambda
/// deployment's target is the function AND the alias its traffic moves on, so
/// another alias of the same function is another target and names none of this
/// deployment's.
pub fn find_deployment_target<'a>(
    deployment: &'a Deployment,
    target_id: &str,
) -> Option<&'a DeploymentTargetSnapshot> {
    deployment
        .targets
        .iter()
        .find(|target| target.target_id.as_deref() == Some(target_id))
}

/// Why a target id that names no target of a deployment is REFUSED rather than
/// left out of a batch answer, where it names a host.
///
/// See [`host_target_refusal`].
#[derive(Debug, PartialEq, Eq)]
pub enum HostTargetRefusal {
    /// `InstanceDoesNotExistException` (HTTP 400): the account holds no host of
    /// that name at all, carrying the sentence it is refused with.
    NoSuchHost(String),
    /// `DeploymentTargetDoesNotExistException` (HTTP 400): the host exists, it is
    /// simply not one this deployment targets. The sentence is
    /// [`deployment_target_not_found`]'s, which every reader of a target words a
    /// lookup miss with.
    NotInThisDeployment,
}

/// Why `target_id` — which names no target of `deployment` — is refused, or `None`
/// where a reader may simply leave it out of its answer.
///
/// A deployment's targets are the resources it deploys to, and WHAT those resources
/// are is its compute platform's: the EC2/on-premises platform deploys to HOSTS,
/// which CodeDeploy resolves for themselves — hence the `InstanceDoesNotExistException`
/// ("The specified instance does not exist in the deployment group") the target
/// readers model beside the target-level one — while the other platforms deploy to
/// one resource named inside the deployment itself, so an id that is not that
/// resource names nothing to refuse for and is only not among the answers.
///
/// A host the account HOLDS is one this service registered as an on-premises
/// instance ([`on_premises_instance_arn`], the registry that owns those records) or
/// one named by an Amazon EC2 instance id — the form this service reserves for them
/// ([`check_on_premises_instance_name`]) — which names a resource of the service
/// that owns instances rather than anything this registry could hold. Any other name
/// is a host nothing holds, and is refused with the sentence every refusal about an
/// unheld host carries ([`host_does_not_exist`]).
#[must_use]
pub fn host_target_refusal(
    state: &ComAmazonawsCodedeployCodedeploy20141006State,
    deployment: &Deployment,
    target_id: &str,
) -> Option<HostTargetRefusal> {
    if !deployment_targets_are_hosts(&deployment.compute_platform) {
        return None;
    }
    let is_ec2_instance_id = matches!(
        check_on_premises_instance_name(target_id),
        Err(NameRefusal::Reserved)
    );
    if is_ec2_instance_id || state.on_premises_instances.contains_key(target_id) {
        return Some(HostTargetRefusal::NotInThisDeployment);
    }
    Some(HostTargetRefusal::NoSuchHost(host_does_not_exist(target_id)))
}

/// Whether a deployment on `compute_platform` deploys to HOSTS.
///
/// `ComputePlatform` (`smithy_query(query="shape",shape="ComputePlatform")`: Server
/// | Lambda | ECS) is the catalogue: the Server platform's targets are "Amazon EC2
/// or on-premises instances IDs"
/// (`smithy_query(query="doc",shape="BatchGetDeploymentTargetsInput",member="targetIds")`),
/// while a Lambda deployment's is a function and an Amazon ECS deployment's a
/// cluster/service pair. Stated POSITIVELY, so a platform outside the enum — whose
/// hosts this emulator could resolve no more than its targets — is answered the same
/// way the two non-host platforms are.
#[must_use]
pub fn deployment_targets_are_hosts(compute_platform: &str) -> bool {
    compute_platform == agent_deployment::COMPUTE_PLATFORM_SERVER
}

/// The target of `deployment` a reader of ONE target can answer under
/// `target_id` right now, if there is one.
///
/// A deployment's per-target RECORDS come into existence as the deployment
/// resolves its targets, which this service owes at the instant it starts
/// ([`Deployment::is_started`]): until then the deployment holds no record a
/// reader can answer under any id. So a read of one target is keyed on the
/// record alone — either it is there to answer, or it is not — and an id the
/// deployment's snapshot DOES hold a target under is simply unreadable for that
/// window, answered exactly as an id no target of this deployment is reported
/// under ([`deployment_target_not_found`]). That keeps one code for the whole
/// not-yet-readable window, so a client polling a target retries on that one
/// code and stops on the answer.
pub fn readable_deployment_target<'a>(
    deployment: &'a Deployment,
    target_id: &str,
) -> Option<&'a DeploymentTargetSnapshot> {
    if !deployment.is_started() {
        return None;
    }
    find_deployment_target(deployment, target_id)
}

/// The instant a target of `deployment` last changed state.
///
/// A target's state is its deployment's progress ([`target_status`]), so it last
/// changed when the deployment last did: when it completed, else when it
/// started, else when it was created. DERIVED from the deployment's own
/// timestamps rather than stored a second time, so no reader can see a target
/// status and a `lastUpdatedAt` that disagree, and two reads of a target nothing
/// happened to answer the same instant.
pub fn target_last_updated_at_ms(deployment: &Deployment) -> i64 {
    deployment
        .complete_time_ms
        .or(deployment.start_time_ms)
        .unwrap_or(deployment.create_time_ms)
}

/// What a Lambda deployment's target reports about the function it deploys:
/// `LambdaFunctionInfo`, built from the shift its revision's AppSpec DECLARED
/// ([`appspec::declared_shift`]) and how far that shift has got.
///
/// `None` for a deployment whose revision declares none — there is then no
/// function, alias or version this service holds for the target. The weight is
/// "the … production traffic that the target version of a Lambda function
/// receives"
/// (`smithy_query(query="doc",shape="LambdaFunctionInfo",member="targetVersionWeight")`),
/// reported as the SHARE of that traffic the last increment carried out put
/// there — the same unit, between 0 and 1, the alias itself carries that share in
/// ([`traffic_shift::weight_of`], which the weighted routing of the alias move is
/// built with), so the weight a target reports and the weight the alias holds are
/// one number: none of the traffic is on the target version before the first
/// increment, a fraction of it while the shift is walking its increments, and all
/// of it (1) once the move is complete.
pub(super) fn lambda_function_info(
    deployment: &Deployment,
) -> Option<crate::ops::types::LambdaFunctionInfo> {
    let declared = deployment.lambda_traffic_shift.as_ref()?;
    let applied = deployment
        .traffic_increments_applied
        .checked_sub(1)
        .and_then(|index| deployment.traffic_increments.get(index))
        .map_or(0, |increment| increment.percent);
    Some(crate::ops::types::LambdaFunctionInfo {
        function_name: Some(declared.function_name.clone()),
        function_alias: Some(declared.alias_name.clone()),
        current_version: declared.current_version.clone(),
        target_version: Some(declared.target_version.clone()),
        target_version_weight: traffic_shift::weight_of(applied),
    })
}

/// One target of `deployment` as the modelled `DeploymentTarget`.
///
/// The ONE builder every reader of a deployment target answers from
/// (`BatchGetDeploymentTargets`, `GetDeploymentTarget`), so the batch reader and
/// the single-target reader cannot report the same target differently. Which
/// member of `DeploymentTarget` carries the target is its
/// `DeploymentTargetType`, and everything in it comes from the stored
/// deployment: its id and the snapshot its group resolved, the status its
/// progress gives the target ([`target_status`]), and the instant that status
/// last changed ([`target_last_updated_at_ms`]).
///
/// What this emulator does NOT hold, it does not report: an ECS target's
/// `taskSetsInfo` and ARN are Amazon ECS's own records, which this emulator reads
/// from no other service.
pub fn deployment_target_view(
    state: &ComAmazonawsCodedeployCodedeploy20141006State,
    deployment: &Deployment,
    target: &DeploymentTargetSnapshot,
) -> crate::ops::types::DeploymentTarget {
    let deployment_id = Some(deployment.deployment_id.clone());
    let target_id = target.target_id.clone();
    let status = Some(effective_target_status(deployment, target));
    let last_updated_at = Some(timestamp(effective_target_updated_at_ms(deployment, target)));
    let lifecycle_events = effective_target_events(deployment, target);
    let mut view = crate::ops::types::DeploymentTarget {
        deployment_target_type: Some(target.target_type.clone()),
        instance_target: None,
        lambda_target: None,
        ecs_target: None,
        cloud_formation_target: None,
    };
    match target.target_type.as_str() {
        DEPLOYMENT_TARGET_TYPE_ECS => {
            view.ecs_target = Some(crate::ops::types::ECSTarget {
                deployment_id,
                target_id,
                target_arn: None,
                last_updated_at,
                lifecycle_events,
                status,
                task_sets_info: None,
            });
        }
        DEPLOYMENT_TARGET_TYPE_LAMBDA => {
            view.lambda_target = Some(crate::ops::types::LambdaTarget {
                deployment_id,
                target_arn: target_resource_arn(state, deployment, target),
                target_id,
                status,
                last_updated_at,
                lifecycle_events,
                lambda_function_info: lambda_function_info(deployment),
            });
        }
        // An EC2/on-premises instance target, which is what a snapshot of this
        // service's own fleet resolves to; see `deployment_targets`.
        _ => {
            view.instance_target = Some(crate::ops::types::InstanceTarget {
                deployment_id,
                target_arn: target_resource_arn(state, deployment, target),
                target_id,
                status,
                last_updated_at,
                lifecycle_events,
                instance_label: target.instance_label.clone(),
            });
        }
    }
    view
}

/// One instance target of `deployment` as the modelled `InstanceSummary`.
///
/// The instance-shaped view of the very record [`deployment_target_view`]
/// projects — the model says so twice over ("InstanceSummary is deprecated, use
/// DeploymentTarget instead", "InstanceStatus is deprecated, use TargetStatus
/// instead") — so both views are computed from the SAME stored deployment and
/// the same derivations: the status its progress gives the target
/// ([`target_status`]), the instant that status last changed
/// ([`target_last_updated_at_ms`]), and the lifecycle event results reported
/// against the deployment ([`target_lifecycle::events_of`]). The environment the
/// instance belongs to is the `TargetLabel` the snapshot resolved, whose members
/// `InstanceType` repeats (`smithy_query(query="shape",shape="InstanceType")`:
/// Blue | Green), so an instance of an in-place deployment — which has one
/// environment — carries none.
pub fn instance_summary(
    deployment: &Deployment,
    target: &DeploymentTargetSnapshot,
) -> crate::ops::types::InstanceSummary {
    crate::ops::types::InstanceSummary {
        deployment_id: Some(deployment.deployment_id.clone()),
        instance_id: target.target_id.clone(),
        status: Some(effective_target_status(deployment, target)),
        last_updated_at: Some(timestamp(effective_target_updated_at_ms(deployment, target))),
        lifecycle_events: effective_target_events(deployment, target),
        instance_type: target.instance_label.clone(),
    }
}

/// The `TargetStatus` one target reports: the one its deployment's progress through
/// its WAVES gives it ([`target_waves::target_status`]), and — once that wave is
/// behind the deployment — what the agent's own run on that host came to.
///
/// Both halves are needed, and in that order. A wave is out of service until it is
/// finished, so a host of the wave being deployed to right now reports `InProgress`
/// however far the agent has got on it, and one in a wave the deployment has not
/// started reports `Pending`: that is the partition a client pacing a fleet reads
/// ([`deployment_summary::deployment_overview`] counts it). Once the deployment is
/// past that wave — or has reached its own outcome — the host reports what happened
/// on IT ([`instance_lifecycle`]): a fleet's hosts do not all end the same way, so a
/// host that failed reports `Failed` beside one that succeeded.
pub fn effective_target_status(
    deployment: &Deployment,
    target: &DeploymentTargetSnapshot,
) -> String {
    let paced = target_waves::target_status(deployment, target);
    if matches!(paced, TARGET_STATUS_IN_PROGRESS | TARGET_STATUS_PENDING) {
        return paced.to_string();
    }
    target.status.clone().unwrap_or_else(|| paced.to_string())
}

/// The lifecycle events one target reports: its OWN, where it ran any, and
/// otherwise the ones its deployment holds — which for an EC2/on-premises host no
/// agent has reported for is the sequence that agent runs, none of it run yet
/// ([`target_lifecycle::awaited_instance_events`]); see
/// [`effective_target_status`].
pub fn effective_target_events(
    deployment: &Deployment,
    target: &DeploymentTargetSnapshot,
) -> Option<Vec<crate::ops::types::LifecycleEvent>> {
    if let Some(own) = non_empty(&target.lifecycle_events) {
        return Some(own);
    }
    if target.target_type == DEPLOYMENT_TARGET_TYPE_INSTANCE {
        return non_empty(&target_lifecycle::awaited_instance_events(deployment));
    }
    target_lifecycle::events_of(deployment)
}

/// When one target's status last changed: the instant ITS own run was recorded,
/// and otherwise the instant the deployment last moved
/// ([`target_last_updated_at_ms`]); see [`effective_target_status`].
pub fn effective_target_updated_at_ms(
    deployment: &Deployment,
    target: &DeploymentTargetSnapshot,
) -> i64 {
    target
        .updated_at_ms
        .unwrap_or_else(|| target_last_updated_at_ms(deployment))
}

/// The `targetArn` of one resolved target: the ARN of the RESOURCE it names.
///
/// A target names a resource of another service, so its ARN is the one that
/// service's resource carries: an on-premises instance keeps the ARN the registry
/// MINTED at registration ([`instance_arn`]) rather than one rebuilt here, so a
/// target's ARN and the `instanceArn` the on-premises readers answer are the same
/// string; an Amazon EC2 instance — which a deployment only ever targets because
/// Amazon EC2 itself reported it running ([`ec2_fleet`]) — carries EC2's own
/// documented instance ARN; and a Lambda target carries the function ARN
/// qualified by the alias its id names ([`name_lambda_targets`]), which is the ARN
/// of the thing traffic is shifted on. All of them come from the one place an ARN
/// follows from a target id ([`deployment_target_arn`]), in the Region the
/// deployment ran in, so what a refusal names a target by and what a reader
/// reports as its `targetArn` are one string. An on-premises host name the
/// registry no longer holds has no ARN to report.
pub(super) fn target_resource_arn(
    state: &ComAmazonawsCodedeployCodedeploy20141006State,
    deployment: &Deployment,
    target: &DeploymentTargetSnapshot,
) -> Option<String> {
    deployment_target_arn(
        state,
        &deployment.compute_platform,
        &deployment.region,
        target.target_id.as_deref()?,
    )
}

/// The ARN the on-premises registry holds for `instance_name`, if it holds a
/// record of that name at all.
///
/// The ONE place a stored instance's ARN is read from, so every answer that
/// names an on-premises instance by ARN — a target's `targetArn`, the
/// `instanceArn` the on-premises readers report, the refusal that names a target
/// — carries the string the registry MINTED ([`instance_arn`]) rather than one
/// rebuilt from the name. A deregistered record keeps its ARN, which is why this
/// does not filter on registration: the registration it names happened.
pub(super) fn on_premises_instance_arn(
    state: &ComAmazonawsCodedeployCodedeploy20141006State,
    instance_name: &str,
) -> Option<String> {
    state
        .on_premises_instances
        .get(instance_name)
        .map(|instance| instance.instance_arn.clone())
}

/// The ARN of the deployment target `target_id` names on `compute_platform`.
///
/// A deployment target is a resource of ANOTHER service — an instance, a
/// function, an Amazon ECS service — and CodeDeploy identifies it by its ARN
/// wherever it names it as a resource, so this is the identifier form a refusal
/// about a target uses. The ARN follows from the id and the platform whose FORM
/// that id is in ([`check_deployment_target_id`], which gates the form before
/// anything calls this), in the region the request was signed for
/// ([`request_region`]) and the emulator's own account:
///
/// * an on-premises instance this service holds a registration for: the ARN that
///   registration minted ([`on_premises_instance_arn`]), so the refusal and the
///   `instanceArn` every on-premises reader answers are the same string;
/// * an Amazon EC2 instance, which is what a `Server` target id in the form the
///   service reserves for an instance id names
///   ([`check_on_premises_instance_name`]): `ec2`'s documented instance ARN,
///   `arn:<partition>:ec2:<region>:<account>:instance/<instance-id>`;
/// * a Lambda function, which a `Lambda` target id names, qualified by the alias
///   when the id is (see [`check_deployment_target_id`]):
///   `arn:<partition>:lambda:<region>:<account>:function:<function-name>[:<alias>]`;
/// * an Amazon ECS service, which an `ECS` target id names as the
///   `<clustername>:<servicename>` pair:
///   `arn:<partition>:ecs:<region>:<account>:service/<clustername>/<servicename>`.
///
/// This is a rendering of the identifier the CALLER sent rather than a claim that
/// the resource exists, which is why it needs no record. A resolved target is
/// reported under the SAME rendering ([`target_resource_arn`], which calls this),
/// so what a refusal names a target by and what a reader reports as its
/// `targetArn` are one string. A target of a platform whose resources this
/// service holds no record of is left without one.
///
/// `None` where no ARN follows from the id alone: an on-premises host name no
/// registration exists for, because that ARN names a REGISTRATION (see
/// [`instance_arn`]) and this service mints none for a host it never registered.
pub fn deployment_target_arn(
    state: &ComAmazonawsCodedeployCodedeploy20141006State,
    compute_platform: &str,
    region: &str,
    target_id: &str,
) -> Option<String> {
    match compute_platform {
        // The platform whose targets are named by a PAIR; see
        // `check_deployment_target_id`.
        "ECS" => {
            let (cluster, service) = target_id.split_once(':')?;
            if cluster.is_empty() || service.is_empty() {
                return None;
            }
            Some(::engine::emulator_arn(
                "ecs",
                region,
                &format!("service/{cluster}/{service}"),
            ))
        }
        "Lambda" => Some(::engine::emulator_arn(
            "lambda",
            region,
            &format!("function:{target_id}"),
        )),
        // Server (EC2/on-premises), as everywhere else in this module: the
        // platform `compute_platform` holds when it is neither of the two above.
        // An id in the RESERVED form is an Amazon EC2 instance id — no
        // on-premises host can hold that form — and any other id is an
        // on-premises host name, whose ARN only the registry has.
        _ => {
            if matches!(
                check_on_premises_instance_name(target_id),
                Err(NameRefusal::Reserved)
            ) {
                return Some(::engine::emulator_arn(
                    "ec2",
                    region,
                    &format!("instance/{target_id}"),
                ));
            }
            on_premises_instance_arn(state, target_id)
        }
    }
}

#[cfg(test)]
mod tests {
    //! Which sentence a request that selects a deployment's targets by the
    //! ENVIRONMENT they belong to is refused with, over the model's whole
    //! `ComputePlatform` catalogue and both deployment styles — the gate both
    //! listers go through. The same rule is asserted end to end, through the
    //! operations a client calls, in `tests/all/list_deployment_targets.rs` and
    //! `tests/all/list_deployment_instances.rs`; here it is asked of every
    //! platform the model carries, at the cost of no deployment at all.

    use super::*;

    /// RULE: selecting a deployment's targets by the environment they belong to
    /// is refused for the one property the deployment LACKS — its COMPUTE
    /// PLATFORM where its targets are not hosts, its STYLE where it is an
    /// in-place deployment of hosts — so the two conditions
    /// `InvalidDeploymentInstanceTypeException` covers are worded apart.
    #[test]
    fn an_environment_filter_is_refused_for_the_property_the_deployment_lacks() {
        // The platform sentence names the deployment's compute platform in upper
        // case; the style sentence is the one the model's own error
        // documentation states for an in-place deployment.
        const ECS: &str = "Instance type filter is not supported for ECS deployment.";
        const LAMBDA: &str = "Instance type filter is not supported for LAMBDA deployment.";
        const IN_PLACE: &str = "An instance type was specified for an in-place deployment. \
                                Instance types are supported for blue/green deployments only";

        // (case, the compute platform, whether the deployment is blue/green, the
        // sentence it is refused with — `None` where the filter is served).
        // Rows differ along the compute platform, which is the model's own
        // catalogue (`crate::ops::types::COMPUTE_PLATFORM_VALUES`, rendered from
        // `ComputePlatform`: ECS | Lambda | Server), and along the style, so the
        // refusal of a platform whose targets are not hosts is one no style
        // explains and the refusal of an in-place deployment one no platform
        // does. A platform outside the catalogue is covered too: its targets are
        // hosts no more than the other two platforms' are.
        let cases: &[(&str, &str, bool, Option<&str>)] = &[
            ("a blue/green Amazon ECS deployment", "ECS", true, Some(ECS)),
            ("an in-place Amazon ECS deployment", "ECS", false, Some(ECS)),
            ("a blue/green Lambda deployment", "Lambda", true, Some(LAMBDA)),
            ("an in-place Lambda deployment", "Lambda", false, Some(LAMBDA)),
            ("a blue/green deployment of hosts", "Server", true, None),
            (
                "an in-place deployment of hosts",
                "Server",
                false,
                Some(IN_PLACE),
            ),
            (
                "a platform outside the catalogue",
                "Nonesuch",
                true,
                Some("Instance type filter is not supported for NONESUCH deployment."),
            ),
        ];

        for (case, platform, is_blue_green, expected) in cases {
            let got = instance_type_filter_refusal_for(platform, *is_blue_green);
            assert_eq!(
                got.as_deref(),
                *expected,
                "case {case:?}: expected the filter to be refused with {expected:?}, got {got:?}"
            );
        }

        // Every platform the model carries is one of the rows above, so a member
        // added to `ComputePlatform` cannot inherit a sentence by default.
        for platform in crate::ops::types::COMPUTE_PLATFORM_VALUES {
            assert!(
                cases.iter().any(|(_, covered, _, _)| covered == platform),
                "case {platform:?}: expected the modelled compute platform to be covered by a row"
            );
        }
    }
}
