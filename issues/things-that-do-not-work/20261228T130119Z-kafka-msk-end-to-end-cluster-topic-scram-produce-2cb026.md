Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown|_produce_and_consume#26|Timeout|assert payload in received, (
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: f63bd1790ddefea2d41e3edd355d817de72daaa7

# MSK end-to-end cluster/topic SCRAM produce-consume-teardown reaches no verdict: the provisioned bring-up waiters consume the whole client-sized budget before any assertion is evaluated

> _Note: this issue was identified against the code base at commit `f63bd1790ddefea2d41e3edd355d817de72daaa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterV2

## Description
ONE root cause on the emulated kafka (MSK) surface, grounded in one failing behavioral check the suite lists under `### kafka` that the replay report marks neither ALREADY FILED nor OWNED by an open issue. It dies on the harness's bare per-check ceiling (`Error: Check timed out after 60.0s`) with no stack frame, no HTTP status, no AWS error code and not one assertion evaluated.

Related issues that do NOT cover this failure: open 20261219T085635Z-kafka-msk-end-to-end-cluster-topic-scram-produce--r2.md carries this same check id but under a DIFFERENT replay key (`..._produce_and_consume#25|Timeout|received = [msg.value for msg in consumer]`) — in this replay the check no longer reaches `_produce_and_consume` at all, it is killed earlier inside the bring-up waiters with a bare frameless timeout, so the report did not mark this failure as owned by it; a fixer should treat it as closely related. Open 20261228T052728Z-kafka-msk-control-plane-state-machines-never-settle-cluster.md, 20261125T225220Z-kafka-msk-bring-up-never-completes-inside-a-client.md and 20261206T000000Z-kafka-msk-sasl-scram-produce-consume-reaches-no-verdict-inside-the-runners-ceiling.md own OTHER check ids in this replay (the report marks those OWNED, this one not). Resolved 20261226T203354Z-kafka-msk-provisioned-cluster-replicator-and-vpc-connection-lifecycles.md claimed the provisioned-cluster lifecycle; a resolved issue covers nothing and the contract is still unobservable here.

Not a runner defect: the check imports kafka-python and raises a named AssertionError when the driver is absent; that message is absent, so the driver was present. No TLS or name-resolution failure of the runner is involved, and no account-specific value is asserted on — every state and every endpoint it waits on is served by the emulator.

Note on what is NOT claimed: the 60.0 s figure is this runner's per-check ceiling and the check's own poll intervals and waiter budgets are the check's. No literal duration is a requirement — the requirement is that each CREATING -> ACTIVE transition and each advertised listener's readiness be observable to a client polling at an AWS-sized interval, as they are on real MSK.

Cause 1 of 1: the provisioned cluster's and the topic's CREATING -> ACTIVE spans, and the readiness of the SASL/SCRAM listener behind the advertised bootstrap string, outlast a client-sized budget, so the end-to-end create -> serve -> delete -> NotFoundException contract reaches no verdict at all. Failing check id: kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown.

AWS: the whole sequence is observable to a polling client. Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): CreateClusterV2 POST /api/v2/clusters answers 200 with State (jsonName `state`, ClusterState) = CREATING; DescribeClusterV2 GET /api/v2/clusters/{ClusterArn} answers 200 ClusterInfo -> Cluster and lists NotFoundException (errorKind client, httpError 404); BatchAssociateScramSecret POST /v1/clusters/{ClusterArn}/scram-secrets attaches the secret; CreateTopic POST /v1/clusters/{ClusterArn}/topics (required ClusterArn httpLabel, TopicName, PartitionCount @range min 1, ReplicationFactor @range min 1) answers Status (jsonName `status`, TopicState) CREATING then ACTIVE; DescribeTopic GET /v1/clusters/{ClusterArn}/topics/{TopicName} reports that Status and lists NotFoundException (client, 404); GetBootstrapBrokers GET /v1/clusters/{ClusterArn}/bootstrap-brokers publishes BootstrapBrokerStringSaslScram (jsonName `bootstrapBrokerStringSaslScram`) on a host the service actually serves. The data-plane leg is recorded behavior only plus the Apache Kafka protocol (outside the Smithy model): a SCRAM-SHA-512 producer over SASL_SSL has its record consumed back byte-exactly from the earliest offset. Teardown is modeled: DeleteTopic DELETE /v1/clusters/{ClusterArn}/topics/{TopicName}, after which DescribeTopic answers HTTP 404 with Error.Code `NotFoundException`; DeleteCluster DELETE /v1/clusters/{ClusterArn}, after which DescribeClusterV2 answers the same 404 `NotFoundException`. In that message the sentence text is MSK's fixed not-found wording ("The requested resource doesn’t exist.", apostrophe U+2019) and carries no variable part drawn from the request; the error code `NotFoundException` and the 404 status are the requirements.

