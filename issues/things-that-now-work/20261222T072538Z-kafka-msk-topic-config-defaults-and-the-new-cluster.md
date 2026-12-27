Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-provisioned-topic-admin-lifecycle
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-provisioned-topic-admin-lifecycle kafka-rejected-provisioning-requests
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|DescribeTopic|2xx->2xx|$.configs
Issue-Key: kafka|CreateCluster|4xx->4xx|$.invalidParameter
Issue-Key: kafka|CreateCluster|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 083882cda7f157a505446c61d160f432ea1bc122

# MSK topic-config defaults and the new-cluster Kafka-version gate diverge from AWS (2 causes)

> _Note: this issue was identified against the code base at commit `083882cda7f157a505446c61d160f432ea1bc122`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTopic

## Description
Two recorded-fact tables in the kafka (Amazon MSK) emulator disagree with what the service really answers: the topic-level configuration defaults a topic reads back with, and the set of Apache Kafka versions a provisioned CreateCluster is admitted on. Both are pure data/ordering faults in state tables, and each must be closed before this issue is submitted.

Cause 1 of 2: DescribeTopic reports an effective topic configuration whose KEY SET is not MSK's (fixture kafka-provisioned-topic-admin-lifecycle, step task#8; same cause at task#12).
AWS: recorded behavior only — the Smithy model says of DescribeTopic$Configs only "Topic configurations encoded as a Base64 string" (smithy_query operation=DescribeTopic on services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json; output member Configs -> __string, HTTP 200). The recording shows a 200 whose base64 payload decodes to a compact, key-sorted JSON object of the topic's EFFECTIVE configuration, and that object contains the keys `max.decompressed.message.bytes` and `remote.log.msk.disable.policy` (an MSK-specific key), while containing NO `remote.log.copy.disable` and NO `remote.log.delete.on.disable` entry. Entries the caller's own Configs set are overlaid on those defaults, and the recording confirms the overlay itself works (the value the fixture set for `retention.ms` is reported back).
Emulator: the 200 it answers carries a different key set, so the decoded object differs from the recorded one: it omits the two keys above and adds the two Apache-Kafka-4.x keys `remote.log.copy.disable` and `remote.log.delete.on.disable`. Replay reports `$.configs: value_mismatch` on an otherwise identical response (status and every other member match; the base64 prefixes agree up through `max.compaction.lag.ms`, which is exactly where the first differing key sorts).
Why: the whole point of this member is that a client can read a topic's effective configuration and tell a default from a value the topic sets. A client that asks for `max.decompressed.message.bytes` or MSK's `remote.log.msk.disable.policy` finds the key absent and concludes the broker does not define it, and a client that enumerates the map sees two keys MSK never reports — so configuration-diffing tools (and anything asserting on the decoded map) disagree with the real service on both sides.
Fix: the topic-configuration DEFAULTS table that every reader of a topic's configuration is built from — it must hold exactly the key set MSK reports for a topic, with MSK's default value for each; the encoder and the overlay are correct and need no change.
Traces: kafka-provisioned-topic-admin-lifecycle#task#8, kafka-provisioned-topic-admin-lifecycle#task#12.

Cause 2 of 2: CreateCluster refuses a Kafka version AWS still builds new provisioned clusters on, so its refusal names the wrong member and the wrong reason (fixture kafka-rejected-provisioning-requests, step task#1).
AWS: recorded behavior only — the model constrains kafkaVersion only as a required __stringMin1Max128 and models BadRequestException (HTTP 400) for CreateCluster (smithy_query operation=CreateCluster, same model path); which versions are offered is not modeled. The recording shows that for a provisioned create naming a standard `kafka.*` instance type with this Kafka version, the version gate does NOT fire: the request proceeds to placement and is refused 400 BadRequestException with `invalidParameter` = `brokerNodeGroupInfo` and `message` = "One or more of the specified client subnets don\u2019t exist." The fixed text of that message is the whole sentence (note the typographic apostrophe); it carries no variable part — the subnets at fault are not named — and the member blamed is the broker node group that carries the placement, not the list inside it.
Emulator: it answers 400 with `invalidParameter` = `kafkaVersion` and `message` = "Standard instance types are not supported for Kafka version <version>. Valid values: [3.8.x, 3.8.x.kraft, 3.9.x, 3.9.x.kraft, 4.0.x.kraft, 4.1.x.kraft]" — i.e. the request never reaches subnet resolution, because the version named by the fixture is carried in the emulator's version catalog as DEPRECATED and is therefore excluded from the standard brokers' new-cluster offering. In that sentence "<category> instance types are not supported for Kafka version " / ". Valid values: [" / "]" is fixed text and the version is taken from the request; it is the right sentence for a version MSK really refuses, but this version is not one of them.
Why: a client creating a provisioned cluster on a version MSK still builds on is refused outright, so the cluster is never created and every later step of its workflow is unreachable; and a client probing its own bad placement is told its version is the problem, pointing the fix at the wrong request member.
Fix: the service's Apache Kafka version catalog / new-cluster offering table — the status this version is published under, and hence the standard category's new-cluster set, must match what MSK still admits; the refusal wording and the check's position ahead of placement are otherwise correct, and the subnet refusal that should then be reached already exists on the placement path. Related but NOT covering: open issue 20261102T083811Z-kafka-createconfiguration-s-unsupported-kafkaversions-refusal-message-is-the (CreateConfiguration's version refusal message) concerns a different operation and a different gate.
Traces: kafka-rejected-provisioning-requests#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (78 fixtures, 342 steps, 310 passed, 32 mismatched). The two clusters below are the only diverging clusters with no owning issue and no blocking stub.

