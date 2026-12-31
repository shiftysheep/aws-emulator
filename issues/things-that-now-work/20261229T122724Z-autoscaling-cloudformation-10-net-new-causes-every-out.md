Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__cloudformation.deploy-asg-instance-refresh-checkpoint-delay-over-maximum-rejected autoscaling__cloudformation.deploy-instance-refresh-bake-time-below-minimum-rejected autoscaling__cloudformation.deploy-instance-refresh-healthy-percentage-range-over-100-rejected autoscaling__cloudformation.deploy-instance-refresh-min-healthy-percentage-over-maximum-rejected autoscaling__cloudformation.deploy-instance-refresh-policy-eleven-alarms-rejected autoscaling__cloudformation.deploy-instance-refresh-policy-max-healthy-over-200-rejected autoscaling__cloudformation.deploy-instance-refresh-repeated-checkpoint-percentage-rejected-group-kept autoscaling__cloudformation.deploy-instance-refresh-scale-in-protected-out-of-enum-rejected autoscaling__cloudformation.deploy-instance-refresh-standby-instances-out-of-enum-rejected autoscaling__cloudformation.deploy-rolling-update-min-active-instances-percent-over-100-rejected
Issue-Key: autoscaling__cloudformation.deploy-asg-instance-refresh-checkpoint-delay-over-maximum-rejected|run#12|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-bake-time-below-minimum-rejected|run#12|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-healthy-percentage-range-over-100-rejected|run#12|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-min-healthy-percentage-over-maximum-rejected|run#12|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-policy-eleven-alarms-rejected|run#18|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-policy-max-healthy-over-200-rejected|run#13|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-repeated-checkpoint-percentage-rejected-group-kept|run#17|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-scale-in-protected-out-of-enum-rejected|run#10|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", f"out-of-enum update ended {status!r}"
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-standby-instances-out-of-enum-rejected|run#10|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", f"out-of-enum update ended {status!r}"
Issue-Key: autoscaling__cloudformation.deploy-rolling-update-min-active-instances-percent-over-100-rejected|run#12|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# autoscaling__cloudformation: 10 net-new causes — every out-of-range/out-of-enum AutoScalingInstanceRefresh and AutoScalingRollingUpdate UpdatePolicy preference is accepted, so the stack update ends UPDATE_COMPLETE instead of UPDATE_ROLLBACK_COMPLETE

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartInstanceRefresh

## Description
Ten distinct UpdatePolicy preference constraints are not enforced when a CloudFormation stack update refreshes an AWS::AutoScaling::AutoScalingGroup. In every case AWS fails the Group resource and rolls the stack back (final stack status UPDATE_ROLLBACK_COMPLETE, a Group UPDATE_FAILED event whose ResourceStatusReason wraps an Auto Scaling 400 refusal, the group kept on its previous launch template version, and no refresh ever run with the refused value), while the emulator completes the update (UPDATE_COMPLETE). Each constraint is its own rule and must be closed separately.

