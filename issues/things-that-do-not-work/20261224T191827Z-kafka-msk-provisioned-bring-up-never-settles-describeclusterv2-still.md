Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.create-topic-counts-below-one-rejected kafka.list-topics-item-agrees-with-describe-topic
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.create-topic-counts-below-one-rejected|_poll#13|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last read {value!r}")
Issue-Key: kafka.list-topics-item-agrees-with-describe-topic|_wait_for#9|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {result!r}")
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: aaf63137496f76ba2fb5adbebe3074df4ce4d57e

# MSK provisioned bring-up never settles: DescribeClusterV2 still reads CREATING, so the CreateTopic count-floor refusal and the ListTopics/DescribeTopic agreement contracts reach no verdict (2 causes)

> _Note: this issue was identified against the code base at commit `aaf63137496f76ba2fb5adbebe3074df4ce4d57e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterV2

## Description
TWO net-new root causes on the emulated kafka (MSK) control plane. Each is grounded in a failing behavioral check the suite lists under `### kafka` that the report marks neither ALREADY FILED nor OWNED by any open issue. Both are blocked at the same place — a provisioned cluster created with CreateClusterV2 is reported CREATING by DescribeClusterV2 and never reaches ACTIVE while a client is still polling — but each leaves a DIFFERENT, separately-fixable contract unobservable, and each must be closed on its own failing check.

Related open issues name this family for OTHER check ids and carry none of these two replay keys: 20261125T225220Z-kafka-msk-bring-up-never-completes-inside-a-client.md (data-plane produce/consume contracts, killed on the bare 60 s ceiling with no stack frame), 20261114T065925Z-kafka-msk-asynchronous-lifecycles-never-settle-channel-configuration-delete.md (channel/configuration-delete/replicator/VPC-connectivity lifecycles), 20261213T231739Z-kafka-msk-the-creating-state-update-guards-and-the.md (CREATING-state update guards) and 20261203T223401Z-cloudformation-kafka-an-aws-msk-serverlesscluster-stack-reports.md (a CFN stack reporting CREATE_COMPLETE over a CREATING cluster). None of them covers the two control-plane contracts below, and neither of the two checks below is attributed to any of them by the report.

=== Cause 1 of 2: CreateTopic's PartitionCount/ReplicationFactor floor-of-1 refusal is unobservable — the cluster under test never becomes ACTIVE ===
AWS: Smithy kafka CreateClusterV2 (POST /api/v2/clusters; output member State -> ClusterState) answers CREATING, and DescribeClusterV2 (GET /api/v2/clusters/{ClusterArn}; output ClusterInfo -> Cluster) reports State ACTIVE within an AWS-sized poll or two, after which CreateTopic (POST /v1/clusters/{ClusterArn}/topics) is served. CreateTopic.PartitionCount and CreateTopic.ReplicationFactor both target `__integerMin1` (@range min: 1) and are required, and a request that sends either count as 0 (the SDK's own parameter validation disabled, so the service is asked) is refused by the service with HTTP 400, Error.Code `BadRequestException` and Error.Message `One or more of the parameters are not valid.` — that message is fixed text for this error class, with no variable part. The refusal must create nothing: a subsequent ListTopics (GET /v1/clusters/{ClusterArn}/topics, TopicNameFilter) under the run's prefix returns no Topics. The same request with both counts at the floor of 1 is accepted: CreateTopic echoes TopicName, returns a TopicArn of the form arn:aws<partition>:kafka:<region>:<account>:topic/<clusterName>/<clusterId>/<topicName>, Status in (CREATING, ACTIVE), and DescribeTopic then reads PartitionCount 1 / ReplicationFactor 1.
Emulator: the check never gets past bring-up. The failure is `AssertionError: cluster ACTIVE not reached within 0s; last read 'CREATING'` raised from the cluster-ACTIVE waiter — DescribeClusterV2 reports State CREATING on the last read a client could make inside its budget, so neither the two zero-count refusals, nor the "nothing was created" ListTopics assertion, nor the at-the-floor acceptance is ever exercised. No HTTP status or AWS error code was observed for CreateTopic at all.
Why: a client cannot tell whether the emulator enforces the modeled @range min: 1 on these two required members or silently accepts a 0-partition / 0-replica topic. A validation environment that accepts a degenerate topic — or that creates one and then refuses it — diverges from MSK in exactly the place a client's input validation is being developed against, and the floor-of-1 happy path is equally unverified.
Fix: the cluster-lifecycle timing in the kafka crate's state layer (the CREATING -> ACTIVE span must be consumable by a first or second AWS-sized poll instead of outlasting a client's whole budget), and then CreateTopic's input validation in its handler, which must reject PartitionCount < 1 and ReplicationFactor < 1 with BadRequestException before mutating any state.
Traces: kafka.create-topic-counts-below-one-rejected.

