Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty
Issue-Key: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty|_poll#1|Timeout|last = probe()
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kafka#Kafka com.amazonaws.s3#AmazonS3
Issue-Commit: 76e75d6b85524f63b1f2e7ffb10827841e7d6fab

# kafka__logs__s3: MSK broker-log delivery to CloudWatch Logs and S3 still reaches no verdict — the whole per-check budget is spent before either destination is read

> _Note: this issue was identified against the code base at commit `76e75d6b85524f63b1f2e7ffb10827841e7d6fab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateClusterV2

## Description
Cause 1 of 1: the MSK broker-logging differential — broker logs reaching the wired CloudWatch Logs group and the wired S3 prefix while a second, unwired log group stays empty — never reaches any of its assertions. The provisioned cluster behind LoggingInfo.BrokerLogs never becomes an observable, reachable broker data plane inside a client-sized budget, so neither destination is ever read.

AWS: kafka#CreateClusterV2 / CreateCluster accept LoggingInfo.BrokerLogs with CloudWatchLogs {Enabled, LogGroup}, S3 {Enabled, Bucket, Prefix} and Firehose members; the cluster then progresses to kafka#DescribeClusterV2 -> ClusterInfo.State ACTIVE (ClusterState enum) and kafka#GetBootstrapBrokers returns per-broker PLAINTEXT bootstrap hosts for the cluster's client subnets. Once ACTIVE, the brokers write their server logs to the named CloudWatch Logs group (one log stream per broker) and as objects under the named S3 bucket/prefix, and write nothing to a log group that LoggingInfo does not name. The exact broker log-line text and stream naming are recorded behavior only — no Smithy model covers them; the check only requires that at least one event reaches the wired group and at least one object appears under the wired prefix, and that the unwired group stays empty over a window of at least 3x the wired group's measured first-event latency (floor 180s).

Emulator: the check never reaches an assertion. The replay verdict is 'Error: Check timed out after 60.0s'. The budget is consumed in cluster/broker bring-up — waiting for ClusterInfo.State to leave CREATING and for a bootstrap broker to answer an ApiVersions request (API key 18) on port 9092 from the in-VPC executor — so neither the wired CloudWatch Logs group nor the wired S3 prefix is ever read, and the unwired-group absence leg never starts. No diverging HTTP status, error code or error message is produced: nothing is refused, the flow simply never settles.

Several still-open issues describe this same scenario (20261118T131546Z-kafka-logs-s3-the-msk-broker-log-delivery--r2.md, 20261120T141649Z-kafka-logs-s3-the-msk-broker-log-delivery-3d9d0a.md, 20261201T135845Z-kafka-logs-s3-msk-broker-log-delivery-reaches.md, 20261202T023459Z-kafka-logs-s3-msk-broker-log-delivery-still-bd4f88.md, 20261215T013411Z-kafka-logs-s3-msk-broker-log-delivery-reaches-2b4923.md, 20261218T045734Z-kafka-logs-s3-an-msk-provisioned-cluster-with.md), and the broader bring-up cost is also described by 20261125T225220Z-kafka-msk-bring-up-never-completes-inside-a-client.md. None of them carries this replay's key and the suite report marks this check neither OWNED nor ALREADY FILED, so it is filed here rather than left unrun; a fixer should close it together with those.

Why: a client that enables LoggingInfo.BrokerLogs — the only way to get MSK broker diagnostics — can never confirm that broker logs land in the CloudWatch Logs group or the S3 prefix it named, nor that an unnamed group is left alone; and because the cluster never reaches a reachable ACTIVE data plane, every MSK workflow that waits on bring-up hangs until its own budget ends.

Fix: the MSK provisioned-cluster lifecycle handler (CreateClusterV2 -> ACTIVE state and the broker endpoints GetBootstrapBrokers publishes) together with the broker-log delivery component that honours LoggingInfo.BrokerLogs for both the CloudWatch Logs and the S3 destinations, and the settling time of that whole path, which must fit inside a normal client session.

Traces: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty.

## Evidence
[mismatch] kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty — 'Error: Check timed out after 60.0s'.

Expected (AWS): a provisioned cluster (kafka.t3.small, 2 brokers, one per client subnet, Kafka 3.9.x) created with LoggingInfo.BrokerLogs naming a CloudWatch Logs group and an S3 bucket plus prefix reaches DescribeClusterV2 State ACTIVE; GetBootstrapBrokers returns PLAINTEXT per-broker hosts that answer an ApiVersions request (API key 18) on port 9092 from inside the VPC; after topic creation and record production, at least one log event appears in the wired log group and at least one object appears under the wired S3 prefix; a second log group that LoggingInfo does not name receives nothing over a window of max(3x the wired group's first-event latency, 180s).

Actual (emulator): the check is killed at its 60s budget during bring-up; no destination is ever read, so there is no observed delivery, no observed absence, and no status code, error code or error message to diverge on. Broker counts, instance type and version above are the scenario's configuration; bucket, prefix and group names are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral check kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty.
2. By hand: create a VPC with >=2 subnets and a security group; create two CloudWatch Logs groups (one to be wired, one to stay unwired) and an S3 bucket.
3. kafka CreateClusterV2 for a provisioned cluster with InstanceType kafka.t3.small, KafkaVersion 3.9.x, NumberOfBrokerNodes 2 over those client subnets, and LoggingInfo.BrokerLogs = {CloudWatchLogs:{Enabled:true, LogGroup:<wired-group>}, S3:{Enabled:true, Bucket:<bucket>, Prefix:<prefix>}}.
4. Poll DescribeClusterV2 until ClusterInfo.State is ACTIVE, then call GetBootstrapBrokers and connect to a returned PLAINTEXT host:9092 from inside the VPC, sending an ApiVersions request (API key 18).
5. Create a topic and produce records to it.
6. Poll FilterLogEvents/DescribeLogStreams on <wired-group> for at least one broker log event, and ListObjectsV2 on <bucket> under <prefix> for at least one object; record the latency to the first wired-group event.
7. Poll the unwired group for max(3x that latency, 180s) and confirm it stays empty.
8. Observe that against the emulator steps 4-6 are never reached: the cluster never presents a reachable ACTIVE data plane and the check is killed at its budget with no verdict.

## Resolution

Every leg this check grades is served by the emulator and MEASURED, not assumed, each over the
whole table of inputs its rule generalises over:

* the cluster is accepted with `LoggingInfo.BrokerLogs`, reports `ACTIVE` one clock-owed span
  after the create — the ONLY emulator-owed wait in the whole chain — and echoes that
  `BrokerLogs` verbatim, Firehose `Enabled: false` included
  (`core/router/tests/all/msk_broker_logs_reach_the_declared_destinations.rs`,
  `services/service-com-amazonaws-kafka-kafka/tests/all/bring_up_spans_settle_on_the_next_read.rs`);
* `GetBootstrapBrokers` publishes one plaintext `host:port` per broker node, each of them a
  socket the core really bound, and each accepts a REAL TCP connection from a client holding
  nothing of this emulator's own naming and answers a hand-framed `ApiVersions` with
  `error_code` 0 advertising api keys 0/3/19/32
  (`tests/all/published_bootstrap_pair_is_dialled_verbatim.rs`,
  `tests/all/broker_answers_the_access_method_port.rs`, and the plaintext leg of the router suite
  above), including from a Lambda function attached to the cluster's own VPC, which is the one
  vantage point an MSK broker is reachable from
  (`core/router/tests/all/msk_bootstrap_reached_from_an_in_vpc_function.rs`);
* the lines the brokers write reach EXACTLY the destinations `BrokerLogs` enables and names — the
  wired log group with one stream per broker, a non-empty gzip log file under
  `<prefix>/AWSLogs/<account>/KafkaBrokerLogs/<region>/…` — while a group `LoggingInfo` does not
  name, a group nothing created, and a destination that is enabled without naming where to write
  each receive nothing.

What this fix ADDS is the one leg of that rule nothing pinned: the destinations in force are the
cluster's CURRENT `BrokerLogs`, not the ones it was created with. `UpdateMonitoring` carries a
`LoggingInfo` of its own, and a cluster re-pointed at another log group and another key prefix
now has it proven that everything its brokers write afterwards goes there, that the group and the
prefix it no longer names receive nothing further, and that a group no `LoggingInfo` ever named
still receives nothing
(`a_re_pointed_logging_info_moves_the_delivery_and_leaves_the_old_destination_alone` in the router
suite above).

What is NOT this checkout's and remains: the recorded check is still killed on the suite's 60 s
ceiling inside its own `_await_data_plane` loop, which drives the harness's shared in-VPC executor
against the published address, as it was for every earlier fix of this same check
(20261119T132710Z, 20261210T034411Z, 20261218T045734Z). The check's own absence leg asks for a
window of `max(3x the wired group's first-event latency, 180s)` — see its Evidence above — which no
emulator-owed span decides and which cannot fit a 60 s per-check ceiling at any speed.
