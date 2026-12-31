Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-create-deployment-file-exists-behavior-outside-enum
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-create-deployment-file-exists-behavior-outside-enum codedeploy-create-deployment-process-name-length-bound codedeploy-create-deployment-processes-to-suspend-count-bound codedeploy-create-deployment-tag-set-filter-type-rejected codedeploy-create-deployment-unsupported-process-to-suspend-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|CreateDeployment|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: 32ade1c6113f179dc47051cf783c38fe087c2e92

# CodeDeploy CreateDeployment unsupported-process refusal drops the trailing remediation sentence from its message

> _Note: this issue was identified against the code base at commit `32ade1c6113f179dc47051cf783c38fe087c2e92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
This issue has 1 cause.

Cause 1 of 1 — CreateDeployment refuses an ec2DeploymentOptions.autoScalingGroupProcessesToSuspend entry that is outside the modeled enum with the right status and the right error class, but with a TRUNCATED message: the final remediation sentence AWS appends is missing.

AWS: Smithy (services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json, com.amazonaws.codedeploy#CodeDeploy_20141006): CreateDeployment.ec2DeploymentOptions -> EC2DeploymentOptions.autoScalingGroupProcessesToSuspend -> AutoScalingGroupProcessesToSuspendList (@length min 0 max 4) of AutoScalingGroupProcess, an enum whose only values are Terminate, AZRebalance, InstanceRefresh, ScheduledActions. The modeled error for a bad entry is InvalidAutoScalingGroupProcessToSuspendException (client, httpError 400), documented as "The autoScalingGroupProcessesToSuspend list in ec2DeploymentOptions contains a process that is not valid. Valid values are Terminate, AZRebalance, InstanceRefresh, and ScheduledActions. Process names are case sensitive." The recorded response is HTTP 400 with message:

  "These Auto Scaling processes cannot be suspended during a deployment: '<names>'. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate. Remove them, and then try again."

Message template: the fixed text is "These Auto Scaling processes cannot be suspended during a deployment: '", then "'. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate. Remove them, and then try again." — note the sentence "Remove them, and then try again." is part of that fixed text. The only variable part is <names>: the offending entr(ies) taken verbatim from the request's autoScalingGroupProcessesToSuspend list ('Launch' in the recording — that value fills the template, it is not part of it). The valid-values enumeration is the modeled AutoScalingGroupProcess value set rendered in alphabetical order, so it too is fixed.

Emulator: HTTP 400 with the same error class and the same opening clause, but the message stops after the valid-values sentence — "These Auto Scaling processes cannot be suspended during a deployment: 'Launch'. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate." The trailing "Remove them, and then try again." is never emitted. Only $.message diverges; expected status 400, actual status 400.

Why: the error message is part of the API contract. A client or test that matches CodeDeploy's documented sentence for this refusal (exact-match assertions, log scrapers, UIs that surface the remediation text to the operator) does not recognise the emulator's reply, and the user loses the remediation instruction that tells them how to proceed. Because the status and error class are correct, the defect is silent — the request is refused for the right reason with the wrong words, so it is only caught by text comparison.

Fix: the CreateDeployment handler's input validation for ec2DeploymentOptions.autoScalingGroupProcessesToSuspend in the codedeploy service — the message builder that raises InvalidAutoScalingGroupProcessToSuspendException must emit the full fixed text including the trailing remediation sentence, not stop at the valid-values list. Note the separate open issue 20261209T141401Z-codedeploy-name-constraint-refusals-return-generic-framework-validation.md covers CodeDeploy *name* constraint messages (generic Smithy constraint text instead of the service's own sentences); it does not cover CreateDeployment or this auto-scaling-process message, so this is net-new.

Traces: codedeploy-create-deployment-file-exists-behavior-outside-enum#task#8 (representative); the same cluster also covers codedeploy-create-deployment-process-name-length-bound#task#6 and #task#7, codedeploy-create-deployment-processes-to-suspend-count-bound#task#6 and #task#7, codedeploy-create-deployment-tag-set-filter-type-rejected#task#8, and codedeploy-create-deployment-unsupported-process-to-suspend-rejected#task#6, #task#7 and #task#8 — 9 affected steps in all.

## Evidence
Replayed corpus simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 1162 steps, 1148 passed, 14 mismatched, score 98.8%). One cluster, service=codedeploy, operation=CreateDeployment, verdict=mismatch, divergence_key codedeploy|CreateDeployment|status=400->400|keys=$.message, 9 affected steps.

Representative step codedeploy-create-deployment-file-exists-behavior-outside-enum#task#8:
  expected_status 400, actual_status 400
  $.message: value_mismatch
    expected: "These Auto Scaling processes cannot be suspended during a deployment: 'Launch'. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate. Remove them, and then try again."
    actual:   "These Auto Scaling processes cannot be suspended during a deployment: 'Launch'. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate."

The sole difference is the absent trailing sentence "Remove them, and then try again." ('Launch' is the request's offending process name and is a value, not part of the requirement.)

Model grounding: Smithy AutoScalingGroupProcess enum values = [Terminate, AZRebalance, InstanceRefresh, ScheduledActions]; CreateDeployment errors include InvalidAutoScalingGroupProcessToSuspendException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client at it.
2. Create an application and an EC2/On-premises deployment group so CreateDeployment reaches input validation.
3. Call CreateDeployment with applicationName=<that app>, deploymentGroupName=<that group>, a valid revision, and ec2DeploymentOptions={autoScalingGroupProcessesToSuspend: ['Launch']} (any value outside the AutoScalingGroupProcess enum).
4. Expect HTTP 400 with message exactly "These Auto Scaling processes cannot be suspended during a deployment: 'Launch'. Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate. Remove them, and then try again."
5. Observe HTTP 400 with the same message minus the final sentence "Remove them, and then try again."
6. Re-replay codedeploy-create-deployment-file-exists-behavior-outside-enum#task#8 (and the other eight steps named under Traces) to confirm the fix.