=== Cause 2 of 2: the ListTopics-item / DescribeTopic representation agreement is unobservable — same stall, different contract ===
AWS: once DescribeClusterV2 reports ACTIVE, two topics created with different shapes (a wide one and a narrow one, so a listing that transposes fields cannot agree by chance) are each reported identically by both views: for every topic, the ListTopics item (Topics -> __listOfTopicInfo, jsonName topics) and DescribeTopic (GET /v1/clusters/{ClusterArn}/topics/{TopicName}) agree member-for-member on TopicArn, TopicName, PartitionCount (jsonName partitionCount) and ReplicationFactor (jsonName replicationFactor), and both carry exactly the counts the topic was created with and the TopicArn CreateTopic returned. ListTopics pages under MaxResults (@range 1..100) with NextToken, and after DeleteTopic the listing drops the deleted names; after DeleteCluster, DescribeClusterV2 answers 404 NotFoundException.
Emulator: the check never gets past bring-up either. The failure is `AssertionError: the cluster becoming ACTIVE did not happen within 0s; last read 'CREATING'` from the same waiter against DescribeClusterV2 — so no topic is ever created, no ListTopics item is compared with any DescribeTopic response, and the paging and post-delete-drop legs are never reached.
Why: the listing and the per-topic read are two independent serializers over the same state. If one of them drops PartitionCount/ReplicationFactor, defaults them, or derives a different TopicArn, a client that lists topics and then acts on the listed counts gets a different answer than one that describes each topic — and nothing in this environment reveals it.
Fix: the same cluster-lifecycle timing in the kafka crate's state layer, and then the ListTopics serializer for TopicInfo, which must project the same stored TopicArn, PartitionCount and ReplicationFactor that DescribeTopic projects.
Traces: kafka.list-topics-item-agrees-with-describe-topic.

Note on what is NOT claimed: the `within 0s` figure is what remains of this runner's per-check budget after its own 120 s reserve, and the checks' 2 s -> 30 s backoff is their own poll interval. No literal duration is a requirement. The requirement is that the CREATING -> ACTIVE transition of a provisioned cluster be observable to a client polling at an AWS-sized interval, as it is on real MSK, so that the control-plane contracts behind it can be reached. Generated cluster/topic names, ARNs, VPC/subnet/security-group ids, timestamps and request ids are per-run values and are not requirements; the HTTP 400 / `BadRequestException` / `One or more of the parameters are not valid.` triple in Cause 1 is.

## Evidence
Suite simparity-behavioral-aws-v1, overall 239/277 (86.3%); service heading `### kafka` 232/262 (89%), 30 failed — of which these two are the only ones the report marks neither ALREADY FILED nor OWNED.