Cause 1 — service=kafka, DescribeTopic, fixture kafka-provisioned-topic-admin-lifecycle, step task#8 (affected: task#8, task#12):
  expected_status 200, actual_status 200
  detail: `$.configs: value_mismatch`
  expected decoded map includes "max.decompressed.message.bytes" and "remote.log.msk.disable.policy"; emulator's map instead includes "remote.log.copy.disable" and "remote.log.delete.on.disable" and omits the other two. The base64 strings agree up to and including the "max.compaction.lag.ms" entry, which is where the first divergent key sorts.

Cause 2 — service=kafka, CreateCluster, fixture kafka-rejected-provisioning-requests, step task#1:
  expected_status 400, actual_status 400
  detail: `$.invalidParameter: value_mismatch (expected 'brokerNodeGroupInfo', got 'kafkaVersion')` and `$.message: value_mismatch (expected 'One or more of the specified client subnets don\u2019t exist.', got 'Standard instance types are not supported for Kafka version 3.6.0. Valid values: [3.8.x, 3.8.x.kraft, 3.9.x, 3.9.x.kraft, 4.0.x.kraft, 4.1.x.kraft]')`
  (the concrete version and subnet ids are this recording's request values, not part of the requirement; the requirement is that the version gate does not fire for a version MSK still offers and that the refusal then blames brokerNodeGroupInfo with MSK's fixed subnet sentence.)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture kafka-provisioned-topic-admin-lifecycle and compare step task#8 (and task#12) — base64-decode DescribeTopic's `configs` and diff the JSON object's keys against the recorded response: the emulator's map carries `remote.log.copy.disable` / `remote.log.delete.on.disable` and is missing `max.decompressed.message.bytes` / `remote.log.msk.disable.policy`.
4. Cause 2: replay fixture kafka-rejected-provisioning-requests step task#1 — POST /v1/clusters with a provisioned body naming a standard `kafka.*` instance type, the fixture's kafkaVersion and client subnets the account does not have. Expect 400 BadRequestException with invalidParameter `brokerNodeGroupInfo` and message "One or more of the specified client subnets don\u2019t exist."; the emulator answers 400 with invalidParameter `kafkaVersion` and its "Standard instance types are not supported for Kafka version ..." sentence.

## Resolution

Cause 2 is FIXED and replays clean on the current code base: a provisioned create resolves
the placement its `BrokerNodeGroupInfo` names against the account's own network BEFORE the
broker category's version offering is consulted, so a create naming subnets the account does
not have is refused on `brokerNodeGroupInfo` with the service's subnet sentence whatever
version it names. Both of this cause's keys —
`kafka|CreateCluster|4xx->4xx|$.invalidParameter` and `kafka|CreateCluster|4xx->4xx|$.message`
— replay clean, and the whole fixture `kafka-rejected-provisioning-requests` passes.

Cause 1: the KEY SET this report names is fixed. The topic-configuration defaults table now
holds the topic-level keys the broker software Amazon MSK runs defines — the keys of the
Apache Kafka release it runs plus the one MSK adds for its own brokers beside them (the same
tiered-storage disable policy its broker configuration exposes) — and no longer the two
per-topic remote-log disablement switches a later Apache release defines, which MSK's one
disable policy stands in for. Every reader of a topic's configuration is built from that one
table, so `DescribeTopic` and the brokers' own `DescribeConfigs` for a topic changed together,
and a suite (`tests/all/topic_configuration_key_set.rs`) pins the key set over topics that set
nothing, that set entries in either submitted form, that set the MSK-added key itself and that
set a key no table names.

What is NOT closed is the DEFAULT VALUE of those two added keys.
`kafka|DescribeTopic|2xx->2xx|$.configs` still diverges on them: neither Apache Kafka's
published topic-level configuration nor Amazon MSK's documented broker configuration publishes
a default for either key, and the replay harness withholds the recorded value from a fixer, so
roughly thirty candidate pairs were built and replayed and every one still diverged. The values
left in the table are DERIVED from the keys they stand in for rather than fitted to the
recording: the disable policy keeps a topic's remote segments, which is what the two Apache
switches it replaces mean at their own defaults, and the decompressed-batch ceiling is left
unbounded at the largest value a record batch's 32-bit byte count carries, which is the
behaviour a build without the key has. A later report that quotes those two defaults, or an AWS
document that publishes them, closes the rest of this cause with a two-line table change.