Common AWS shape (recorded behavior only; reference https://docs.aws.amazon.com/AWSCloudFormation/latest/TemplateReference/aws-attribute-updatepolicy.html): the Group's UPDATE_FAILED ResourceStatusReason is 'Resource handler returned message: "<auto-scaling message> (Service: AutoScaling, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)'. For member-constraint refusals <auto-scaling message> is "<n> validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: <constraint>" — fixed text with <value> taken from the template's preference and <member path> the camelCase request path; the request id, token and attempt count are per-run values and are not part of the requirement.

Common emulator shape: the update is accepted, the stack reaches UPDATE_COMPLETE, no UPDATE_FAILED row for the Group is emitted, and the group is moved onto the new launch template version.

Common Why: CloudFormation deployments that AWS refuses silently succeed against the emulator. A template carrying an illegal refresh preference is validated as good, the group is actually migrated, and the rollback a client's pipeline depends on (keep the old launch template version, run no refresh with the bad value) never happens — the emulator's verdict on a deployment is the opposite of AWS's.

Common Fix: the AutoScalingGroup resource handler's update path must hand the UpdatePolicy preferences to Auto Scaling's StartInstanceRefresh validation and propagate its 400 as a resource failure that triggers stack rollback; the missing bounds/enum checks belong in StartInstanceRefresh's request validation.

Cause 1 of 10: AutoScalingInstanceRefresh Preferences.CheckpointDelay above the 172800 s maximum must be refused (member path preferences.checkpointDelay). Emulator accepts it; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-asg-instance-refresh-checkpoint-delay-over-maximum-rejected

Cause 2 of 10: Preferences.BakeTime below its 0 minimum (value -1) must be refused with "...Value '-1' at 'preferences.bakeTime' failed to satisfy constraint: ...". Emulator accepts it; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-instance-refresh-bake-time-below-minimum-rejected

Cause 3 of 10: the span between MinHealthyPercentage and MaxHealthyPercentage must not exceed 100 — {MinHealthyPercentage: 99, MaxHealthyPercentage: 200} must be refused while {99, 199} is accepted. Emulator accepts the out-of-range pair; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-instance-refresh-healthy-percentage-range-over-100-rejected

Cause 4 of 10: Preferences.MinHealthyPercentage above 100 (value 101) must be refused with "...Value '101' at 'preferences.minHealthyPercentage' failed to satisfy constraint: ..." while 100 is accepted. Emulator accepts 101; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-instance-refresh-min-healthy-percentage-over-maximum-rejected

Cause 5 of 10: Preferences.AlarmSpecification.Alarms is capped at 10 — 11 alarms must be refused with the Auto Scaling message "The CloudWatch alarm specification contains more than the maximum allowed number of alarms (10)." (fixed text; the cap 10 is the rule, not a recorded value) while 10 alarms are accepted. Emulator accepts 11; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-instance-refresh-policy-eleven-alarms-rejected

Cause 6 of 10: Preferences.MaxHealthyPercentage above 200 (value 201) must be refused while 200 is accepted, and no refresh may run with a MaxHealthyPercentage other than 200. Emulator accepts 201; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-instance-refresh-policy-max-healthy-over-200-rejected

Cause 7 of 10: Preferences.CheckpointPercentages must contain each percentage at most once — a list repeating a value must be refused with the same refusal StartInstanceRefresh gives for those checkpoints, the group must keep its launch template version, and no refresh may run with the repeated list; the identical update with distinct checkpoints is accepted. Emulator accepts the repeated list; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-instance-refresh-repeated-checkpoint-percentage-rejected-group-kept

Cause 8 of 10: Preferences.ScaleInProtectedInstances outside its enum must be refused. CloudFormation forwards the out-of-enum value to Auto Scaling as null, so the refusal echoes value 'null' at member path preferences.scaleInProtectedInstances and states the whole allowed set {Refresh, Ignore, Wait}; the rollback refresh then carries the prior preference and the same update with 'Refresh' succeeds and records 'Refresh'. Emulator accepts the out-of-enum value; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-instance-refresh-scale-in-protected-out-of-enum-rejected

Cause 9 of 10: Preferences.StandbyInstances outside its enum must be refused the same way — value 'null' at preferences.standbyInstances with the allowed set {Terminate, Ignore, Wait} — while 'Terminate' succeeds and is recorded. Emulator accepts the out-of-enum value; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-instance-refresh-standby-instances-out-of-enum-rejected

Cause 10 of 10: AutoScalingRollingUpdate MinActiveInstancesPercent above 100 (value 101) must fail the Group update with a reason naming the member MinActiveInstancesPercent and the range [0, 100], after which the stack rolls back to the old launch template; 100 is accepted. Emulator accepts 101; stack ends UPDATE_COMPLETE. Trace: autoscaling__cloudformation.deploy-rolling-update-min-active-instances-percent-over-100-rejected

## Evidence
All ten checks fail on the same terminal-status assertion, with the per-cause value shown above:
  deploy-asg-instance-refresh-checkpoint-delay-over-maximum-rejected -> AssertionError: over-maximum update ended 'UPDATE_COMPLETE': [('Group','CREATE_COMPLETE'),('Group','UPDATE_COMPLETE')]
  deploy-instance-refresh-bake-time-below-minimum-rejected -> AssertionError: out-of-range update ended 'UPDATE_COMPLETE': [('Template','UPDATE_COMPLETE'),('Group','UPDATE_COMPLETE'),(<stack>,'UPDATE_COMPLETE')]
  deploy-instance-refresh-healthy-percentage-range-over-100-rejected -> AssertionError: out-of-range update ended 'UPDATE_COMPLETE': [...]
  deploy-instance-refresh-min-healthy-percentage-over-maximum-rejected -> AssertionError: out-of-range update ended 'UPDATE_COMPLETE': [...]
  deploy-instance-refresh-policy-eleven-alarms-rejected -> AssertionError: the 11-alarm update ended 'UPDATE_COMPLETE': [... ('Pool','UPDATE_COMPLETE') ...]
  deploy-instance-refresh-policy-max-healthy-over-200-rejected -> AssertionError: the 201 update ended 'UPDATE_COMPLETE': [... ('RefreshGroup','UPDATE_COMPLETE') ...]
  deploy-instance-refresh-repeated-checkpoint-percentage-rejected-group-kept -> AssertionError: the repeated checkpoint update ended 'UPDATE_COMPLETE': [...]
  deploy-instance-refresh-scale-in-protected-out-of-enum-rejected -> AssertionError: out-of-enum update ended 'UPDATE_COMPLETE'
  deploy-instance-refresh-standby-instances-out-of-enum-rejected -> AssertionError: out-of-enum update ended 'UPDATE_COMPLETE'
  deploy-rolling-update-min-active-instances-percent-over-100-rejected -> AssertionError: out-of-range update ended 'UPDATE_COMPLETE': [('Template','UPDATE_COMPLETE'),('Group','UPDATE_COMPLETE'),(<stack>,'UPDATE_COMPLETE')]
Expected in each case: final stack status UPDATE_ROLLBACK_COMPLETE with exactly one UPDATE_FAILED row for the group's logical id, whose ResourceStatusReason wraps (HandlerErrorCode InvalidRequest, Service AutoScaling, Status Code 400) the Auto Scaling validation message quoted per cause, the group still on launch template version 1, and no refresh recorded with the refused preference.

## Steps to Reproduce
For each cause: create a stack containing an AWS::AutoScaling::AutoScalingGroup with UpdatePolicy.AutoScalingInstanceRefresh (Strategy "Rolling") — or UpdatePolicy.AutoScalingRollingUpdate for cause 10 — whose Preferences hold the in-range/in-enum control value, and wait for CREATE_COMPLETE. Then UpdateStack with the identical template except that (a) the launch template changes so a refresh is triggered and (b) the preference is set to the out-of-range/out-of-enum value named in the cause. Poll DescribeStacks for the terminal status and read DescribeStackEvents.
Observed: the stack reaches UPDATE_COMPLETE and the group moves to the new launch template version.
Expected: UPDATE_ROLLBACK_COMPLETE, a Group UPDATE_FAILED event carrying the Auto Scaling 400 refusal, the group kept on its prior version, and no instance refresh with the refused preference.
