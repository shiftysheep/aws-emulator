Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__codedeploy.deployment-group-empty-group-list-removes-the-launch-hook-and-naming-it-again-reinstalls-it autoscaling__codedeploy.deployment-group-update-omitting-auto-scaling-groups-keeps-the-launch-hook autoscaling__codedeploy.removing-asg-while-processes-to-suspend-set-rejected autoscaling__codedeploy.update-deployment-group-empty-asg-list-detaches-the-launch-hook autoscaling__codedeploy.update-deployment-group-naming-its-asg-reinstalls-a-deleted-launch-hook autoscaling__codedeploy.update-deployment-group-omitting-asgs-keeps-membership-and-hook autoscaling__codedeploy.blue-green-copy-of-two-auto-scaling-groups-rejected autoscaling__codedeploy.deployment-group-role-without-auto-scaling-access-rejected-until-granted autoscaling__codedeploy.create-deployment-without-ec2-options-inherits-group-processes-to-suspend autoscaling__codedeploy.blue-green-copied-group-takes-traffic-and-kept-original-fleet-stays-running
Issue-Key: autoscaling__codedeploy.deployment-group-empty-group-list-removes-the-launch-hook-and-naming-it-again-reinstalls-it|_launch_hook_name#15|AssertionError|assert isinstance(hook, str) and re.fullmatch(pattern, hook), (
Issue-Key: autoscaling__codedeploy.deployment-group-update-omitting-auto-scaling-groups-keeps-the-launch-hook|_launch_hook_name#15|AssertionError|assert isinstance(hook, str) and re.fullmatch(pattern, hook), (
Issue-Key: autoscaling__codedeploy.removing-asg-while-processes-to-suspend-set-rejected|run#11|KeyError|hook = before[0]["hook"]
Issue-Key: autoscaling__codedeploy.update-deployment-group-empty-asg-list-detaches-the-launch-hook|run#11|KeyError|installed = _members(ctx, app, dg)[0]["hook"]
Issue-Key: autoscaling__codedeploy.update-deployment-group-naming-its-asg-reinstalls-a-deleted-launch-hook|run#13|KeyError|recorded = members[0]["hook"]
Issue-Key: autoscaling__codedeploy.update-deployment-group-omitting-asgs-keeps-membership-and-hook|<lambda>#12|KeyError|_until(lambda: _launch_hooks(ctx, asg_name), lambda hooks: hooks == [before[0]["hook"]],
Issue-Key: autoscaling__codedeploy.blue-green-copy-of-two-auto-scaling-groups-rejected|_refusal#10|AssertionError|raise AssertionError("the call was accepted, expected a refusal")
Issue-Key: autoscaling__codedeploy.deployment-group-role-without-auto-scaling-access-rejected-until-granted|_refusal#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: autoscaling__codedeploy.create-deployment-without-ec2-options-inherits-group-processes-to-suspend|_suspended#13|KeyError|return info["ec2DeploymentOptions"]["autoScalingGroupProcessesToSuspend"]
Issue-Key: autoscaling__codedeploy.blue-green-copied-group-takes-traffic-and-kept-original-fleet-stays-running|run#34|AssertionError|assert info["status"] == "Succeeded", (
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# CodeDeploy/Auto Scaling integration: no managed launch hook is installed, blue/green copy and role-permission refusals are missing, and ec2DeploymentOptions is not reported (5 causes)

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDeploymentGroup

## Description
This bundle has 5 net-new root causes, all in the CodeDeploy<->Auto Scaling integration of the codedeploy service. All five must be closed before submitting.

Cause 1 of 5 — CodeDeploy installs no managed launch lifecycle hook on an Auto Scaling group a deployment group names, and never records the hook on the group.
AWS: Smithy CreateDeploymentGroup/UpdateDeploymentGroup take autoScalingGroups -> AutoScalingGroupNameList and GetDeploymentGroup returns deploymentGroupInfo.autoScalingGroups -> AutoScalingGroupList, whose AutoScalingGroup member carries both `name` and `hook`. Recorded behavior: when a deployment group names an Auto Scaling group, CodeDeploy calls autoscaling:PutLifecycleHook and installs exactly one hook on that group named `CodeDeploy-managed-automatic-launch-deployment-hook-<deploymentGroupName with every non-alphanumeric character removed>-<uuid>` with LifecycleTransition autoscaling:EC2_INSTANCE_LAUNCHING, HeartbeatTimeout 600, DefaultResult ABANDON and a NotificationTargetARN that is an SQS queue in the request's region; GetDeploymentGroup then reports that hook name in autoScalingGroups[].hook. Removing the group (an empty autoScalingGroups list) deletes the hook; naming it again reinstalls a hook under a fresh uuid; omitting autoScalingGroups on an update keeps both membership and hook.
Emulator: autoScalingGroups[] entries carry only `name` (`[{'name': 'sim2real-cd-asg-...'}]`), autoScalingGroups[].hook is absent (the checks read None / raise KeyError 'hook'), and DescribeLifecycleHooks on the Auto Scaling group lists nothing.
Why: a client that reads the deployment group to discover (or clean up) the managed hook, or that inspects the Auto Scaling group for CodeDeploy's hook, sees nothing; instances launched into the group are never held at the EC2_INSTANCE_LAUNCHING transition, so no automatic deployment to a scaled-out instance can be modelled.
Fix: the CreateDeploymentGroup/UpdateDeploymentGroup/DeleteDeploymentGroup handlers and the deployment-group state — install, record and remove the managed launch hook on the named Auto Scaling groups and serialize autoScalingGroups[].hook.
Traces: autoscaling__codedeploy.deployment-group-empty-group-list-removes-the-launch-hook-and-naming-it-again-reinstalls-it, autoscaling__codedeploy.deployment-group-update-omitting-auto-scaling-groups-keeps-the-launch-hook, autoscaling__codedeploy.removing-asg-while-processes-to-suspend-set-rejected, autoscaling__codedeploy.update-deployment-group-empty-asg-list-detaches-the-launch-hook, autoscaling__codedeploy.update-deployment-group-naming-its-asg-reinstalls-a-deleted-launch-hook, autoscaling__codedeploy.update-deployment-group-omitting-asgs-keeps-membership-and-hook.

