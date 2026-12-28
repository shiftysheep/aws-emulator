Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__lambda.launch-hook-completed-by-its-lambda-target-puts-the-instance-in-service autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service autoscaling__lambda.complete-lifecycle-action-on-a-retained-instance-rejected-until-terminate-restarts-the-hook
Issue-Key: autoscaling__lambda.launch-hook-completed-by-its-lambda-target-puts-the-instance-in-service|run#42|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service|run#43|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: autoscaling__lambda.complete-lifecycle-action-on-a-retained-instance-rejected-until-terminate-restarts-the-hook|_wait_states#45|AssertionError|assert time.monotonic() < deadline, f"{what} within {budget_s}s; states {states!r}"
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# autoscaling__lambda: 3 net-new causes — a lifecycle hook with a Lambda target never completes, never times out to its DefaultResult, and never retains an abandoned termination

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLifecycleHook

## Description
Three independent root causes in the lifecycle-hook/Lambda-target path, grounded in failing checks of the `autoscaling__lambda` suite. Each leaves an instance stranded in a *:Wait state for the full 600 s budget. Numbered; a fixer must close all three before submitting.

The resolved issue 20261127T094414Z-autoscaling-lambda-2-net-new-causes-a-lambda.md covers an earlier Lambda-target invocation gap and does NOT cover these; these are observed on the current build.

