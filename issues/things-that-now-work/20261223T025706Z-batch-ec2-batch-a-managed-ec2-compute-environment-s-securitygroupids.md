Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__ec2.compute-environment-instance-type-overrides-template-and-security-groups-combine
Issue-Key: batch__ec2.compute-environment-instance-type-overrides-template-and-security-groups-combine|run#23|AssertionError|assert attached == expected, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.ec2#AmazonEC2
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# batch: a managed EC2 compute environment's securityGroupIds replace the launch template's instead of combining with them

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment

## Description
One root cause, grounded in one failing behavioural check listed under `### batch__ec2`.

Cause 1 of 1: instances launched by a managed EC2 compute environment carry only the environment's security groups, dropping the ones its launch template declares.

AWS: Smithy (batch) — `CreateComputeEnvironment.computeResources` is a `ComputeResource` whose `securityGroupIds` is documented as the security groups associated with the instances launched in the environment, and whose `launchTemplate` is a `LaunchTemplateSpecification`. AWS documents that one or more security groups must be specified either in `securityGroupIds` or in the launch template, and that when both are given they are *combined*: the launched instance ends up in the union of the environment's `securityGroupIds` and the template's `SecurityGroupIds`. (This is the one launch-template field Batch does not override — `instanceTypes` does override the template's `InstanceType`, which the same recording confirms.) The recording shows the instance and its single primary ENI each holding both groups.

Emulator: launches the instance with exactly one security group — the compute environment's. The launch template's `SecurityGroupIds` entry is dropped entirely from both the instance's `SecurityGroups` and its primary network interface's `Groups`. The compute environment itself reads back correctly (`computeResources.securityGroupIds` is the environment's single group) and the `instanceTypes` override is applied correctly, so the defect is confined to how the two group sources are merged at launch.

Why: a client that puts baseline egress/ingress rules in the launch template and workload-specific rules in `securityGroupIds` (the documented way to layer them) gets instances missing half their network policy. Connections the template's group was meant to allow are silently dropped, and nothing in the Batch API surface reports the loss — DescribeComputeEnvironments still shows what was requested.

Fix: the compute-environment instance-launch path — where `computeResources.securityGroupIds` and the resolved launch-template `SecurityGroupIds` are turned into the RunInstances network-interface specification. Union the two sets rather than letting the environment's list replace the template's.

Traces: batch__ec2.compute-environment-instance-type-overrides-template-and-security-groups-combine.

## Evidence
Check batch__ec2.compute-environment-instance-type-overrides-template-and-security-groups-combine:

Setup: launch template with LaunchTemplateData={'InstanceType':'t3.micro','SecurityGroupIds':[<template sg>]}; CreateComputeEnvironment(type=MANAGED, computeResources={type:'EC2', instanceTypes:['c5.large'], securityGroupIds:[<environment sg>], launchTemplate:{launchTemplateName:<name>, version:'$Latest'}, ...}).

Expected (real AWS): the one launched instance is of type c5.large (the environment's instanceTypes override the template's t3.micro) AND holds both security groups, on the instance and on its single primary ENI:
  sorted(instance['SecurityGroups'][*]['GroupId'])            == sorted([<environment sg>, <template sg>])
  sorted(instance['NetworkInterfaces'][0]['Groups'][*]['GroupId']) == the same pair

Actual (emulator):
  AssertionError: instance holds 1 security groups; the environment's is present, the template's is absent

The earlier assertions in the same run passed against the emulator: the compute environment reached status VALID, DescribeComputeEnvironments read computeResources.securityGroupIds back as [<environment sg>], and the launched instance's InstanceType was the environment's c5.large — so only the group merge diverges.

## Steps to Reproduce
1. Create a VPC with subnets, plus two security groups: <environment sg> and <template sg>.
2. ec2 CreateLaunchTemplate(LaunchTemplateName=<lt>, LaunchTemplateData={'InstanceType':'t3.micro','SecurityGroupIds':[<template sg>],'TagSpecifications':[{'ResourceType':'instance','Tags':[{'Key':'sim2real','Value':<label>}]}]}).
3. batch CreateComputeEnvironment(computeEnvironmentName=<ce>, type='MANAGED', state='ENABLED', computeResources={'type':'EC2','allocationStrategy':'BEST_FIT_PROGRESSIVE','minvCpus':2,'desiredvCpus':2,'maxvCpus':2,'instanceTypes':['c5.large'],'subnets':<subnets>,'securityGroupIds':[<environment sg>],'instanceRole':<instance profile arn>,'launchTemplate':{'launchTemplateName':<lt>,'version':'$Latest'},'tags':{'sim2real':<label>}}).
4. Poll batch DescribeComputeEnvironments until status is VALID.
5. Poll ec2 DescribeInstances filtered on tag sim2real=<label> until one instance exists.
6. Read instance['SecurityGroups'] and instance['NetworkInterfaces'][0]['Groups'] — expect both <environment sg> and <template sg>; observe only <environment sg>.
