Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.channel-update-unicode-fields-round-trip kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.channel-update-unicode-fields-round-trip|_wait_cluster_operation_ok#24|Timeout|return
Issue-Key: kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted|_invoke#2|Timeout|return out
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 5a249cd596ae97f530480c31c6b347b395a0ea18

# MSK: the channel-update representation round trip and the in-VPC transactional-isolation contract reach no verdict inside the per-check budget (2 causes, split out of 20261210T220840Z-kafka-msk-batchassociatescramsecret-misclassifies-a-malformed-secret-arn-as.md)

> _These are causes 2 and 3 of `20261210T220840Z-kafka-msk-batchassociatescramsecret-misclassifies-a-malformed-secret-arn-as.md`, re-filed OPEN so they are not recorded as working. Cause 1 of that report (BatchAssociateScramSecret classifying a malformed secret ARN) is closed and replays green; neither cause below was closed in the same change, for the reasons recorded under each._

## Operation
UpdateChannel

## Description

=== Cause 1 of 2: the channel representation round trip reaches no verdict — the check's four sequential waiters spend its whole budget before the last one can look twice. (Failing check: kafka.channel-update-unicode-fields-round-trip.) ===
AWS: Smithy CreateChannel/DescribeChannel/UpdateChannel on `/v1/clusters/{ClusterArn}/channels[/{ChannelArn}]`; DescribeChannel returns the required `Status` (ChannelStatus) plus the stored `ChannelName`, `S3DestinationConfiguration.Storage.OutputPrefix` and `Tags`, and UpdateChannel (PUT) answers a `ClusterOperationArn` that reaches a terminal successful state while the channel returns to `ACTIVE` with the updated `DataFreshnessInSeconds`. Recorded behavior: the whole sequence completes and the unicode `ChannelName`, `OutputPrefix` and tag value read back byte-identical before and after the unrelated update.
Emulator: every leg SETTLES — Express cluster `ACTIVE` (3 s), topic `ACTIVE` (3 s), channel `CREATING` -> `ACTIVE` (500 ms), `UpdateChannel` -> `UPDATE_COMPLETE` (3 s) and the channel `ACTIVE` again — asserted end to end in `services/service-com-amazonaws-kafka-kafka/tests/all/lifecycle_sequences_settle.rs::the_channel_sequence_settles_at_every_step` and in `tests/all/channel_destination_update.rs`, where the update's cluster operation resolves through both cluster-operation readers and reports `UPDATE_COMPLETE` once the roll-out instant has passed. Yet the check is killed at "Check timed out after 60.0s" inside its LAST waiter (`_wait_cluster_operation_ok`), i.e. the chain had already reached UpdateChannel.
Why it is not closed: the check walks FOUR sequential waiters whose own poll intervals are 20 s (DescribeClusterV2), 10 s (DescribeTopic), 15 s (DescribeChannel) and 15 s (DescribeClusterOperationV2) — recorded in `issues/things-that-now-work/20261111T052401Z-kafka-msk-channel-sequence-on-an-express-cluster-reaches.md` — and each takes its first look within milliseconds of the call it follows. Every span of this service is longer than that first look and shorter than a waiter's second, so each waiter pays exactly one full interval: 20 + 10 + 15 + 15 = 60 s against the 60 s replay ceiling. No span VALUE saves an interval; only a resource that is TERMINAL on the waiter's FIRST look does, i.e. a ZERO span, which removes the transient state a caller acting straight after a create must still observe (and the state errors keyed to it) — a transient ~20 of this crate's own suites pin and the passing check `kafka.cluster-replicator-updates-blocked-while-creating-rejected` positively asserts.
Fix: this is a SERVICE-WIDE contract decision, not a delay to tune: which transients stay observable, and how a client polling at an AWS-sized interval ever sees a terminal state inside a 60 s ceiling. The same finding is written up in `issues/things-that-do-not-work/20261114T065925Z-kafka-msk-asynchronous-lifecycles-never-settle-channel-configuration-delete.md` and in `issues/things-that-now-work/20261123T053238Z-kafka-msk-server-property-version-list-order-and-two-lifecycles-that-outlast-a-client-sized-poll.md` (its cause 2), which carries the same replay key and asks for the same decision; `20261124T060000Z-...` names it for the SCRAM-consume and replicator sequences. Whoever takes it must settle it for the whole service rather than fitting one span to one recorded client's cadence.
Traces: kafka.channel-update-unicode-fields-round-trip.

