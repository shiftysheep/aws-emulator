Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.topic-reassignment-refused-on-single-broker-type-cluster
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|DescribeClusterV2|NotFoundException
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 15f8ed6b14eb51ddac8be34e75b10203cda2a31d

# REOPENS 20261222T192310Z: DeleteCluster still removes the cluster inside the call — the DescribeClusterV2 read right after it answers 404 NotFoundException instead of State DELETING

> _Note: this issue was identified against the code base at commit `15f8ed6b14eb51ddac8be34e75b10203cda2a31d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCluster

## Description
REOPENS 20261222T192310Z-kafka-msk-2-causes-deletecluster-removes-the-cluster-inside.md: its fix left the call refused.

One root cause, grounded in failing check kafka.topic-reassignment-refused-on-single-broker-type-cluster, which the suite report marked neither ALREADY FILED nor OWNED by an open issue.

AWS: Smithy com.amazonaws.kafka#Kafka — DeleteCluster DELETE /v1/clusters/{ClusterArn} (code 200, optional CurrentVersion @httpQuery currentVersion) returns clusterArn and state, where state is typed by the ClusterState enum [ACTIVE, CREATING, DELETING, FAILED, HEALING, MAINTENANCE, REBOOTING_BROKER, UPDATING]. Deletion is asynchronous: the accepted call answers State 'DELETING' and the cluster remains readable in that state — DescribeClusterV2 GET /api/v2/clusters/{ClusterArn} (200, errors BadRequestException 400, ForbiddenException 403, NotFoundException 404, UnauthorizedException 401, InternalServerErrorException 500) keeps answering 200 with ClusterInfo.State 'DELETING' until the brokers and their ENIs are actually torn down, and only then starts answering HTTP 404 NotFoundException. The DELETING window is the only way a client can observe a teardown it requested.

Emulator: the check creates a provisioned cluster, drives the whole topic-reassignment refusal surface against it successfully, then calls DeleteCluster(ClusterArn) and reads the cluster back — and the read raises, unhandled: 'botocore.errorfactory.NotFoundException: An error occurred (NotFoundException) when calling the DescribeClusterV2 operation: The requested resource doesn\u2019t exist.' The cluster is purged inside the DeleteCluster call, so the post-delete read is refused 404 where AWS answers 200 with State 'DELETING'. (The check's only other unguarded DescribeClusterV2 calls are in its ACTIVE waiter, which cannot be the site here: this emulator reports a freshly created cluster ACTIVE on the first read — see the companion issue on the CREATING window — so the waiter returns immediately and the error surfaces on the read that follows DeleteCluster.)

Why: a client that deletes an MSK cluster and polls it to confirm the teardown gets a hard 404 on its very first poll, which is indistinguishable from "the ARN was wrong" or "someone else already deleted it"; teardown code written against AWS (wait for DELETING, then wait for the 404) either errors out immediately or, if it treats the 404 as fatal, reports a failed deletion for a deletion that succeeded. CloudFormation/CDK stack deletes and any cleanup that reconciles deleted clusters diverge for the same reason.

Fix: the DeleteCluster handler and the cluster state machine in the kafka service's state layer — mark the cluster DELETING, return clusterArn + state 'DELETING' from the call, keep DescribeCluster/DescribeClusterV2 answering 200 with State 'DELETING' for a settling interval, and only then remove it so subsequent reads answer HTTP 404 NotFoundException 'The requested resource doesn\u2019t exist.' (fixed text, U+2019 apostrophe, naming nothing).

Traces: kafka.topic-reassignment-refused-on-single-broker-type-cluster.

## Evidence
Suite: simparity-behavioral-aws-v1, 250/298 passed (83.9%); service heading '### kafka'.

Expected: DeleteCluster(ClusterArn) -> HTTP 200 {clusterArn, state: 'DELETING'}, and the DescribeClusterV2(ClusterArn) issued immediately afterwards -> HTTP 200 with ClusterInfo.State 'DELETING'.
Actual: kafka.topic-reassignment-refused-on-single-broker-type-cluster errors with
  botocore.errorfactory.NotFoundException: An error occurred (NotFoundException) when calling the DescribeClusterV2 operation: The requested resource doesn\u2019t exist.
raised from the read that follows DeleteCluster — i.e. HTTP 404 where a 200 carrying State 'DELETING' is due. Everything the check asserts before that point passed: the absent-cluster refusals for StartTopicReassignment/StopTopicReassignment, the created cluster's instance type, the empty ListTopicReassignments, the not-mixed-mode BadRequestException and the unknown-operation NotFoundException.

Model grounding (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): DeleteCluster DELETE /v1/clusters/{ClusterArn} code 200, output clusterArn + state -> ClusterState; ClusterState enum [ACTIVE, CREATING, DELETING, FAILED, HEALING, MAINTENANCE, REBOOTING_BROKER, UPDATING]; DescribeClusterV2 GET /api/v2/clusters/{ClusterArn} code 200 with NotFoundException httpError 404.

Prior resolved issue on exactly this behavior: 20261222T192310Z-kafka-msk-2-causes-deletecluster-removes-the-cluster-inside.md ('DeleteCluster removes the cluster inside the call (no DELETING window; DescribeClusterV2 answers 404)').

## Steps to Reproduce
Replay the behavioral suite against the emulator and re-run kafka.topic-reassignment-refused-on-single-broker-type-cluster.

Manually: CreateClusterV2(ClusterName=<name>, Provisioned={KafkaVersion '3.9.x', NumberOfBrokerNodes 2, BrokerNodeGroupInfo{InstanceType 'kafka.t3.small', ClientSubnets=[two subnets in distinct AZs], SecurityGroups=[sg], StorageInfo.EbsStorageInfo.VolumeSize 1}}); wait until DescribeClusterV2 reports State 'ACTIVE'; call DeleteCluster(ClusterArn=<that arn>); then immediately call DescribeClusterV2(ClusterArn=<that arn>). Expected: HTTP 200 with ClusterInfo.State 'DELETING' (and the DeleteCluster response itself carrying state 'DELETING'). Observed: HTTP 404 NotFoundException 'The requested resource doesn\u2019t exist.' — the cluster is gone the moment DeleteCluster returns.