Cause 2 of 5 — a blue/green deployment group that copies its Auto Scaling group accepts two Auto Scaling groups.
AWS: Smithy CreateDeploymentGroup binds InvalidBlueGreenDeploymentConfigurationException (errorKind client, httpError 400) and takes blueGreenDeploymentConfiguration -> BlueGreenDeploymentConfiguration.greenFleetProvisioningOption. With greenFleetProvisioningOption.action = COPY_AUTO_SCALING_GROUP the request must name exactly one Auto Scaling group; naming two is refused 400 with __type InvalidBlueGreenDeploymentConfigurationException and the fixed sentence `Exactly one AutoScaling group must be specified when selecting the COPY_AUTO_SCALING_GROUP green fleet provisioning option.` (no request values appear in it), no deployment group is created and no hook is placed on either group.
Emulator: HTTP 200, the deployment group is created.
Why: an SDK call AWS rejects succeeds, so a misconfiguration test passes against the emulator and fails against AWS, and the emulator's state holds a group AWS would never have.
Fix: the CreateDeploymentGroup handler's cross-member validation of blueGreenDeploymentConfiguration against autoScalingGroups, raised before any state is written.
Traces: autoscaling__codedeploy.blue-green-copy-of-two-auto-scaling-groups-rejected.

Cause 3 of 5 — a deployment group's Auto Scaling group is attached even though the service role cannot act on it.
AWS: Smithy UpdateDeploymentGroup binds InvalidRoleException (client, 400), documented as 'The service role ARN was specified in an invalid format. Or, if an Auto Scaling group was specified, the specified service role does not grant the appropriate permissions to Amazon EC2 Auto Scaling.' Recorded behavior: adding an Auto Scaling group through a service role that lacks autoscaling:CompleteLifecycleAction is refused 400 InvalidRoleException with the message template `The service role <serviceRoleArn> doesn't have permission to perform the following operation: autoscaling:CompleteLifecycleAction` — fixed text `The service role ` + the role ARN from the deployment group + ` doesn't have permission to perform the following operation: ` + the missing action; no hook is installed and the group is not attached. Granting the action makes the identical update succeed.
Emulator: HTTP 200 with an empty body (`{}`), the update is applied.
Why: the emulator does not evaluate the service role's Auto Scaling permissions at all, so the whole class of 'CodeDeploy cannot manage this Auto Scaling group' failures is invisible and a client cannot test its role policy.
Fix: the UpdateDeploymentGroup/CreateDeploymentGroup handler's service-role permission check for the Auto Scaling actions, raising InvalidRoleException with the service's sentence.
Traces: autoscaling__codedeploy.deployment-group-role-without-auto-scaling-access-rejected-until-granted.