=== Cause 2 of 2: the native transactional isolation contract reaches no verdict — the in-VPC producer/consumer never completes. (Failing check: kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted.) ===
AWS: recorded behavior only (the Apache Kafka wire protocol, not the MSK Smithy control plane). On real MSK Serverless the only listener is SASL/IAM over TLS on 9098; records written inside a transaction that is ABORTED are never returned to a consumer configured with `isolation.level=read_committed`, while a `read_uncommitted` consumer does see them.
Emulator: the check is killed at "Check timed out after 60.0s", its frames being `_invoke` and `_await_data_plane`, so no isolation assertion is ever evaluated.
Why it is not closed by a change to the kafka crate: the check's producer and consumer run INSIDE the VPC as a Lambda function the check creates and invokes — the sibling report `issues/things-that-do-not-work/20261120T141649Z-kafka-logs-s3-the-msk-broker-log-delivery-3d9d0a.md` records that same helper verbatim as `_invoke(ctx, lam, fn, {"op": "kafka_ready", "bootstrap": ...})`. Reaching the assertions therefore needs that guest to complete a SASL_SSL / AWS_MSK_IAM session on tcp/9098 and run a transactional round trip from the in-process RustPython guest owned by `services/service-com-amazonaws-lambda-awsgirapiservice` and `services/python-guest-substrate`. The MSK broker plane's own transaction support (InitProducerId/AddPartitionsToTxn/EndTxn, the abort marker and read_committed filtering) is exercised in `services/service-com-amazonaws-kafka-kafka/tests/all/broker_transactions.rs`; what is missing is the in-VPC guest's reach to it, which no change to the kafka crate supplies.
Fix: the Lambda guest's data-plane reach (sockets/TLS from the guest to a cluster's broker listener), then any gap the replay then exposes in the broker's transaction coordinator. The same contract is open as `issues/things-that-do-not-work/20261208T202057Z-kafka-msk-native-data-plane-the-transactional-abort-isolation--r2.md`, and the in-VPC bring-up half as `issues/things-that-do-not-work/20261125T225220Z-kafka-msk-bring-up-never-completes-inside-a-client.md`.
Traces: kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted.

## Evidence
Cause 1 — kafka.channel-update-unicode-fields-round-trip:
  expected: CreateChannel -> channel ACTIVE; DescribeChannel echoes ChannelName, S3DestinationConfiguration.Storage.OutputPrefix and the unicode tag value; UpdateChannel(S3DestinationUpdate={DataFreshnessInSeconds:600}) returns a ClusterOperationArn that reaches a terminal successful state; channel ACTIVE again; DescribeChannel still echoes name/prefix/tag and now reports DataFreshnessInSeconds 600.
  actual:   "Check timed out after 60.0s" at `_wait_cluster_operation_ok`, the LAST of the check's four waiters — no assertion executed.

Cause 2 — kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted:
  expected: aborted-transaction records invisible to a read_committed consumer and visible to a read_uncommitted consumer, over SASL/IAM on port 9098 from inside the VPC, within the check budget.
  actual:   "Check timed out after 60.0s" at `_invoke` / `_await_data_plane` — the in-VPC run never reaches the isolation assertions.

## Steps to Reproduce
1. Cause 1: replay kafka.channel-update-unicode-fields-round-trip — create an Express cluster (InstanceType express.m7g.large over AZ-distinct subnets), a topic, then a channel with a unicode ChannelName/tag and an S3 Storage.OutputPrefix, poll DescribeChannel for ACTIVE, call UpdateChannel with S3DestinationUpdate={"DataFreshnessInSeconds":600} and poll the returned ClusterOperationArn, each wait at its own AWS-sized interval; observe the check killed at 60.0s inside the last wait while every leg of the chain settles in seconds.
2. Cause 2: replay kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted — from the in-VPC Lambda client, produce inside a transaction over SASL/IAM:9098, abort it, then consume with isolation.level=read_committed and read_uncommitted; observe the run never completes.