Emulator: `Error: Check timed out after 60.0s` — the complete detail. No stack frame, no HTTP status, no AWS Error.Code, no Kafka protocol error, no assertion evaluated. The budget is consumed by the waiters that precede the data plane (CreateClusterV2 -> poll DescribeClusterV2 for State ACTIVE, BatchAssociateScramSecret, CreateTopic -> poll DescribeTopic for Status ACTIVE, and the SCRAM listener behind the advertised bootstrap string), so neither the produce/consume round trip nor either post-delete NotFoundException assertion is ever reached.

Why: a client relying on AWS's behavior gets both the service's primary happy path AND its deleted-resource refusal contract unverifiable. An integration test that creates an MSK cluster and then uses it hangs instead of either working or failing with a diagnosable error, and an emulator that keeps serving a deleted topic or cluster is indistinguishable from a correct one, so teardown correctness is validated against nothing.

Fix: the cluster and topic lifecycle timing in the kafka crate's state layer (services/service-com-amazonaws-kafka-kafka) — the CREATING -> ACTIVE spans for a provisioned cluster and for a topic, and whatever gates bootstrap-string publication, must be consumable within the first or second AWS-sized poll rather than outlasting a client's whole budget — together with the SASL/SCRAM listener behind every address GetBootstrapBrokers advertises, which must accept TCP, complete the SCRAM-SHA-512 handshake and serve Produce/Fetch.

Traces: kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 238/277 passed (85.9%), 36 mismatched, 3 errored, 0 skipped, 0 unloadable; bootstrap_signal false — the emulator serves (the `### kafka` heading answered 232/262 of its checks), so this is a stall of specific lifecycles and not a dead emulator.

[mismatch] kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown
  Error: Check timed out after 60.0s  — that is the entire detail: no stack frame, no HTTP status, no AWS Error.Code, no Kafka protocol error, no assertion evaluated.

Sequence the check drives (from the replayed check source):
  1. CreateConfiguration with ACL-enforced ServerProperties (allow.everyone.if.no.acl.found=false), KafkaVersions=["3.9.x"].
  2. A SCRAM secret in Secrets Manager under a customer CMK.
  3. CreateClusterV2 provisioned: kafka.m5.large, 2 private ClientSubnets, ConnectivityInfo.PublicAccess.Type=DISABLED, NumberOfBrokerNodes=2, ClientAuthentication.Sasl.Scram.Enabled=true + Sasl.Iam.Enabled=true, EncryptionInfo.EncryptionInTransit.ClientBroker=TLS, with that ConfigurationInfo.
  4. Poll DescribeClusterV2 for ClusterInfo.State == ACTIVE (check budget 2700 s, 30 s interval).
  5. BatchAssociateScramSecret, then grant the SCRAM user ALL on TOPIC and GROUP via the Kafka CreateAcls API over the SASL/IAM listener.
  6. CreateTopic(PartitionCount=1, ReplicationFactor=2) -> poll DescribeTopic for Status == ACTIVE.
  7. GetBootstrapBrokers -> BootstrapBrokerStringSaslScram -> SCRAM-SHA-512 over SASL_SSL: produce one record, consume it back from auto_offset_reset=earliest.
  8. DeleteTopic -> DescribeTopic must answer NotFoundException; DeleteCluster -> DescribeClusterV2 must answer NotFoundException.

