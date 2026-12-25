Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step ec2__emr.keep-alive-turned-off-after-launch-ends-cluster-after-running-step ec2__emr.multi-primary-placement-config-without-strategy-defaults-to-spread ec2__emr.multi-primary-placement-strategy-none-launches-primaries-ungrouped ec2__emr.two-subnets-for-instance-groups-rejected
Issue-Key: ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step|_poll#9|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: ec2__emr.keep-alive-turned-off-after-launch-ends-cluster-after-running-step|_wait#18|Timeout|time.sleep(pause)
Issue-Key: ec2__emr.multi-primary-placement-config-without-strategy-defaults-to-spread|run#8|AssertionError|assert cluster.get("PlacementGroups") == [
Issue-Key: ec2__emr.multi-primary-placement-strategy-none-launches-primaries-ungrouped|run#15|AssertionError|assert none_names == {""}, f"no primary of the NONE cluster should be in a placement group, got {none_names!r}"
Issue-Key: ec2__emr.two-subnets-for-instance-groups-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.emr#ElasticMapReduce
Issue-Commit: cb1af06f728102bbfed03ae0d38c7c7d491922d5

# ec2__emr: 4 causes — a launched cluster never reaches WAITING, DescribeCluster drops the defaulted SPREAD placement strategy, a NONE strategy still places primaries in an EMR placement group, and two Ec2SubnetIds with InstanceGroups is accepted

