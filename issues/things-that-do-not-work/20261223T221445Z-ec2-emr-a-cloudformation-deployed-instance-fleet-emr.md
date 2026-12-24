Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__emr.e2e-diagnose-emr-cluster-performance-issues-lifecycle
Issue-Key: ec2__emr.e2e-diagnose-emr-cluster-performance-issues-lifecycle|phase#5|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 8c35bbeff53dd633fdc39ff41e484f4c57706f7b

# ec2__emr: a CloudFormation-deployed instance-fleet EMR cluster is still STARTING when the stack reports CREATE_COMPLETE and never reaches WAITING, so the whole diagnose-emr-cluster-performance-issues scenario stops in its deploy phase

> _Note: this issue was identified against the code base at commit `8c35bbeff53dd633fdc39ff41e484f4c57706f7b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCluster

## Description
One net-new root cause found by replaying the behavioral suite's ec2__emr checks against the booted emulator.

Cause 1 of 1: a cluster created as an AWS::EMR::Cluster on instance fleets never advances out of STARTING, and CloudFormation reports the stack CREATE_COMPLETE while the cluster is still STARTING.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) DescribeCluster -> Cluster.Status (ClusterStatus) whose State is the enum ClusterState = STARTING | BOOTSTRAPPING | RUNNING | WAITING | TERMINATING | TERMINATED | TERMINATED_WITH_ERRORS; the member doc for ClusterStatus.State is "The current state of the cluster." The model does not state the transition timing, so: recorded behavior only — a cluster launched on MasterInstanceFleet/CoreInstanceFleet with Instances.KeepJobFlowAliveWhenNoSteps=true and no steps walks STARTING -> BOOTSTRAPPING -> WAITING and settles in WAITING, and the AWS::EMR::Cluster resource only reaches CREATE_COMPLETE (hence the stack only reaches CREATE_COMPLETE) once the cluster is up, so a client that reads DescribeCluster immediately after the stack completes sees a cluster in WAITING (State WAITING, InstanceCollectionType INSTANCE_FLEET, the template's ReleaseLabel, the stack's subnet).
Emulator: the stack reaches CREATE_COMPLETE and the very next DescribeCluster returns Status.State 'STARTING' — the tuple read back is ('STARTING', 'INSTANCE_FLEET', 'emr-5.36.1', the stack's subnet), i.e. everything but the state matches, and the state never advances within the check's budget. Two things are wrong at once and both belong to this cause: the cluster's state walk does not run to WAITING for a fleet-based cluster, and the CloudFormation EMR::Cluster resource signals completion without waiting for the cluster to be up. (The concrete subnet id and release label in the failure text are this run's/this template's values, not part of the requirement; the requirement is that the state is WAITING.)
Why: every client that treats stack CREATE_COMPLETE as "the cluster is usable" — CloudFormation-driven deploys, the emr cluster_running waiter, `aws emr wait cluster-running`, any orchestrator polling DescribeCluster — either blocks forever or proceeds against a cluster that is never ready. The entire read-only diagnose scenario (ListSteps, DescribeCluster spark-defaults, ListInstanceFleets, ec2 DescribeInstanceTypes), the cleanup phase that revokes the ingress rules EMR adds to the managed security groups, and the destroy phase are never exercised, so nothing downstream of "cluster is up" can be graded.
Fix: the EMR crate's cluster lifecycle/state component (the state progression driving ClusterStatus.State for instance-fleet clusters, which must reach RUNNING/WAITING once the fleets are provisioned), and the CloudFormation resource provider for AWS::EMR::Cluster, which must not report the resource CREATE_COMPLETE before the cluster leaves STARTING/BOOTSTRAPPING. Two open issues describe the same family but carry no replay key for this check, so they do not cover it: 20261216T200805Z-ec2-emr-4-causes-a-launched-cluster-never.md (cause 1, a RunJobFlow cluster stuck at BOOTSTRAPPING) and 20261220T024826Z-emr-4-causes-the-cluster-provisioning-walk-is.md (the provisioning walk is not observable). If one change fixes them together, close them together.
Traces: ec2__emr.e2e-diagnose-emr-cluster-performance-issues-lifecycle.

## Evidence
Behavioral suite replay against the booted emulator (306/329 passed, bootstrap_signal false; ec2__emr 5/10, 5 failed). This check is the only ec2__emr failure not marked ALREADY FILED or OWNED.

ec2__emr.e2e-diagnose-emr-cluster-performance-issues-lifecycle [mismatch]:
  AssertionError: [phase 1/4 deploy] the deployed cluster should be WAITING on instance fleets, emr-5.36.1, in the stack's subnet 'subnet-000000000000000aa'; got ('STARTING', 'INSTANCE_FLEET', 'emr-5.36.1', 'subnet-000000000000000aa')

Expected (recorded AWS): Cluster.Status.State == 'WAITING' on the first DescribeCluster after the stack reports CREATE_COMPLETE.
Actual (emulator): Cluster.Status.State == 'STARTING'; InstanceCollectionType, ReleaseLabel and Ec2SubnetId all match, only the state diverges, and it does not advance. The stack itself had already been polled to CREATE_COMPLETE and its Outputs (ClusterId, VpcId, SubnetId, PrimarySgId, CoreSgId) were well-formed, so the divergence is the cluster state/completion timing, not the template or the outputs.
Phases 2-4 (solve, cleanup, destroy) were never reached.

## Steps to Reproduce
Boot the emulator and replay ec2__emr.e2e-diagnose-emr-cluster-performance-issues-lifecycle:
1. CreateStack with the check's emr-spark-misconfigured template (a public-subnet VPC, two EMR-managed security groups with the cross all-traffic ingress rules, the EMR service and EC2 roles plus an instance profile, and an AWS::EMR::Cluster on MasterInstanceFleet/CoreInstanceFleet of m5.2xlarge with ReleaseLabel emr-5.36.1, KeepJobFlowAliveWhenNoSteps=true and the oversized spark-defaults configuration), Capabilities=[CAPABILITY_IAM].
2. Poll DescribeStacks until a terminal status; assert CREATE_COMPLETE and that the Outputs ClusterId/VpcId/SubnetId/PrimarySgId/CoreSgId are present and well-formed.
3. Call DescribeCluster(ClusterId=<Outputs.ClusterId>) and assert (Status.State, InstanceCollectionType, ReleaseLabel, Ec2InstanceAttributes.Ec2SubnetId) == ('WAITING', 'INSTANCE_FLEET', 'emr-5.36.1', <Outputs.SubnetId>). The emulator returns 'STARTING' for the state and never advances.
4. The check's remaining phases must then run: the read-only solve (ListSteps, DescribeCluster spark-defaults, ListInstanceFleets, ec2 DescribeInstanceTypes), the cleanup that revokes the ingress rules EMR added to the managed groups, and the destroy that deletes the stack and leaves the cluster TERMINATED.
