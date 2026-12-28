Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-provisioned-topic-admin-lifecycle
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-provisioned-topic-admin-lifecycle
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|DescribeTopic|2xx->2xx|$.configs
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: ec96046ee443534a1c4ed7253ec34733eb31636f

# MSK DescribeTopic reports wrong topic-level config defaults for max.decompressed.message.bytes and remote.log.msk.disable.policy

> _Note: this issue was identified against the code base at commit `ec96046ee443534a1c4ed7253ec34733eb31636f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTopic

## Description
One root cause, in the table of topic-level configuration DEFAULTS the kafka (Amazon MSK) emulator answers a topic's effective configuration from. DescribeTopic answers HTTP 200 with the right shape, the right key SET and the right value for every entry the topic's own `Configs` sets, but two of the keys the topic does NOT set are reported at a default value that is not the one MSK's brokers run, so the Base64 `configs` blob never matches byte-for-byte.

Cause 1 of 1: two entries of the broker's topic-level default configuration carry the wrong value.
AWS: Smithy kafka#DescribeTopic (GET /v1/clusters/{ClusterArn}/topics/{TopicName}, success 200; output member `Configs` -> __string, jsonName 'configs', documented as "Topic configurations encoded as a Base64 string"). The model says nothing about which keys or values that string carries, so this is recorded behavior only: the recording shows the decoded blob is a compact, key-sorted JSON object of string values holding EVERY topic-level key MSK's brokers define, and for a topic that does not set them it reports `"max.decompressed.message.bytes": "2147483639"` and `"remote.log.msk.disable.policy": "None"`. Every other key in the recorded object matches the emulator (including `unclean.leader.election.enable` "true" and `message.format.version` "3.0-IV1"), and keys the topic's own Configs set (e.g. `retention.ms`) are correctly reported at the submitted value, so the key set and the override layering are already right.
Emulator: the same object with `"max.decompressed.message.bytes": "2147483647"` and `"remote.log.msk.disable.policy": "Retain"`. (The source table states 2147483647 as "the largest value the 32-bit byte count of a record batch carries" and 'Retain' as keeping tiered segments; the recorded broker default is 2147483639 and 'None'.) Because the whole configuration is one Base64 string, the two wrong entries make the entire member mismatch and the divergence shows as a single `$.configs` value_mismatch at HTTP 200.
Why: a client that reads a topic's effective configuration to decide whether a value is a default or an override — a drift check, an IaC importer, a `kafka-configs --describe`-style report, or a test asserting the broker default — reads a maximum decompressed batch size 8 bytes larger than the broker enforces, and reads the tiered-storage disable policy as 'Retain' when the broker runs it at 'None', i.e. as if turning tiered storage off would keep remote segments that the real broker would not keep. Nothing in the response signals the discrepancy; the call succeeds.
Fix: the topic-level configuration default table in the kafka crate's broker plane (the data the DescribeTopic handler renders through `broker_plane::encoded_topic_configuration` / `topic_configuration`): correct the default value of `max.decompressed.message.bytes` to 2147483639 and of `remote.log.msk.disable.policy` to None, and update the comments that justify the current values. No change to the handler, the key set, the sort order or the Base64/JSON rendering is needed — those already match. The same table backs every reader of a topic's configuration (ListTopics/DescribeTopic and the broker data plane), so one edit fixes them all.
Traces: kafka-provisioned-topic-admin-lifecycle#task#8 and kafka-provisioned-topic-admin-lifecycle#task#12 (same cluster, both DescribeTopic in the provisioned topic-admin lifecycle).

No open issue covers this: the open kafka topic issues concern CreateTopic asynchrony (20261029T175822Z-kafka-createtopic-is-not-asynchronous-...), the UpdateTopic stub (20261029T175822Z-kafka-updatetopic-stub.md) and cluster bring-up settling (20261224T191827Z-kafka-msk-provisioned-bring-up-never-settles-...), none of which names the reported configuration values.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator: 342 steps, 335 passed, 7 mismatched, score 98.0%; 4 divergence clusters, all service 'kafka', of which three are owned by open issue 20261225T015154Z-kafka-msk-refusal-selection-diverges-wrong-error-class-invalidparameter.md. This is the remaining, unowned cluster.

Cluster: service=kafka|DescribeTopic|status=200->200|keys=$.configs
  fixture kafka-provisioned-topic-admin-lifecycle, steps task#8 and task#12 (affected_count 2)
  status: expected 200, got 200 (shape and status correct)
  $.configs: value_mismatch — expected vs actual Base64 strings differ.

Decoding the recorded (expected) Base64 gives a compact key-sorted JSON object of 36 string entries:
  {"cleanup.policy":"delete","compression.gzip.level":"-1","compression.lz4.level":"9","compression.type":"producer","compression.zstd.level":"3","delete.retention.ms":"86400000","file.delete.delay.ms":"60000","flush.messages":"9223372036854775807","flush.ms":"9223372036854775807","follower.replication.throttled.replicas":"","index.interval.bytes":"4096","leader.replication.throttled.replicas":"","local.retention.bytes":"-2","local.retention.ms":"-2","max.compaction.lag.ms":"9223372036854775807","max.decompressed.message.bytes":"2147483639","max.message.bytes":"1048588","message.downconversion.enable":"true","message.format.version":"3.0-IV1","message.timestamp.after.max.ms":"9223372036854775807","message.timestamp.before.max.ms":"9223372036854775807","message.timestamp.difference.max.ms":"9223372036854775807","message.timestamp.type":"CreateTime","min.cleanable.dirty.ratio":"0.5","min.compaction.lag.ms":"0","min.insync.replicas":"1","preallocate":"false","remote.log.msk.disable.policy":"None","remote.storage.enable":"false","retention.bytes":"-1","retention.ms":"7200000","segment.bytes":"1073741824","segment.index.bytes":"10485760","segment.jitter.ms":"0","segment.ms":"604800000","unclean.leader.election.enable":"true"}

The emulator's answer is built from services/service-com-amazonaws-kafka-kafka/src/state/broker_plane/topic_config.rs TOPIC_CONFIG_DEFAULTS (lines 46-97), rendered by services/service-com-amazonaws-kafka-kafka/src/state/broker_plane.rs encoded_topic_configuration (around line 1553) and returned by services/service-com-amazonaws-kafka-kafka/src/ops/describe_topic.rs (configs member, around line 259). That table matches the recording key-for-key and value-for-value EXCEPT:
  max.decompressed.message.bytes : recorded "2147483639" vs table "2147483647" (topic_config.rs line 66)
  remote.log.msk.disable.policy  : recorded "None"       vs table "Retain"     (topic_config.rs line 86)
`retention.ms` "7200000" in the recording is the value this fixture's topic sets through its own Configs, not a default, and the emulator layers submitted entries over the defaults correctly — so it is not part of the requirement.

Requirement vs per-run values: the requirement is the key set, the JSON/Base64 rendering (compact, keys sorted) and each unset key's default VALUE. Generated cluster and topic names, ARNs, account id, uuids, hosts and request ids in these fixtures are per-run and are not requirements; neither is the topic's own submitted retention.ms.

## Steps to Reproduce
1. Boot the emulator and create a provisioned MSK cluster, then CreateTopic on it with a Configs blob that sets only a couple of entries (the fixture sets retention.ms to 7200000).
2. GET /v1/clusters/<clusterArn>/topics/<topicName> (DescribeTopic) and Base64-decode the `configs` member of the 200 response.
3. Expect the unset keys at the broker defaults, including "max.decompressed.message.bytes":"2147483639" and "remote.log.msk.disable.policy":"None"; observe "2147483647" and "Retain" instead, which makes the whole Base64 string differ.
4. Re-replay kafka-provisioned-topic-admin-lifecycle#task#8 and kafka-provisioned-topic-admin-lifecycle#task#12 to confirm the fix.