Cause 4 of 5 — GetDeployment omits ec2DeploymentOptions inherited from the deployment group.
AWS: Smithy DeploymentInfo has member ec2DeploymentOptions -> EC2DeploymentOptions{autoScalingGroupProcessesToSuspend -> AutoScalingGroupProcessesToSuspendList, length 0..4}, and CreateDeployment also takes ec2DeploymentOptions. A CreateDeployment that omits ec2DeploymentOptions inherits the deployment group's configured autoScalingGroupProcessesToSuspend, and GetDeployment reports it under deploymentInfo.ec2DeploymentOptions.autoScalingGroupProcessesToSuspend.
Emulator: deploymentInfo has no ec2DeploymentOptions member at all (the check raises KeyError 'ec2DeploymentOptions').
Why: a client cannot read back which Auto Scaling processes a deployment will suspend, and cannot distinguish an inherited setting from none.
Fix: the CreateDeployment handler/deployment state (inherit the group's ec2DeploymentOptions) and the GetDeployment serializer.
Traces: autoscaling__codedeploy.create-deployment-without-ec2-options-inherits-group-processes-to-suspend.

Cause 5 of 5 — a deployment to a group that targets an Auto Scaling group finds no instances.
AWS: Smithy CreateDeployment/GetDeployment; DeploymentInfo.errorInformation -> ErrorInformation with code -> ErrorCode (which includes NO_INSTANCES). Recorded behavior: a blue/green deployment group whose targets are an Auto Scaling group's running instances resolves those instances as deployment targets and the deployment reaches Succeeded; NO_INSTANCES is reserved for a group whose tag filters/Auto Scaling groups identify no instance.
Emulator: the deployment ends Failed with errorInformation {code: 'NO_INSTANCES', message: 'The deployment failed because no instances were found for your deployment group. Check your deployment group settings to make sure the tags for your Amazon EC2 instances or Auto Scaling groups correctly identify the instances you want to deploy to, and then try again.'} even though the Auto Scaling group holds running instances — the emulator never maps Auto Scaling group membership to deployment targets.
Why: every EC2 deployment driven through an Auto Scaling group fails, so no blue/green copy-the-group flow can complete.
Fix: the deployment's target-resolution step in the codedeploy service — resolve autoScalingGroups membership (as well as tag filters) to instance targets before declaring NO_INSTANCES.
Traces: autoscaling__codedeploy.blue-green-copied-group-takes-traffic-and-kept-original-fleet-stays-running.

## Evidence
Replayed the behavioral suite (simparity-behavioral-aws-v1) against the booted emulator: 176/235 passed; service autoscaling__codedeploy 0/10.

Cause 1: AssertionError 'the recorded hook name should be CodeDeploy's managed launch hook for <deploymentGroupName>: None' (expected a name matching CodeDeploy-managed-automatic-launch-deployment-hook-<dg-without-separators>-<uuid>); and KeyError 'hook' when reading deploymentGroupInfo.autoScalingGroups[0]['hook'] in four further checks.

Cause 2: AssertionError 'the call was accepted, expected a refusal' — expected ('InvalidBlueGreenDeploymentConfigurationException', 'Exactly one AutoScaling group must be specified when selecting the COPY_AUTO_SCALING_GROUP green fleet provisioning option.'), observed HTTP 200.

Cause 3: AssertionError 'expected the call to be refused, but it succeeded: {... HTTPStatusCode: 200, content-length: 2 ...}' — expected HTTP 400 InvalidRoleException / 'The service role <arn> doesn't have permission to perform the following operation: autoscaling:CompleteLifecycleAction'.

Cause 4: KeyError 'ec2DeploymentOptions' reading deploymentInfo['ec2DeploymentOptions']['autoScalingGroupProcessesToSuspend'].

Cause 5: AssertionError "blue/green deployment ended 'Failed': {'code': 'NO_INSTANCES', 'message': 'The deployment failed because no instances were found for your deployment group. ...'}" — expected status 'Succeeded'.

## Steps to Reproduce
1. Boot the emulator and point AWS SDK codedeploy + autoscaling clients at it.
2. Cause 1: create an Auto Scaling group, an application and a deployment group naming it. Expect one lifecycle hook named CodeDeploy-managed-automatic-launch-deployment-hook-<dg>-<uuid> (transition autoscaling:EC2_INSTANCE_LAUNCHING, heartbeat 600, result ABANDON) on the group and GetDeploymentGroup -> autoScalingGroups[0] = {name, hook}; observe no hook and no 'hook' key. Then UpdateDeploymentGroup with autoScalingGroups=[] (hook removed) and again with the name (hook reinstalled).
3. Cause 2: CreateDeploymentGroup with deploymentStyle BLUE_GREEN/WITH_TRAFFIC_CONTROL, greenFleetProvisioningOption COPY_AUTO_SCALING_GROUP and autoScalingGroups=[g1,g2]. Expect 400 InvalidBlueGreenDeploymentConfigurationException with the sentence above; observe 200.
4. Cause 3: give the service role every CodeDeploy/Auto Scaling action EXCEPT autoscaling:CompleteLifecycleAction, then UpdateDeploymentGroup(autoScalingGroups=[g]). Expect 400 InvalidRoleException naming that action and the role ARN; observe 200 {}.
5. Cause 4: set ec2DeploymentOptions.autoScalingGroupProcessesToSuspend on the deployment group, CreateDeployment without ec2DeploymentOptions, then GetDeployment. Expect deploymentInfo.ec2DeploymentOptions.autoScalingGroupProcessesToSuspend to hold the group's list; observe the member missing.
6. Cause 5: run a deployment against a group whose Auto Scaling group holds running instances. Expect Succeeded; observe Failed/NO_INSTANCES.
7. Re-replay the checks in trace_ids.
