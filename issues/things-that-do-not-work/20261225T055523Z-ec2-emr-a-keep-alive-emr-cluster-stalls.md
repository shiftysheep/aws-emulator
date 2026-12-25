Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step
Issue-Key: ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step|_poll#9|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 2abc281c510b6a0f9b816fd787a4471a7ac39423

# ec2__emr: a keep-alive EMR cluster stalls in BOOTSTRAPPING and never reaches WAITING, so the cleared-keep-alive / ALL_STEPS_COMPLETED termination differential reaches no verdict

> _Note: this issue was identified against the code base at commit `2abc281c510b6a0f9b816fd787a4471a7ac39423`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunJobFlow

## Description
One net-new root cause, grounded in the single failing check under service heading `### ec2__emr` of suite simparity-behavioral-aws-v1. It is not marked ALREADY FILED and not marked OWNED by any open issue in this replay.

Cause 1 of 1: a cluster accepted by RunJobFlow with Instances.KeepJobFlowAliveWhenNoSteps=true stalls in BOOTSTRAPPING and never reaches WAITING, so the whole keep-alive/auto-terminate differential behind it is unobservable. Failing check: ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step.
AWS:      Smithy com.amazonaws.emr#RunJobFlow (required Name + Instances, output RunJobFlowOutput{JobFlowId, ClusterArn}, only InternalServerError modeled) accepts a well-formed launch unconditionally; com.amazonaws.emr#ClusterState enumerates STARTING, BOOTSTRAPPING, RUNNING, WAITING, TERMINATING, TERMINATED, TERMINATED_WITH_ERRORS and ClusterStatus.State is "the current state of the cluster" with a Timeline over its lifetime — a clock that advances. SetKeepJobFlowAliveWhenNoSteps (required JobFlowIds + KeepJobFlowAliveWhenNoSteps, empty output, only InternalServerError) and ClusterStateChangeReasonCode's ALL_STEPS_COMPLETED member carry the documented long-running-vs-transient contract (https://docs.aws.amazon.com/emr/latest/ManagementGuide/emr-plan-longrunning-transient.html): a kept-alive cluster settles WAITING with AutoTerminate false, returns to WAITING after each step completes, and once keep-alive is cleared AutoTerminate flips to true and the next step is its last — the cluster goes TERMINATED with StateChangeReason.Code "ALL_STEPS_COMPLETED" and its EC2 instance (tagged aws:elasticmapreduce:job-flow-id=<cluster id>) reaches State.Name "terminated" at EC2.
Emulator: DescribeCluster answers 200 and keeps reporting Cluster.Status.State "BOOTSTRAPPING": `AssertionError: cluster state WAITING not reached in 5s; last read 'BOOTSTRAPPING'`. The state never advances past provisioning, so AutoTerminate, the step round trip, SetKeepJobFlowAliveWhenNoSteps and the ALL_STEPS_COMPLETED termination — including the cross-service assertion that the cluster's single EC2 instance is running in the requested subnet and later terminated — are all unreached. No StateChangeReason and no terminal state is served either, so this is not a failed launch being reported; it is no progression at all.
Why:      a client that launches a long-running cluster and polls DescribeCluster for WAITING waits forever with nothing to branch on, and the central EMR lifecycle guarantee is unverifiable against this emulator: that clearing keep-alive converts a long-running cluster into a transient one whose next step terminates it with Code "ALL_STEPS_COMPLETED" and releases its EC2 capacity. Automation that drains a cluster this way cannot tell a cluster that will shut down from one that will leak nodes.
Fix:      the EMR cluster lifecycle state machine in the elasticmapreduce service crate (the state the RunJobFlow handler mints and DescribeCluster projects) must advance STARTING -> BOOTSTRAPPING -> WAITING inside a pollable window; downstream of it, the AutoTerminate projection of KeepJobFlowAliveWhenNoSteps, the SetKeepJobFlowAliveWhenNoSteps handler, the step-completion path that stamps StateChangeReason.Code "ALL_STEPS_COMPLETED" on auto-terminate, and the EC2 instance teardown that follows the cluster's termination.
Traces:   ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step.

Related but NOT covering it: 20261219T224535Z-ec2-emr-a-running-step-on-a-keep.md (a running step on a keep-alive cluster never reaching a terminal state) and 20261223T221445Z-ec2-emr-a-cloudformation-deployed-instance-fleet-emr.md (a CloudFormation-deployed instance-fleet cluster still STARTING at CREATE_COMPLETE) describe neighbouring stalls; neither carries this check's replay key and the replay report marks it neither ALREADY FILED nor OWNED. The same provisioning stall is filed separately for service heading `emr` against four other checks.

