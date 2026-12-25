Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__lambda.complete-lifecycle-action-on-a-retained-instance-rejected-until-terminate-restarts-the-hook
Issue-Key: auto-scaling|CreateAutoScalingGroup|InvalidQueryParameter
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 39c6c33ab6f1a7c36812924e2efa6f0ce75350c8

# autoscaling__lambda: REOPENS — CreateAutoScalingGroup now refuses an InstanceLifecyclePolicy supplied without a LifecycleHookSpecificationList, which AWS accepts

> _Note: this issue was identified against the code base at commit `39c6c33ab6f1a7c36812924e2efa6f0ce75350c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
REOPENS 20261217T053949Z-autoscaling-10-net-new-causes-deletetags-ignores-tag.md: its fix left the call refused.

Cause 1 of 1: that issue's Cause 8 asked for a guard cross-checking InstanceLifecyclePolicy against the request's LifecycleHookSpecificationList. The guard that landed fires whenever the request carries InstanceLifecyclePolicy and does not itself declare an ABANDON terminate hook — including the common case where the request declares NO lifecycle hooks at all and the ABANDON terminate hook is attached afterwards with PutLifecycleHook. CreateAutoScalingGroup is now refused for a request AWS accepts.

AWS: CreateAutoScalingGroup accepts InstanceLifecyclePolicy={'RetentionTriggers': {'TerminateHookAbandon': 'retain'}} on a request with no LifecycleHookSpecificationList: the group is created (HTTP 200) and DescribeAutoScalingGroups reads the policy back verbatim. The ABANDON terminate hook the policy needs in order to ever fire may be added later with PutLifecycleHook — the terminate hook and the retention policy are independently mutable members of the group, and AWS does not require them to be supplied in the same request. The refusal the referenced issue documents (error code InvalidQueryParameter, HTTP 400, message 'InstanceLifecyclePolicy requires at least one terminate lifecycle hook with default result ABANDON. Configure a terminate lifecycle hook with ABANDON result, or remove InstanceLifecyclePolicy and try again.' — entirely fixed text) applies to a request that DOES declare a terminate hook and gives it DefaultResult CONTINUE, i.e. a configuration that contradicts itself inside one request. (recorded behavior only for the scope of the rule: Smithy models InstanceLifecyclePolicy and LifecycleHookSpecificationList as independent optional members of CreateAutoScalingGroupType with no cross-member constraint, so which combinations are refused is a service rule the recordings pin.)

Emulator: CreateAutoScalingGroup(AutoScalingGroupName=..., LaunchTemplate=..., MinSize=0, MaxSize=1, DesiredCapacity=1, VPCZoneIdentifier=..., InstanceLifecyclePolicy={'RetentionTriggers': {'TerminateHookAbandon': 'retain'}}) — no LifecycleHookSpecificationList at all — is refused with InvalidQueryParameter and exactly that message. No group is created, so everything downstream (the launch, PutLifecycleHook of the EC2_INSTANCE_TERMINATING hook with DefaultResult ABANDON, the Lambda target completing the action, the Terminating:Retained hold, and the CompleteLifecycleAction refusal on the retained instance) is unreachable.

Why: the usual order of operations — create the group, then attach lifecycle hooks — no longer works in the emulator. A client that creates a retention-policy group and attaches its ABANDON terminate hook in a second call gets a hard 400 on a request real AWS answers 200, and the whole instance-retention surface becomes untestable.

Fix: the CreateAutoScalingGroup handler's InstanceLifecyclePolicy validation — the guard must only fire when the SAME request declares a terminate lifecycle hook whose DefaultResult is not ABANDON; a request that declares no lifecycle hooks must be accepted and the policy stored.

Traces: autoscaling__lambda.complete-lifecycle-action-on-a-retained-instance-rejected-until-terminate-restarts-the-hook. (The two other autoscaling__lambda failures in this run are already carried by the open issue 20261217T053949Z-autoscaling-lambda-3-net-new-causes-a-lifecycle.md and are not part of this one.)

## Evidence
Expected: CreateAutoScalingGroup returns HTTP 200 and DescribeAutoScalingGroups reports InstanceLifecyclePolicy == {'RetentionTriggers': {'TerminateHookAbandon': 'retain'}}.

Actual (replay of autoscaling__lambda.complete-lifecycle-action-on-a-retained-instance-rejected-until-terminate-restarts-the-hook):
  botocore.exceptions.ClientError: An error occurred (InvalidQueryParameter) when calling the CreateAutoScalingGroup operation: InstanceLifecyclePolicy requires at least one terminate lifecycle hook with default result ABANDON. Configure a terminate lifecycle hook with ABANDON result, or remove InstanceLifecyclePolicy and try again.

The request that was refused carries no LifecycleHookSpecificationList member whatsoever — the EC2_INSTANCE_TERMINATING hook with DefaultResult ABANDON is added by a later PutLifecycleHook call in the same scenario, after the instance reaches InService. Message text itself is correct and matches the referenced fixed issue; the defect is the condition under which it is emitted.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point an autoscaling client at it.
2. Create a launch template and a subnet.
3. Call CreateAutoScalingGroup with AutoScalingGroupName, that LaunchTemplate, MinSize=0, MaxSize=1, DesiredCapacity=1, VPCZoneIdentifier and InstanceLifecyclePolicy={'RetentionTriggers': {'TerminateHookAbandon': 'retain'}}, and NO LifecycleHookSpecificationList.
4. AWS answers HTTP 200 and DescribeAutoScalingGroups reads the policy back; the emulator answers 400 InvalidQueryParameter with the ABANDON-terminate-hook message.
5. Confirm the guard is meant to be narrower: repeat the call adding LifecycleHookSpecificationList=[{LifecycleHookName, LifecycleTransition: 'autoscaling:EC2_INSTANCE_TERMINATING', DefaultResult: 'CONTINUE'}] — that request, and only that one, is the one AWS refuses with this code and message.