> _Note: this issue was identified against the code base at commit `cb1af06f728102bbfed03ae0d38c7c7d491922d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunJobFlow

## Description
This issue bundles 4 net-new root causes found by replaying the behavioral suite's ec2__emr checks against the booted emulator. They are independent and each must be closed before the issue is submitted.

Cause 1 of 4: a RunJobFlow cluster never reaches WAITING, so no keep-alive lifecycle behaviour can be observed.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) RunJobFlow(Instances: JobFlowInstancesConfig required) -> JobFlowId; ClusterStatus.State is the enum ClusterState. Recorded behavior: a cluster launched with Instances.KeepJobFlowAliveWhenNoSteps=true walks STARTING -> BOOTSTRAPPING -> WAITING and a client that polls DescribeCluster sees WAITING, after which SetKeepJobFlowAliveWhenNoSteps(false) plus a step makes the cluster self-terminate with ALL_STEPS_COMPLETED.
Emulator: the cluster stops at BOOTSTRAPPING and never advances. DescribeCluster's last read for the first check is 'BOOTSTRAPPING'; the second check is killed at its whole wall budget with the cluster still not usable. Nothing downstream of "cluster is up" is ever exercised.
Why: every client that waits on the documented WAITING/RUNNING state (the emr cluster_running waiter, the CLI's --wait, any polling orchestrator) blocks forever against the emulator, and the keep-alive-cleared self-termination contract is unobservable.
Fix: the cluster-state progression in the EMR crate's cluster lifecycle/state component — BOOTSTRAPPING must advance to RUNNING/WAITING once the instance groups or fleets are provisioned. Open issue 20261216T041045Z-emr-a-runjobflow-cluster-never-leaves-starting-so--r2.md describes the same family under the `emr` service token but carries no replay key for these two ec2__emr checks, so it does not cover them; if one change fixes both, close both.
Traces: ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step, ec2__emr.keep-alive-turned-off-after-launch-ends-cluster-after-running-step.

Cause 2 of 4: DescribeCluster reports a PlacementGroups entry with no PlacementStrategy when the request let it default.
AWS: Smithy: RunJobFlow.PlacementGroupConfigs -> PlacementGroupConfigList of PlacementGroupConfig{InstanceRole required (InstanceRoleType), PlacementStrategy (PlacementGroupStrategy: SPREAD|PARTITION|CLUSTER|NONE)}; the member doc states "Starting with Amazon EMR release 5.23.0, the only supported placement strategy is SPREAD for the MASTER instance role". Recorded behavior: a multi-primary cluster created with PlacementGroupConfigs=[{InstanceRole: MASTER}] and no PlacementStrategy is read back by DescribeCluster as Cluster.PlacementGroups=[{InstanceRole: 'MASTER', PlacementStrategy: 'SPREAD'}] — the service materialises the default and echoes it.
Emulator: DescribeCluster returns PlacementGroups=[{'InstanceRole': 'MASTER'}]; the PlacementStrategy member is absent.
Why: a client cannot discover which strategy its cluster actually got; configuration-drift and audit tooling that reads PlacementGroups[].PlacementStrategy sees a missing key where AWS always supplies one.
Fix: RunJobFlow's cluster-state construction and DescribeCluster's Cluster serializer in the EMR crate — default PlacementGroupConfig.PlacementStrategy to SPREAD for MASTER at create time and serialize it on every read.
Traces: ec2__emr.multi-primary-placement-config-without-strategy-defaults-to-spread.

Cause 3 of 4: PlacementStrategy NONE still puts the primary nodes into an EMR-managed EC2 placement group.
AWS: Smithy: PlacementGroupStrategy includes the value NONE. Recorded behavior: a multi-primary cluster created with PlacementGroupConfigs=[{InstanceRole: MASTER, PlacementStrategy: NONE}] launches its primaries ungrouped — EC2 DescribeInstances reports every primary with an empty Placement.GroupName.
Emulator: each primary of the NONE cluster is reported in the placement group named EMR_<cluster-id>_MASTER — i.e. the name template EMR_<JobFlowId>_<InstanceRole> is applied regardless of the requested strategy (the concrete id in the failure text is this run's cluster id and is not part of the requirement).
Why: NONE exists precisely to opt out of placement; a client that asked for no grouping gets instances subject to a spread group's capacity and placement constraints, and any check of Placement.GroupName == '' fails.
Fix: the placement-group handling of RunJobFlow in the EMR crate (the component that creates the EC2 placement group and attaches primaries) — treat NONE as "create and join no group".
Traces: ec2__emr.multi-primary-placement-strategy-none-launches-primaries-ungrouped.

Cause 4 of 4: RunJobFlow accepts two Ec2SubnetIds together with InstanceGroups instead of refusing the request.
AWS: Smithy: JobFlowInstancesConfig carries both Ec2SubnetId (single) and Ec2SubnetIds (list); the list is only honoured for instance fleets. Recorded behavior: the same two subnets are accepted for an InstanceFleets cluster (which then reports one chosen Ec2SubnetId plus RequestedEc2SubnetIds), but a request that names Ec2SubnetIds together with InstanceGroups is refused with HTTP 400, error code ValidationException and the message "Only one subnet may be specified for clusters configured with instance groups or instance count, master and slave instance type. Revise the configuration and resubmit." — that whole sentence is fixed text, with no variable parts, and no cluster is created.
Emulator: the request is accepted with HTTP 200 and a JobFlowId is returned, so a uniform-instance-group cluster AWS never creates exists in the emulator.
Why: a client validating its launch templates gets a false pass and only discovers the invalid configuration in real AWS; worse, the emulator leaves a cluster behind that the recorded flow never creates.
Fix: RunJobFlow's input validation in the EMR crate — reject Ec2SubnetIds with more than one entry (or any Ec2SubnetIds) when the request configures InstanceGroups / MasterInstanceType+SlaveInstanceType, before any state is written.
Traces: ec2__emr.two-subnets-for-instance-groups-rejected.

## Evidence
Behavioral suite replay against the booted emulator (293/329 passed, bootstrap_signal false; ec2__emr 5/10, 5 failed). None of these five checks is marked ALREADY FILED or OWNED.

1. ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step [mismatch]: AssertionError: cluster state WAITING not reached in 5s; last read 'BOOTSTRAPPING'.
2. ec2__emr.keep-alive-turned-off-after-launch-ends-cluster-after-running-step [mismatch]: Check timed out after 60.0s with the cluster never usable.
3. ec2__emr.multi-primary-placement-config-without-strategy-defaults-to-spread [mismatch]: AssertionError: DescribeCluster should report the defaulted SPREAD strategy, got [{'InstanceRole': 'MASTER'}].
4. ec2__emr.multi-primary-placement-strategy-none-launches-primaries-ungrouped [mismatch]: AssertionError: no primary of the NONE cluster should be in a placement group, got {'EMR_j-0000000000001_MASTER'}.
5. ec2__emr.two-subnets-for-instance-groups-rejected [mismatch]: AssertionError: expected the request to be refused, but it succeeded: 'j-0000000000002' — the check asserts code ValidationException and the message "Only one subnet may be specified for clusters configured with instance groups or instance count, master and slave instance type. Revise the configuration and resubmit."

## Steps to Reproduce
Boot the emulator and replay these behavioral checks; all five must pass before this issue is closed:
1. ec2__emr.keep-alive-cleared-cluster-terminates-after-next-step — RunJobFlow with KeepJobFlowAliveWhenNoSteps=true; poll DescribeCluster and assert the cluster reaches WAITING, then that clearing keep-alive makes it terminate after the next step.
2. ec2__emr.keep-alive-turned-off-after-launch-ends-cluster-after-running-step — same bring-up, then SetKeepJobFlowAliveWhenNoSteps(false) with a running step; assert the cluster ends.
3. ec2__emr.multi-primary-placement-config-without-strategy-defaults-to-spread — RunJobFlow with PlacementGroupConfigs=[{InstanceRole: MASTER}]; assert DescribeCluster reports PlacementGroups=[{InstanceRole: MASTER, PlacementStrategy: SPREAD}].
4. ec2__emr.multi-primary-placement-strategy-none-launches-primaries-ungrouped — RunJobFlow with PlacementStrategy NONE; assert every primary's EC2 Placement.GroupName is empty.
5. ec2__emr.two-subnets-for-instance-groups-rejected — RunJobFlow with two Ec2SubnetIds and InstanceGroups; assert HTTP 400 / ValidationException with the one-subnet sentence and that no cluster was created.