## Evidence
Failing check (verdict mismatch) under service heading `### ec2__emr`:

ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step
  Error: File "check_ec2__emr_keep_alive_cleared_cluster_terminates_after_next_step.py", line 221, in run
    _poll(status, lambda s: s == "WAITING", "cluster state WAITING", _within(ctx, 1200))
  File "...", line 49, in _poll
    raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
  AssertionError: cluster state WAITING not reached in 5s; last read 'BOOTSTRAPPING'

Scenario replayed: IAM service role trusting elasticmapreduce.amazonaws.com (inline policy granting the ec2:* actions EMR needs plus iam:PassRole on the node role) and an EC2 node role/instance profile; a VPC 10.74.0.0/16 with one subnet 10.74.8.0/24 and no internet route, S3 reached through a Gateway VPC endpoint; emr.run_job_flow(ReleaseLabel=<release>, Instances={Ec2SubnetId: <subnet>, KeepJobFlowAliveWhenNoSteps: true, TerminationProtected: false, InstanceGroups: [MASTER m5-class x1]}, VisibleToAllUsers=true).

Expected (AWS): Cluster.Status.State reaches "WAITING" without ever entering a terminal state; Cluster.AutoTerminate is false; ec2.describe_instances filtered on tag:aws:elasticmapreduce:job-flow-id=<cluster id> reports exactly one instance, State.Name "running", in the requested SubnetId; a command-runner.jar step added while kept alive ends "COMPLETED" and the cluster returns to "WAITING" with AutoTerminate still false; after set_keep_job_flow_alive_when_no_steps(KeepJobFlowAliveWhenNoSteps=false) describe_cluster reports AutoTerminate true; the next step ends "COMPLETED" and the cluster ends "TERMINATED" with Status.StateChangeReason.Code == "ALL_STEPS_COMPLETED" and AutoTerminate true; the same EC2 instance id then reports State.Name "terminated".

Actual (emulator): describe_cluster keeps answering State "BOOTSTRAPPING"; the WAITING poll never succeeds, so no assertion past it is evaluated. The cluster/instance ids, role and VPC/subnet values and the residual poll budget in the message are per-run values, not part of the requirement; the requirement is that the state advances to WAITING within a window a polling client reaches.

## Steps to Reproduce
Boot the emulator and replay ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step from suite simparity-behavioral-aws-v1. By hand:

1. iam.create_role an EMR service role trusting elasticmapreduce.amazonaws.com with an inline policy allowing the ec2 describe/create actions EMR uses plus iam:PassRole on the node role; iam.create_role + create_instance_profile + add_role_to_instance_profile an EC2 node role trusting ec2.amazonaws.com.
2. ec2.create_vpc(CidrBlock="10.74.0.0/16"); modify_vpc_attribute EnableDnsHostnames; create_subnet(CidrBlock="10.74.8.0/24"); create_vpc_endpoint(VpcEndpointType="Gateway", ServiceName="com.amazonaws.<region>.s3", RouteTableIds=[<vpc route tables>]).
3. emr.run_job_flow(Name=..., ReleaseLabel=<release>, ServiceRole=..., JobFlowRole=..., VisibleToAllUsers=true, Instances={"Ec2SubnetId": <subnet>, "KeepJobFlowAliveWhenNoSteps": true, "TerminationProtected": false, "InstanceGroups": [{"Name": "primary", "InstanceRole": "MASTER", "InstanceType": "m5.xlarge", "InstanceCount": 1}]}).
4. Poll emr.describe_cluster(ClusterId=<JobFlowId>)["Cluster"]["Status"]["State"]. AWS: it leaves BOOTSTRAPPING and settles "WAITING". Emulator: it stays "BOOTSTRAPPING" on every read — the divergence. Everything below is unreachable until it is fixed.
5. Assert Cluster.AutoTerminate is false; ec2.describe_instances(Filters=[{"Name": "tag:aws:elasticmapreduce:job-flow-id", "Values": [<cluster id>]}]) must report exactly one running instance in the requested subnet.
6. emr.add_job_flow_steps one command-runner.jar `bash -c "exit 0"` step; poll emr.describe_step to "COMPLETED"; describe_cluster must be back in "WAITING" with AutoTerminate false.
7. emr.set_keep_job_flow_alive_when_no_steps(JobFlowIds=[<cluster id>], KeepJobFlowAliveWhenNoSteps=false); describe_cluster must now report AutoTerminate true.
8. Add one more identical step. AWS: the step ends "COMPLETED", the cluster ends "TERMINATED" with Status.StateChangeReason.Code "ALL_STEPS_COMPLETED" and AutoTerminate true, and the same EC2 instance id reaches State.Name "terminated".
9. Re-replay the check to confirm the fix.