Cause 1 of 3 — a launch hook's Lambda target never drives the instance to InService.
AWS: a group carrying an `autoscaling:EC2_INSTANCE_LAUNCHING` hook whose NotificationTargetARN is a Lambda function holds the launching instance in Pending:Wait and invokes the function with the lifecycle event (AutoScalingGroupName, LifecycleHookName, LifecycleActionToken, EC2InstanceId). When the function calls CompleteLifecycleAction with CONTINUE, the instance moves to InService, its launch scaling activity ends Successful, EC2 reports it running, and the spent token is afterwards refused with ValidationError `No active Lifecycle Action found with token <token>`.
Emulator: the instance stays in Pending:Wait indefinitely — within 600 s nothing reaches InService — so the CONTINUE never happens (the target is not invoked, or the invocation's CompleteLifecycleAction does not take effect).
Why: the hook-gated launch handshake, the normal way customers gate instances into service, never completes; a group with such a hook never delivers capacity.
Fix: the lifecycle-hook notification path (delivery of the launching event to a Lambda NotificationTargetARN) and the Pending:Wait → InService transition that CompleteLifecycleAction must drive.
Traces: autoscaling__lambda.launch-hook-completed-by-its-lambda-target-puts-the-instance-in-service.

Cause 2 of 3 — a launch hook never times out to its DefaultResult.
AWS: a launching hook with HeartbeatTimeout 30 and DefaultResult CONTINUE whose target never completes the action holds the instance in Pending:Wait only until the heartbeat expires; the hook then applies CONTINUE itself, the instance goes InService, and the notified token is no longer active.
Emulator: the instance is still Pending:Wait after 600 s — the heartbeat timeout never fires and the DefaultResult is never applied.
Why: every hook becomes an indefinite hold, so a client whose target is down or slow never recovers, where AWS self-heals at the heartbeat.
Fix: the lifecycle-action timeout/heartbeat expiry in the lifecycle-hook engine (apply DefaultResult when HeartbeatTimeout elapses).
Traces: autoscaling__lambda.launch-hook-timed-out-with-default-continue-puts-the-instance-in-service.

Cause 3 of 3 — a terminating hook with InstanceLifecyclePolicy retain-on-abandon never reaches Terminating:Retained.
AWS: with `InstanceLifecyclePolicy={RetentionTriggers:{TerminateHookAbandon: retain}}` and a terminating hook whose Lambda target answers ABANDON, a scaled-in instance leaves Terminating:Wait for Terminating:Retained and stays there (EC2 still reports it running, DesiredCapacity 0). CompleteLifecycleAction against the retained instance is then refused with ValidationError `No active Lifecycle Action found with instance ID <instance id>`, and only TerminateInstanceInAutoScalingGroup starts a new action whose CONTINUE removes it.
Emulator: the scaled-in instance is neither retained nor removed within 600 s — it sits in Terminating:Wait, so the retention outcome never occurs.
Why: instance retention on abandon is unobservable and a scale-in never finishes; the group is permanently stuck mid-termination.
Fix: the terminating-hook path in the lifecycle-hook engine — the ABANDON result must be applied and, with the retention trigger set, move the instance to Terminating:Retained rather than leaving the action open.
Traces: autoscaling__lambda.complete-lifecycle-action-on-a-retained-instance-rejected-until-terminate-restarts-the-hook.

## Evidence
Cause 1: 'AssertionError: no instance reached InService within 600s; states {'i-038336b8be477ba4e': 'Pending:Wait'}' — expected the instance InService after the Lambda target's CompleteLifecycleAction(CONTINUE), and the spent token afterwards refused with ('ValidationError', 'No active Lifecycle Action found with token <token>').
Cause 2: 'AssertionError: no instance reached InService within 600s; states {'i-02197a4f9c9e6f922': 'Pending:Wait'}' with HeartbeatTimeout=30 and DefaultResult=CONTINUE — expected InService shortly after the 30 s heartbeat expired.
Cause 3: 'AssertionError: the scaled-in instance was neither retained nor removed within 600s; states {'i-03ed1262be5fb771f': 'Terminating:Wait'}' — expected {instance: 'Terminating:Retained'}, then CompleteLifecycleAction on it refused with ('ValidationError', 'No active Lifecycle Action found with instance ID <instance id>').

## Steps to Reproduce
1. Boot the emulator from this checkout; use the autoscaling, lambda, iam, ec2, ssm and logs clients.
2. Cause 1: create a Lambda function that calls CompleteLifecycleAction(CONTINUE) from the event it receives, grant the Auto Scaling service-linked role lambda:InvokeFunction, PutLifecycleHook for autoscaling:EC2_INSTANCE_LAUNCHING with that function as NotificationTargetARN (HeartbeatTimeout 3600, DefaultResult ABANDON), then SetDesiredCapacity 1 and poll DescribeAutoScalingGroups for InService.
3. Cause 2: same shape but with HeartbeatTimeout 30, DefaultResult CONTINUE and a function that only logs the event; poll for InService after the heartbeat expires.
4. Cause 3: create a group with InstanceLifecyclePolicy RetentionTriggers.TerminateHookAbandon='retain', add an autoscaling:EC2_INSTANCE_TERMINATING hook whose Lambda target answers ABANDON, SetDesiredCapacity 0, then poll for Terminating:Retained and call CompleteLifecycleAction on the retained instance.

## Resolution

Causes 1 and 3 are FIXED: a running Lambda handler can now reach Amazon EC2 Auto Scaling through
the SDK its runtime supplies, so the function a hook names completes the action it was handed —
the launch carries on into service, and the termination it abandons is retained under the group's
retention trigger. Both of those recorded checks pass again.

Cause 2 is NOT reproducible on this code base and is therefore not claimed fixed. The rule it
states — a hook whose heartbeat runs out applies its own DefaultResult, with no caller at all — is
implemented and is now pinned by a test of the owning crate
(`tests/all/a_hook_times_out_to_its_default_result.rs`), which drives the shortest heartbeat the
range publishes on the service's own clock and asserts both default results. The recorded check was
re-run against a hook with a function target that only logs, against one with no target, with
Amazon EC2 mounted and the launch template created over its wire, for a group placed by zone and by
subnet, for a hook carried by the group's own specification list, for a hook that caught an
in-flight launch, for the replacement a termination makes, and on the whole assembled emulator:
every one reached InService about thirty seconds after the hold, so what that check still diverges
on could not be located in this emulator's code.
