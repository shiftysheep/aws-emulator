Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.deep-autoscaling-1-asg-recon-refresh-without-max-healthy-no-surge autoscaling.rollback-of-a-refresh-cancelled-without-waiting-rejected autoscaling.start-instance-refresh-bake-time-above-two-days-rejected
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.deep-autoscaling-1-asg-recon-refresh-without-max-healthy-no-surge|run#18|AssertionError|assert max(live_counts) <= DESIRED, (
Issue-Key: auto-scaling|CompleteLifecycleAction|ValidationError
Issue-Key: autoscaling.start-instance-refresh-bake-time-above-two-days-rejected|_wait#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 6b98598d437d4356e18b9c70627e63ca03ffab6f

# autoscaling: 3 net-new causes — an instance refresh surges above desired capacity when MaxHealthyPercentage is omitted, a member held at Pending:Wait has no active lifecycle action, and a refresh on a zero-capacity group never goes terminal

> _Note: this issue was identified against the code base at commit `6b98598d437d4356e18b9c70627e63ca03ffab6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartInstanceRefresh

## Description
Three distinct root causes in the Auto Scaling instance-refresh / lifecycle-hook engine, all grounded in failing behavioral checks of this suite. (The on-disk Smithy model for the autoscaling crate was not reachable in this finder checkout — no services/service-com-amazonaws-autoscaling-*/smithy-model/*.json resolved — so the AWS side is cited from the Auto Scaling API Reference for RefreshPreferences / CompleteLifecycleAction plus the recorded responses; each citation says which.)

Cause 1 of 3: StartInstanceRefresh launches a replacement before terminating, surging the fleet above the group's desired capacity, when MaxHealthyPercentage is omitted.
  AWS: RefreshPreferences.MaxHealthyPercentage has range 100-200 and is OPTIONAL (AWS API Reference API_RefreshPreferences; the model was not reachable here). When it is not specified, the rolling replacement is bounded above by the group's desired capacity: Auto Scaling terminates an instance first and then launches its replacement, so the number of live (pending|running) instances EC2 attributes to the group never exceeds DesiredCapacity, even at MinHealthyPercentage=100. Surging above desired capacity is only permitted when the caller asks for it with MaxHealthyPercentage > 100.
  Emulator: with Preferences={MinHealthyPercentage:100, InstanceWarmup:0, SkipMatching:false} and NO MaxHealthyPercentage on a group with DesiredCapacity=2/MaxSize=4, EC2 reported 3 live instances attributed to the group while the refresh was InProgress — samples (t, live, healthy, status) = [(0,2,2,'Pending'), (5,3,3,'InProgress'), (10,2,2,'InProgress'), (15,3,3,'InProgress'), (20,2,2,'InProgress'), (25,2,2,'Successful')]. It replaces launch-first in every case, treating the omitted MaxHealthyPercentage as if 200 had been supplied.
  Why: a client that sized its subnet IP space, instance quota, licence count or budget off DesiredCapacity (the contract for a refresh without MaxHealthyPercentage) gets one more running instance per batch than AWS would ever create, and the distinction between the default and an explicit MaxHealthyPercentage=200 becomes unobservable — so a surge-sensitive deployment cannot be modelled at all.
  Fix: the instance-refresh driver/state machine in the autoscaling service (the component that picks terminate-first vs launch-first per batch from RefreshPreferences) must default to a bound of DesiredCapacity when MaxHealthyPercentage is absent.
  Traces: autoscaling.deep-autoscaling-1-asg-recon-refresh-without-max-healthy-no-surge.

Cause 2 of 3: an instance the group itself reports in Pending:Wait has no active lifecycle action, so CompleteLifecycleAction refuses it with ValidationError.
  AWS: CompleteLifecycleAction addressed by InstanceId, for a hook the group carries and an instance DescribeAutoScalingGroups reports with LifecycleState 'Pending:Wait', succeeds with HTTP 200 and an empty body, and releases the instance toward InService. The ValidationError 'No active Lifecycle Action found with instance ID <instance-id> and HookName <hook-name>' is AWS's refusal for an action that was ALREADY consumed (or never created) — fixed text 'No active Lifecycle Action found with instance ID ' / ' and HookName ', variable parts the InstanceId from the request and the LifecycleHookName from the request (AWS API Reference API_CompleteLifecycleAction; recorded behavior of the consumed-action case in this suite).
  Emulator: in the rollback scenario the launch hook 'hold-launch' (EC2_INSTANCE_LAUNCHING, HeartbeatTimeout=1800, DefaultResult=CONTINUE) is installed, the refresh launches a new member, DescribeAutoScalingGroups reports that member in Pending:Wait (the poll for it succeeded), and the very next CompleteLifecycleAction for that hook + instance is refused: ClientError (ValidationError) 'No active Lifecycle Action found with instance ID i-01d02c5c135df19d1' — i.e. the held instance carries no active lifecycle action in the emulator's state. Secondary, in the same response: the message omits the ' and HookName <hook-name>' clause AWS appends when the call addresses the action by InstanceId (the related open issue 20261215T173520Z-autoscaling-a-launch-held-by-two-ec2-instance.md covers the consumed-action variant of this refusal in a different scenario; it does not cover a Pending:Wait member having no action at all).
  Why: a client that implements the documented hook handshake — observe Pending:Wait, do work, CompleteLifecycleAction — is refused, so the instance can never be released and the group never converges; a refusal is also the opposite verdict from the success AWS returns, so error handling around the hook inverts.
  Fix: the autoscaling state that records a pending lifecycle action per (group, hook, instance) must create the action whenever a launching hook holds an instance at Pending:Wait (including instances launched by an instance refresh and by a rollback), and CompleteLifecycleAction's handler must resolve it by InstanceId; its refusal message must include the HookName clause.
  Traces: autoscaling.rollback-of-a-refresh-cancelled-without-waiting-rejected.

Cause 3 of 3: an instance refresh started on a group with DesiredCapacity 0 never reaches a terminal status.
  AWS: a refresh on a group with no instances to replace has nothing to do and settles promptly — DescribeInstanceRefreshes reports Status 'Successful' with the Preferences it was started with (here BakeTime=172800). Recorded behavior: the same suite shows refreshes on populated groups reaching 'Successful' within ~25 s, so a terminal status is expected well inside the budget.
  Emulator: the check was killed by the 60 s budget ('Check timed out after 60.0s'). The oversized-BakeTime refusal that precedes it passed — StartInstanceRefresh with Preferences={BakeTime:172801} was refused as expected with ValidationError '1 validation error detected: Value '172801' at 'preferences.bakeTime' failed to satisfy constraint: Member must have value less than or equal to 172800' (fixed text is that constraint-violation template, variable parts the supplied value and the 172800 limit) — so the body got past it and the only unbounded poll left in run() is the wait for the accepted BakeTime=172800 refresh on the DesiredCapacity=0 group to reach one of Successful/Failed/Cancelled/RollbackSuccessful/RollbackFailed. That poll never completed: the refresh stays non-terminal.
  Why: a client that starts a refresh and waits for its terminal status (the documented way to sequence a deployment) hangs forever against a group that has no instances; BakeTime round-tripping on the finished record is also unobservable.
  Fix: the instance-refresh driver must drive a refresh with no instances to replace straight to Successful (and record its Preferences on that terminal record).
  Traces: autoscaling.start-instance-refresh-bake-time-above-two-days-rejected.

## Evidence
Cause 1 — check autoscaling.deep-autoscaling-1-asg-recon-refresh-without-max-healthy-no-surge:
  Expected: max live instances attributed to the group during the refresh <= DesiredCapacity (2) when MaxHealthyPercentage is omitted.
  Actual: AssertionError: 'with MaxHealthyPercentage omitted no surge is permitted, but EC2 held 3 live instances; (t, live, healthy, status) samples=[(0, 2, 2, 'Pending'), (5, 3, 3, 'InProgress'), (10, 2, 2, 'InProgress'), (15, 3, 3, 'InProgress'), (20, 2, 2, 'InProgress'), (25, 2, 2, 'Successful')]'.

Cause 2 — check autoscaling.rollback-of-a-refresh-cancelled-without-waiting-rejected:
  Expected: CompleteLifecycleAction(AutoScalingGroupName=<group>, LifecycleHookName='hold-launch', InstanceId=<member reported Pending:Wait>, LifecycleActionResult='CONTINUE') -> HTTP 200, empty body, instance released.
  Actual: botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CompleteLifecycleAction operation: No active Lifecycle Action found with instance ID i-01d02c5c135df19d1 — raised for an instance DescribeAutoScalingGroups had just reported in Pending:Wait. The message also lacks the ' and HookName hold-launch' clause AWS appends for InstanceId-addressed calls.

Cause 3 — check autoscaling.start-instance-refresh-bake-time-above-two-days-rejected:
  Expected: after the BakeTime=172801 refusal (which matched), StartInstanceRefresh(Preferences={BakeTime:172800}) on a group with MinSize=0/MaxSize=1/DesiredCapacity=0 reaches Status 'Successful' with Preferences.BakeTime 172800 within the check's 240 s budget.
  Actual: 'Check timed out after 60.0s' — the refresh never reported a terminal status, so the only remaining poll in the body never completed.

## Steps to Reproduce
Cause 1: create a VPC + subnet + launch template; CreateAutoScalingGroup(MinSize=0, MaxSize=4, DesiredCapacity=2, HealthCheckGracePeriod=0); wait for 2 HEALTHY InService members; StartInstanceRefresh(Preferences={MinHealthyPercentage:100, InstanceWarmup:0, SkipMatching:false}) with NO MaxHealthyPercentage; poll ec2:DescribeInstances filtered on tag:aws:autoscaling:groupName every 5 s until the refresh is terminal and count instances in state pending|running — the count reaches 3.

Cause 2: CreateAutoScalingGroup(MinSize=1, MaxSize=2, DesiredCapacity=1) on launch-template version 1; wait for one InService member; PutLifecycleHook(LifecycleTransition='autoscaling:EC2_INSTANCE_LAUNCHING', HeartbeatTimeout=1800, DefaultResult='CONTINUE'); StartInstanceRefresh with DesiredConfiguration pointing at version 2 and Preferences={MinHealthyPercentage:100, MaxHealthyPercentage:200, InstanceWarmup:0}; poll DescribeAutoScalingGroups until the new member shows LifecycleState 'Pending:Wait'; call CompleteLifecycleAction for that hook and InstanceId with LifecycleActionResult='CONTINUE' — it is refused with ValidationError instead of succeeding.

Cause 3: CreateAutoScalingGroup(MinSize=0, MaxSize=1, DesiredCapacity=0); StartInstanceRefresh(Preferences={BakeTime:172801}) (correctly refused); then StartInstanceRefresh(Preferences={BakeTime:172800}) and poll DescribeInstanceRefreshes for that InstanceRefreshId — the Status never becomes Successful (or any other terminal value).
