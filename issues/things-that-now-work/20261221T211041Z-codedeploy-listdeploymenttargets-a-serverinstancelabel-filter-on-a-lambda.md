Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy.lambda-deployment-targets-instance-label-filter-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy.lambda-deployment-targets-instance-label-filter-rejected|run#32|AssertionError|assert got == ("InvalidDeploymentInstanceTypeException",
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: 93902b1bce4c16ab67141e08e811c86c714618b2

# CodeDeploy ListDeploymentTargets: a ServerInstanceLabel filter on a Lambda deployment is refused with the in-place-deployment sentence instead of the compute-platform one

> _Note: this issue was identified against the code base at commit `93902b1bce4c16ab67141e08e811c86c714618b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDeploymentTargets

## Description
This bundle has 1 net-new root cause in the codedeploy service.

Cause 1 of 1 — ListDeploymentTargets now refuses a ServerInstanceLabel filter on a Lambda-platform deployment (it previously served HTTP 200 with an empty page), but it emits ONE message for two different refusal conditions, so the Lambda/compute-platform case is reported with the in-place-deployment sentence.

AWS: Smithy services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json (com.amazonaws.codedeploy#CodeDeploy_20141006). ListDeploymentTargets.targetFilters -> TargetFilters, a map keyed by TargetFilterName (TargetStatus | ServerInstanceLabel), and the operation binds InvalidDeploymentInstanceTypeException (errorKind client, httpError 400; model doc: 'An instance type was specified for an in-place deployment. Instance types are supported for blue/green deployments only.'). The model documents the error CLASS, not the per-condition message. Recorded behavior: on a deployment whose compute platform is Lambda, a ServerInstanceLabel filter is refused 400 InvalidDeploymentInstanceTypeException with the message 'Instance type filter is not supported for LAMBDA deployment.' — the fixed text is 'Instance type filter is not supported for ' / ' deployment.', and the single variable part is the deployment's compute platform rendered upper-case ('LAMBDA' here, as taken from the deployment's own record). AWS reserves the model's in-place wording for the other condition, an EC2/on-premises IN-PLACE deployment of hosts. A TargetStatus filter on the same Lambda deployment is served normally (the check's Succeeded/Failed filters pass).

Emulator: 400 InvalidDeploymentInstanceTypeException — correct status and correct error code — with the message 'An instance type was specified for an in-place deployment. Instance types are supported for blue/green deployments only' (the model's in-place doc sentence, minus its trailing period). The handler collapses both refusal conditions onto one constant: services/service-com-amazonaws-codedeploy-codedeploy-20141006/src/ops/list_deployment_targets.rs lines 267-280 refuse when `filters.iter().any(TargetFilter::selects_on_label) && !(deployment.is_blue_green() && deployment_targets_are_hosts(&deployment.compute_platform))` and always set `message: Some(crate::state::INSTANCE_TYPE_ON_IN_PLACE_DEPLOYMENT.to_string())`, so the not-a-host-platform branch borrows the in-place branch's sentence.

Why: the message is part of the contract. A client, console or recorded negative test that string-matches CodeDeploy's compute-platform sentence does not match, and an operator debugging a Lambda deployment is told the filter failed because the deployment is 'in-place' — which it is not; the group was created BLUE_GREEN/WITH_TRAFFIC_CONTROL — so the real reason (instance-label filtering does not apply to this compute platform at all) is never reported and the two distinct conditions AWS distinguishes become indistinguishable.

Fix: the ListDeploymentTargets handler's targetFilters gate — split the single refusal into its two conditions and give the non-host compute-platform condition its own message ('Instance type filter is not supported for <PLATFORM> deployment.', the platform taken from the deployment record), keeping the existing in-place sentence for an EC2/on-premises in-place deployment of hosts. Add the new sentence beside crate::state::INSTANCE_TYPE_ON_IN_PLACE_DEPLOYMENT in the service's message constants.

Related, does NOT cover this: open issue 20261218T071012Z-codedeploy-lambda-deployment-target-reads-empty-targetids-message.md lists this check id, but its cause 3 is 'the filter is accepted and answered HTTP 200 with targetIds=[]' and its recorded replay key for this check is the no-refusal assertion ('expected a refusal, but the call returned ...'). The emulator now DOES refuse, so that key no longer reproduces; what remains is the wrong message, filed here. The suite therefore did not mark this check owned.

Traces: codedeploy.lambda-deployment-targets-instance-label-filter-rejected.

## Evidence
Replayed the behavioral suite (simparity-behavioral-aws-v1) against the booted emulator: 214/235 passed; service codedeploy 183/187 with 4 failures, of which this is the only one neither ALREADY FILED nor OWNED by an open issue.

[mismatch] codedeploy.lambda-deployment-targets-instance-label-filter-rejected
check_codedeploy_lambda_deployment_targets_instance_label_filter_rejected.py line 180:
  assert got == ("InvalidDeploymentInstanceTypeException",
                 "Instance type filter is not supported for LAMBDA deployment.")
AssertionError: a ServerInstanceLabel filter: ('InvalidDeploymentInstanceTypeException', 'An instance type was specified for an in-place deployment. Instance types are supported for blue/green deployments only')

Expected (recorded AWS): HTTP 400, __type InvalidDeploymentInstanceTypeException, message 'Instance type filter is not supported for LAMBDA deployment.' — fixed text 'Instance type filter is not supported for ' + ' deployment.', variable part = the deployment's compute platform upper-cased ('LAMBDA').
Actual (emulator): HTTP 400, __type InvalidDeploymentInstanceTypeException, message 'An instance type was specified for an in-place deployment. Instance types are supported for blue/green deployments only'.

The status and error code match; only the message diverges. The same check's immediately preceding reads on the same deployment passed: ListDeploymentTargets with targetFilters={'TargetStatus':['Succeeded']} returned the single Lambda target id '<functionName>:live' and targetFilters={'TargetStatus':['Failed']} returned [], so the TargetStatus path and the deployment itself (status Succeeded, no errorInformation) are correct and the divergence is isolated to the ServerInstanceLabel refusal's wording.

Handler evidence: services/service-com-amazonaws-codedeploy-codedeploy-20141006/src/ops/list_deployment_targets.rs lines 267-280 use crate::state::INSTANCE_TYPE_ON_IN_PLACE_DEPLOYMENT for both the 'not blue/green' and the 'targets are not hosts' conditions; the file's own module doc (lines 21-26) records that single-message intent.

## Steps to Reproduce
1. Boot the emulator and point AWS SDK/CLI clients for codedeploy, lambda and iam at it.
2. Create an IAM execution role for lambda.amazonaws.com and a CodeDeploy service role for codedeploy.amazonaws.com (granting lambda:GetAlias/UpdateAlias/GetFunction/GetFunctionConfiguration on the function and its versions).
3. Create a Lambda function (python3.12) with Publish=true, update its code and publish again so versions 1 and 2 exist, then CreateAlias Name='live' FunctionVersion='1'.
4. CreateApplication with computePlatform='Lambda'; CreateDeploymentGroup with that service role, deploymentConfigName='CodeDeployDefault.LambdaAllAtOnce' and deploymentStyle={deploymentType:'BLUE_GREEN', deploymentOption:'WITH_TRAFFIC_CONTROL'}.
5. CreateDeployment with an AppSpec shifting alias 'live' from version 1 to 2; poll GetDeployment until status='Succeeded'.
6. ListDeploymentTargets(deploymentId=<d>, targetFilters={'TargetStatus':['Succeeded']}) -> ['<functionName>:live'] (passes today).
7. ListDeploymentTargets(deploymentId=<d>, targetFilters={'ServerInstanceLabel':['Blue']}) -> expect HTTP 400 InvalidDeploymentInstanceTypeException with message 'Instance type filter is not supported for LAMBDA deployment.'; observe the same code with 'An instance type was specified for an in-place deployment. Instance types are supported for blue/green deployments only'.
8. Regression guard: the same filter against an EC2/on-premises IN-PLACE deployment must keep the existing in-place sentence.
9. Re-replay the check in trace_ids.