Expected (never reached): the produced payload is consumed back byte-exactly; after DeleteTopic, DescribeTopic answers HTTP 404 Error.Code `NotFoundException`; after DeleteCluster, DescribeClusterV2 answers the same 404 `NotFoundException`.
Actual: the run is killed on the bare per-check ceiling inside the bring-up waiters of steps 4-6; steps 7 and 8 never execute.

Not the emulator's fault would be: a missing driver (the check raises a named AssertionError for that and it did not appear), a runner TLS/DNS failure (none reported), or an account-specific value (none asserted on). None applies.

Per-run values that are NOT requirements: the generated cluster/topic/configuration/secret names and their `sim2real-*` prefixes, every ARN, the advertised bootstrap host:port literals, VPC/subnet/security-group ids, the account id, timestamps, request ids, and the 60.0 s harness ceiling itself. The requirements are the lifecycle states (cluster CREATING -> ACTIVE, topic CREATING -> ACTIVE, HTTP 404 `NotFoundException` after each delete) and the publication of a bootstrap string on a host the emulator actually serves.

Model evidence (smithy_query on services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json):
  CreateClusterV2  POST /api/v2/clusters (200) -> {clusterArn, clusterName, state: ClusterState, clusterType}
  DescribeClusterV2 GET /api/v2/clusters/{ClusterArn} (200) -> clusterInfo: Cluster; errors include NotFoundException (client, 404)
  BatchAssociateScramSecret POST /v1/clusters/{ClusterArn}/scram-secrets (200); errors include NotFoundException (client, 404)
  CreateTopic POST /v1/clusters/{ClusterArn}/topics (200) -> {topicArn, topicName, status: TopicState}; PartitionCount/ReplicationFactor target __integerMin1 (@range min 1); errors include TopicExistsException (409) and UnknownTopicOrPartitionException (404)
  DescribeTopic GET /v1/clusters/{ClusterArn}/topics/{TopicName} (200) -> {topicArn, topicName, replicationFactor, partitionCount, configs, status, replicaIds}; errors include NotFoundException (client, 404)
  DeleteTopic DELETE /v1/clusters/{ClusterArn}/topics/{TopicName} (200); DeleteCluster DELETE /v1/clusters/{ClusterArn} (200) -> {clusterArn, state}
  GetBootstrapBrokers GET /v1/clusters/{ClusterArn}/bootstrap-brokers (200) -> bootstrapBrokerStringSaslScram among 14 bootstrap-string members
The SASL/SCRAM handshake and the Produce/Fetch legs are Apache Kafka protocol, outside the Smithy model (recorded behavior only).

## Steps to Reproduce
1. Build and boot the emulator from this checkout with kafka, ec2, iam, kms, sts and secretsmanager mounted.
2. CreateConfiguration with ServerProperties `allow.everyone.if.no.acl.found=false` and KafkaVersions=["3.9.x"]; create a SCRAM secret in Secrets Manager under a CMK.
3. CreateClusterV2 provisioned: kafka.m5.large, 2 private client subnets, PublicAccess DISABLED, NumberOfBrokerNodes=2, ClientAuthentication.Sasl.Scram + Sasl.Iam enabled, EncryptionInTransit.ClientBroker=TLS, with that ConfigurationInfo.
4. Poll DescribeClusterV2 at an AWS-sized interval and assert ClusterInfo.State reaches ACTIVE within the first poll or two, well inside a client-sized budget.
5. BatchAssociateScramSecret, grant the SCRAM user ALL on TOPIC and GROUP via CreateAcls over the SASL/IAM listener, then CreateTopic(PartitionCount=1, ReplicationFactor=2) and poll DescribeTopic to Status ACTIVE.
6. Read GetBootstrapBrokers.BootstrapBrokerStringSaslScram and, from inside the VPC, complete SCRAM-SHA-512 over SASL_SSL on the first advertised host:port; produce one record and consume it back from the earliest offset byte-exactly.
7. DeleteTopic and assert DescribeTopic answers HTTP 404 with Error.Code `NotFoundException`; DeleteCluster and assert DescribeClusterV2 answers the same 404 `NotFoundException`.
8. Re-replay kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown and confirm it reaches a verdict and passes instead of dying on the bare per-check ceiling.
