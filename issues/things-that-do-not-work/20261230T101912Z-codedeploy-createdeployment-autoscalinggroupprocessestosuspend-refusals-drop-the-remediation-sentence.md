Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-create-deployment-process-name-length-bound
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-create-deployment-process-name-length-bound codedeploy-create-deployment-processes-to-suspend-count-bound codedeploy-create-deployment-unsupported-process-to-suspend-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|CreateDeployment|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: ecc7a79b376b2958a5507eb279382959668dcfa4

# CodeDeploy CreateDeployment autoScalingGroupProcessesToSuspend refusals drop the remediation sentence

> _Note: this issue was identified against the code base at commit `ecc7a79b376b2958a5507eb279382959668dcfa4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
This issue has 1 cause (one cluster, 6 affected steps across 3 fixtures), all one shared fault: when CreateDeployment refuses an ec2DeploymentOptions.autoScalingGroupProcessesToSuspend value, the emulator emits the first part of CodeDeploy's message but TRUNCATES its final remediation sentence 'Remove the invalid process names, and then try again.' The HTTP status (400) and the error class are right; the message text is short by one sentence.

Cause 1 of 1 - CreateDeployment, ec2DeploymentOptions.autoScalingGroupProcessesToSuspend validation message is truncated.

AWS: Smithy (services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json, com.amazonaws.codedeploy#CodeDeploy_20141006): CreateDeployment.ec2DeploymentOptions -> EC2DeploymentOptions.autoScalingGroupProcessesToSuspend -> AutoScalingGroupProcessesToSuspendList, @length(min 0, max 4), member AutoScalingGroupProcess, an @enum with values Terminate, AZRebalance, InstanceRefresh, ScheduledActions and @length(min 1, max 255). The modeled error for a bad entry is InvalidAutoScalingGroupProcessToSuspendException (httpError 400, client), whose doc states 'Valid values are Terminate, AZRebalance, InstanceRefresh, and ScheduledActions. Process names are case sensitive.' The recording shows that CodeDeploy words every refusal in this family as a three-part message: the rule that was broken, then the sentence 'Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate.' (the enum's values, alphabetically ordered), then the remediation sentence 'Remove the invalid process names, and then try again.' For the member-length rule the first part is 'Each process name in autoScalingGroupProcessesToSuspend can be at most <max> characters long.' - fixed text whose only variable part is the modeled bound, 255. The valid-value sentence and the remediation sentence are fixed text with NO variable parts; the enum list is the model's, not one request's.

Emulator: returns 400 with the same error class and the same first two sentences, but stops there - the recorded representative expects '... can be at most 255 characters long. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate. Remove the invalid process names, and then try again.' and the emulator serves '... can be at most 255 characters long. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate.' The same truncation shows up for the sibling rules in this cluster: the list-size bound (@length max 4) and the unsupported/incorrectly-cased process name, so the dropped sentence is a property of the shared message builder for this member, not of one rule.

Why: the error message is part of the API contract. A client, test or console surface that matches CodeDeploy's documented sentence for this refusal - or that presents the remediation text to a user - sees a message CodeDeploy never returns, so an exact-match assertion fails and the user loses the instruction that tells them how to recover. Because the status and error code are correct, nothing else signals the difference: the failure surfaces only as mismatched text.

Fix: the CreateDeployment input validation in the codedeploy service (services/service-com-amazonaws-codedeploy-codedeploy-20141006) - the validator that builds the autoScalingGroupProcessesToSuspend refusal message must append CodeDeploy's trailing remediation sentence after the valid-values sentence, for every rule in that family (member length, list size, and unrecognised/wrongly-cased process name).

Note: the open issue 20261209T141401Z-codedeploy-name-constraint-refusals-return-generic-framework-validation.md covers CodeDeploy name-constraint refusals that return generic Smithy constraint text; it does NOT cover this operation/member, where the service-specific message is produced but truncated.

Traces: codedeploy-create-deployment-process-name-length-bound#task#6 (representative; cluster also covers that fixture's task#7), codedeploy-create-deployment-processes-to-suspend-count-bound#task#6 and #task#7, codedeploy-create-deployment-unsupported-process-to-suspend-rejected#task#8.

## Evidence
Replayed corpus simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 1162 steps, 1153 passed, 9 mismatched, score 99.2%). Cluster divergence_key 'service=codedeploy|CreateDeployment|status=400->400|keys=$.message', verdict=mismatch, expected_status 400, actual_status 400, affected_count 5 beyond the representative.

Representative codedeploy-create-deployment-process-name-length-bound#task#6:
  $.message expected: "Each process name in autoScalingGroupProcessesToSuspend can be at most 255 characters long. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate. Remove the invalid process names, and then try again."
  $.message got:      "Each process name in autoScalingGroupProcessesToSuspend can be at most 255 characters long. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate."
  Difference: the trailing fixed sentence 'Remove the invalid process names, and then try again.' is absent. The '255' and the four enum values are the model's bound and the model's enum, not per-run values.

Also affected by the same cluster: codedeploy-create-deployment-process-name-length-bound#task#7, codedeploy-create-deployment-processes-to-suspend-count-bound#task#6, codedeploy-create-deployment-processes-to-suspend-count-bound#task#7, codedeploy-create-deployment-unsupported-process-to-suspend-rejected#task#8.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client at it.
2. Create an application and a deployment group so CreateDeployment reaches input validation.
3. Call CreateDeployment(applicationName=<existing app>, deploymentGroupName=<existing group>, revision={revisionType:'S3', s3Location:{bucket:'b', key:'k', bundleType:'zip'}}, ec2DeploymentOptions={autoScalingGroupProcessesToSuspend:['<a 256-character name>']}).
4. Expect HTTP 400 with message 'Each process name in autoScalingGroupProcessesToSuspend can be at most 255 characters long. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate. Remove the invalid process names, and then try again.'; observe the same message with the final sentence missing.
5. Repeat with a 5-entry list (exceeds @length max 4) and with ['terminate'] (wrong case) - both refusals are truncated the same way.
6. Re-replay the fixtures/steps in Issue-Trace/Issue-Step and Issue-Trace-Ids to confirm the fix.
