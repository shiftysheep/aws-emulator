Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__emr.keep-alive-turned-off-after-launch-ends-cluster-after-running-step
Issue-Key: ec2__emr.keep-alive-turned-off-after-launch-ends-cluster-after-running-step|_wait#18|AssertionError|raise AssertionError(f"{what}: not reached in {cap_s:.0f}s, last read {value!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.emr#ElasticMapReduce
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# ec2__emr: a running step on a keep-alive cluster never reaches a terminal state, so the SetKeepJobFlowAliveWhenNoSteps termination (ALL_STEPS_COMPLETED) and the node's EC2 termination are never observed

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStep

## Description
Cause 1 of 1: an EMR step that is RUNNING never settles into a terminal step state in the emulator, so the cluster never auto-terminates after keep-alive is turned off.
AWS: recorded behavior only (the EMR model does not state step timing). A keep-alive cluster (RunJobFlow with KeepJobFlowAliveWhenNoSteps=true, DescribeCluster AutoTerminate=false) waits in WAITING after a finished step; once SetKeepJobFlowAliveWhenNoSteps([cluster], false) flips AutoTerminate to true, the step that is still RUNNING runs to DescribeStep Status.State "COMPLETED", then DescribeCluster reaches State "TERMINATED" with StateChangeReason.Code "ALL_STEPS_COMPLETED", and the primary node reads State.Name "terminated" in EC2.
Emulator: the step added as `command-runner.jar bash -c "sleep 90"` is still read as 'RUNNING' when the check's remaining budget expires — "step s-0000000000002 ends: not reached in 32s, last read 'RUNNING'". The check caps that wait at 600 s but is left with only 32 s because the emulator consumed the rest of the check's budget in the earlier phases (cluster launch to WAITING and the first step), so neither the terminal step state, nor the TERMINATED/ALL_STEPS_COMPLETED cluster state, nor the node's EC2 termination is ever produced. Hypothesis: steps are not driven to a terminal state on a time base comparable to the recording, and the earlier cluster/step phases are far slower than AWS was when the check was recorded.
Why: a client that polls DescribeStep until a terminal state, or DescribeCluster for ALL_STEPS_COMPLETED after turning keep-alive off, waits forever; the transient-cluster lifecycle (the documented reason for SetKeepJobFlowAliveWhenNoSteps) cannot be reproduced, and the EC2 node is never released.
Fix: the emr step/cluster state machine (AddJobFlowSteps -> step execution -> DescribeStep terminal state, and the auto-terminate transition that must follow the last step when AutoTerminate is true), plus the latency of the cluster-launch and step phases that leaves the check no budget.
Traces: ec2__emr.keep-alive-turned-off-after-launch-ends-cluster-after-running-step.

## Evidence
Check ec2__emr.keep-alive-turned-off-after-launch-ends-cluster-after-running-step
  expected: DescribeStep(second step).Status.State == 'COMPLETED', then DescribeCluster -> (State, StateChangeReason.Code) == ('TERMINATED', 'ALL_STEPS_COMPLETED'), then DescribeInstances(node).State.Name == 'terminated'
  actual:   AssertionError: step s-0000000000002 ends: not reached in 32s, last read 'RUNNING'
  (the wait is capped at min(600 s, remaining run budget); only 32 s of budget were left after the emulator's launch/WAITING/first-step phases, and the step was still RUNNING)

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite).
2. By hand: RunJobFlow for an emr-7.0.0 instance-group cluster (one MASTER m5.xlarge in a private subnet) with KeepJobFlowAliveWhenNoSteps=true; wait for DescribeCluster State=WAITING and AutoTerminate=false.
3. AddJobFlowSteps a quick step (command-runner.jar, bash -c true) and confirm DescribeStep reaches COMPLETED and the cluster returns to WAITING.
4. AddJobFlowSteps a long step (command-runner.jar, bash -c "sleep 90"), wait until DescribeStep leaves PENDING, then call SetKeepJobFlowAliveWhenNoSteps(JobFlowIds=[cluster], KeepJobFlowAliveWhenNoSteps=false) and confirm DescribeCluster AutoTerminate becomes true.
5. Poll DescribeStep for the long step: on AWS it ends COMPLETED and the cluster then reaches TERMINATED/ALL_STEPS_COMPLETED with the node terminated in EC2. On the emulator the step stays RUNNING and nothing terminates.