Cause 1 — [mismatch] kafka.create-topic-counts-below-one-rejected
  Detail, verbatim tail:
    File "check_kafka_create_topic_counts_below_one_rejected.py", line 117, in run
      state = _poll(
    File "check_kafka_create_topic_counts_below_one_rejected.py", line 46, in _poll
      raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last read {value!r}")
    AssertionError: cluster ACTIVE not reached within 0s; last read 'CREATING'
  Sequence driven: CreateClusterV2 provisioned (KafkaVersion 3.9.x, NumberOfBrokerNodes 2, kafka.t3.small, 2 ClientSubnets across 2 AZs, EbsStorageInfo.VolumeSize 1) -> the returned ClusterArn matched the expected arn:aws*:kafka:<region>:<account>:cluster/<name>/<uuid>-<n> form, ClusterType was PROVISIONED and State was CREATING (both accepted) -> poll DescribeClusterV2 for State in (ACTIVE, FAILED).
  Expected, never reached: State ACTIVE; then CreateTopic(PartitionCount=0, ReplicationFactor=1) refused with Error.Code `BadRequestException` and Error.Message `One or more of the parameters are not valid.`; CreateTopic(PartitionCount=1, ReplicationFactor=0) refused identically; ListTopics under the run prefix returning []; CreateTopic(PartitionCount=1, ReplicationFactor=1) accepted with the echoed TopicName, a topic ARN of the cluster's ARN with `:cluster/<tail>` replaced by `:topic/<tail>/<topicName>`, Status in (CREATING, ACTIVE); DescribeTopic reading (PartitionCount, ReplicationFactor) == (1, 1) and ListTopics naming only that topic.
  Actual: DescribeClusterV2.ClusterInfo.State == 'CREATING' on the last read available; no CreateTopic call was ever issued, so no status/code was observed for it.

Cause 2 — [mismatch] kafka.list-topics-item-agrees-with-describe-topic
  Detail, verbatim tail:
    File "check_kafka_list_topics_item_agrees_with_describe_topic.py", line 124, in run
      ready = _wait_for(
    File "check_kafka_list_topics_item_agrees_with_describe_topic.py", line 36, in _wait_for
      raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {result!r}")
    AssertionError: the cluster becoming ACTIVE did not happen within 0s; last read 'CREATING'
  Sequence driven: CreateClusterV2 provisioned (KafkaVersion 3.9.x, NumberOfBrokerNodes 2, kafka.m5.large, 2 ClientSubnets, EbsStorageInfo.VolumeSize 10); the ClusterArn shape assertion passed -> poll DescribeClusterV2 for State in (ACTIVE, FAILED).
  Expected, never reached: State ACTIVE; two topics created with shapes (PartitionCount, ReplicationFactor) = (4, 2) and (1, 2); each topic's ListTopics item and DescribeTopic response equal on {TopicArn, TopicName, PartitionCount, ReplicationFactor}, and equal to what CreateTopic returned; ListTopics paging at MaxResults=10 terminating within 20 pages; after DeleteTopic the listing drops both names; after DeleteCluster, DescribeClusterV2 answers NotFoundException.
  Actual: DescribeClusterV2.ClusterInfo.State == 'CREATING' on the last read available; no topic was created and no ListTopics/DescribeTopic comparison was performed.

Model evidence: services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json — CreateClusterV2 (POST /api/v2/clusters; output State -> ClusterState); DescribeClusterV2 (GET /api/v2/clusters/{ClusterArn}; output ClusterInfo -> Cluster; NotFoundException httpError 404); CreateTopic (POST /v1/clusters/{ClusterArn}/topics; PartitionCount and ReplicationFactor both required, target __integerMin1 with @range min 1; errors include BadRequestException httpError 400); DescribeTopic (GET /v1/clusters/{ClusterArn}/topics/{TopicName}; PartitionCount/ReplicationFactor -> __integer, Status -> TopicState); ListTopics (GET /v1/clusters/{ClusterArn}/topics; Topics -> __listOfTopicInfo, MaxResults @range 1..100, paginated on NextToken).

Per-run values that are NOT requirements: the generated `sim2real-behav-msk-*` / `sim2real-topic-agree-*` cluster names and `sim2real-behav-t-*` / `sim2real-agree-*` topic prefixes, the cluster and topic ARN literals, the VPC/subnet/security-group ids, the chosen instance types and volume sizes, timestamps, request ids, and the runner's remaining-budget figure.

## Steps to Reproduce
1. Boot the emulator with kafka and ec2 mounted.
2. Cause 1: CreateClusterV2 with Provisioned{KafkaVersion 3.9.x, NumberOfBrokerNodes 2, BrokerNodeGroupInfo{InstanceType kafka.t3.small, two ClientSubnets in two AZs, a security group, EbsStorageInfo.VolumeSize 1}}. Poll DescribeClusterV2 at an AWS-sized interval and assert ClusterInfo.State reaches ACTIVE within the first poll or two (today it stays CREATING). Then, with SDK parameter validation disabled, call CreateTopic(PartitionCount=0, ReplicationFactor=1) and assert HTTP 400 with Error.Code `BadRequestException` and Error.Message `One or more of the parameters are not valid.`; repeat with (PartitionCount=1, ReplicationFactor=0) and assert the identical refusal; call ListTopics with TopicNameFilter set to the run prefix and assert Topics is empty. Finally call CreateTopic(PartitionCount=1, ReplicationFactor=1) and assert it is accepted with the echoed TopicName, a topic ARN of the form arn:aws*:kafka:<region>:<account>:topic/<clusterName>/<clusterId>/<topicName> and Status in (CREATING, ACTIVE); poll DescribeTopic to Status ACTIVE and assert PartitionCount == 1 and ReplicationFactor == 1, and that ListTopics under the prefix names only that topic.
3. Cause 2: CreateClusterV2 provisioned as above (kafka.m5.large, VolumeSize 10) and poll DescribeClusterV2 to ACTIVE. Create two topics with (PartitionCount, ReplicationFactor) = (4, 2) and (1, 2). Poll DescribeTopic for each to Status ACTIVE, and page ListTopics with TopicNameFilter=<prefix> and MaxResults=10 until NextToken is absent. For each topic assert the ListTopics item and the DescribeTopic response agree on TopicArn, TopicName, PartitionCount and ReplicationFactor, and that both equal the counts the topic was created with and the TopicArn CreateTopic returned. DeleteTopic both and assert the listing drops them; DeleteCluster and assert DescribeClusterV2 answers 404 NotFoundException.
4. Re-replay kafka.create-topic-counts-below-one-rejected and kafka.list-topics-item-agrees-with-describe-topic and confirm both reach a verdict and pass.
