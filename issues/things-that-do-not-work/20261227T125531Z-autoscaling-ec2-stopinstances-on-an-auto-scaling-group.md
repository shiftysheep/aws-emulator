Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2.stopped-standby-instance-keeps-standby-and-returns-to-service-after-start
Issue-Key: autoscaling__ec2.stopped-standby-instance-keeps-standby-and-returns-to-service-after-start|_until#18|AssertionError|raise AssertionError(f"timed out waiting for {what}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2
Issue-Commit: 197bd17188aa05c32f66cde91859fb986581c53f

# autoscaling__ec2: StopInstances on an Auto Scaling group member in Standby never reaches 'stopped' in DescribeInstances

> _Note: this issue was identified against the code base at commit `197bd17188aa05c32f66cde91859fb986581c53f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopInstances

## Description
Cause 1 of 1: an Auto Scaling group member that has been put into Standby and then stopped through EC2 never settles in the stopped state, so the whole stop/start-around-Standby flow stalls.

AWS: StopInstances on a running instance that is an Auto Scaling group member in LifecycleState Standby is accepted and the instance transitions stopping -> stopped. DescribeInstances then reports State.Name == "stopped" and a StateReason of code "Client.UserInitiatedShutdown" with message "Client.UserInitiatedShutdown: User initiated shutdown" (fixed text for this stop class; nothing in it is taken from the request). Auto Scaling keeps the member at LifecycleState "Standby" with HealthStatus "HEALTHY", keeps DesiredCapacity at the decremented value, and does not replace it; a later StartInstances plus ExitStandby returns the SAME instance id to InService. Smithy (com.amazonaws.ec2#AmazonEC2): StopInstances input StopInstancesRequest (InstanceIds required, Hibernate/Force/SkipOsShutdown/DryRun optional), output StopInstancesResult.StoppingInstances (InstanceStateChangeList, ec2QueryName InstancesSet); the model declares NO errors for the operation (EC2's ec2Query error set is unmodelled), so the state machine and the StateReason wording are recorded/documented behaviour, not modelled.

Emulator: StopInstances itself answers for the requested id and reports a CurrentState of "stopping" or "stopped" (those assertions pass), but DescribeInstances never advances the instance to State.Name == "stopped": the check polls until its budget runs out and fails with "AssertionError: timed out waiting for EC2 to report the member stopped". Because the state never settles, none of the facts behind it are reachable either - the Client.UserInitiatedShutdown StateReason, the member staying Standby/HEALTHY at DesiredCapacity 0, and the same-instance return to InService after StartInstances + ExitStandby are all unverified.

Why: a client that stops a Standby member to patch or re-image it waits forever for the instance to be stopped. Every operational runbook built on 'EnterStandby -> StopInstances -> work -> StartInstances -> ExitStandby' hangs at step two against this emulator, and a client that keys off State.Name to decide when work may begin never proceeds.

Fix: the EC2 instance state machine behind StopInstances - the stopping -> stopped transition (and the StateReason it must carry) for an instance that is an Auto Scaling group member in Standby - in the StopInstances handler and the instance state it writes, so DescribeInstances reports the terminal stopped state.

Traces: autoscaling__ec2.stopped-standby-instance-keeps-standby-and-returns-to-service-after-start.

## Evidence
Check autoscaling__ec2.stopped-standby-instance-keeps-standby-and-returns-to-service-after-start, verdict [mismatch].

Expected: after EnterStandby(ShouldDecrementDesiredCapacity=true) and StopInstances on the member, DescribeInstances reports State.Name "stopped" with StateReason ('Client.UserInitiatedShutdown', 'Client.UserInitiatedShutdown: User initiated shutdown'); DescribeAutoScalingInstances reports (<instance id>, <group name>, 'Standby', 'HEALTHY'); the group's DesiredCapacity is 0 and its only member is that instance; StartInstances + ExitStandby return the SAME instance to ('InService', 'Healthy') with DesiredCapacity restored to 1.

Actual: StopInstances answers for the instance with CurrentState in (stopping, stopped), but DescribeInstances never reports it stopped -
  AssertionError: timed out waiting for EC2 to report the member stopped
(raised from the poll at check line 183). Instance ids, group names and the run's clock are per-run values; the divergence is that the stopped state is never reached at all.

## Steps to Reproduce
1. CreateAutoScalingGroup (MinSize 0, MaxSize 1, DesiredCapacity 1, HealthCheckGracePeriod 0) over a launch template and one subnet; wait for one InService member and for DescribeInstances to report it running.
2. EnterStandby(InstanceIds=[<member>], ShouldDecrementDesiredCapacity=True) and wait for LifecycleState 'Standby'.
3. StopInstances(InstanceIds=[<member>]) - it is accepted and reports CurrentState stopping/stopped.
4. Poll DescribeInstances for that instance: the emulator never reports State.Name 'stopped'. Expected: it reaches stopped with StateReason Client.UserInitiatedShutdown while Auto Scaling still holds it Standby/HEALTHY.
5. Re-replay autoscaling__ec2.stopped-standby-instance-keeps-standby-and-returns-to-service-after-start to confirm the fix.
