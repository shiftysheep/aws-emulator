Issue-Source: trace-sweep-divergence
Issue-Trace: synthetics-group-name-length-bounds
Issue-Step: task#3
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: synthetics-group-name-length-bounds
Issue-Shape-Id: com.amazonaws.synthetics#Synthetics
Issue-Key: synthetics|CreateGroup|2xx->2xx|$.Group.CreatedTime
Issue-Key: synthetics|CreateGroup|2xx->2xx|$.Group.LastModifiedTime
Issue-Key: synthetics|GetGroup|2xx->2xx|$.Group.CreatedTime
Issue-Key: synthetics|GetGroup|2xx->2xx|$.Group.LastModifiedTime
Issue-Finder-Service: com.amazonaws.synthetics#Synthetics
Issue-Trace-Services: com.amazonaws.synthetics#Synthetics
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# Synthetics Group CreatedTime and LastModifiedTime carry sub-millisecond precision

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGroup

## Description
The Group timestamps the emulator serializes do not have the shape AWS's do; the same defect shows on the create path and on the read-back path.

Cause 1 of 2 - CreateGroup response Group.CreatedTime / Group.LastModifiedTime.
AWS: Smithy: CreateGroup output Group (com.amazonaws.synthetics#Group) with members CreatedTime and LastModifiedTime, both targeting Timestamp; the service uses restJson1, whose default timestamp encoding is epoch-seconds. Beyond the type the model says nothing about precision, so: recorded behavior only - the recording asserts a shape class for these two fields (the corpus does not pin their value, since a creation time differs every run) and the emulator's value does not satisfy it. The recorded shape is an epoch-seconds number of AWS's precision; the emulator emits a raw floating-point clock reading with seven fractional digits. Hypothesis: AWS emits these epoch-seconds timestamps with at most millisecond precision (three fractional digits), which is what the asserted shape encodes.
Emulator: both members are emitted as the unrounded process clock, e.g. 1798558020.2319145 (seven fractional digits), identical in both members.
Why: a client that formats or round-trips the value, or that asserts the field matches the shape AWS returns, sees a number of a different precision class than any real response; the exact instant is a per-run value and is not the complaint.
Fix: the Group response serializer / the timestamp written into group state in the synthetics service crate - round the epoch-seconds value to AWS's precision before serializing.
Traces: synthetics-group-name-length-bounds#task#3.

Cause 2 of 2 - GetGroup response Group.CreatedTime / Group.LastModifiedTime.
AWS: Smithy: GetGroup output Group, same two Timestamp members; same recorded shape assertion as cause 1.
Emulator: returns the same unrounded stored value on read-back, so the defect is not confined to the create response - it is in the stored/serialized representation.
Why: as cause 1, and it persists across every read of the group.
Fix: as cause 1 - fixing the value at the point it is stored fixes both paths; the serializer must not widen it again.
Traces: synthetics-group-name-length-bounds#task#4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 2 mismatch clusters (both status 200 -> 200):

1) synthetics-group-name-length-bounds#task#3 (CreateGroup)
   $.Group.CreatedTime: expected '<shaped-not-asserted>', got 1798558020.2319145
   $.Group.LastModifiedTime: expected '<shaped-not-asserted>', got 1798558020.2319145

2) synthetics-group-name-length-bounds#task#4 (GetGroup)
   $.Group.CreatedTime: expected '<shaped-not-asserted>', got 1798558020.2319145
   $.Group.LastModifiedTime: expected '<shaped-not-asserted>', got 1798558020.2319145

The recorded expectation is a shape assertion, not the literal instant: the value above is this run's clock and is NOT the requirement. What diverges is its precision class - seven fractional digits of epoch seconds where the recording's shape admits AWS's precision.

Model evidence (services/service-com-amazonaws-synthetics-synthetics/smithy-model/com-amazonaws-synthetics-synthetics.json): Group.CreatedTime and Group.LastModifiedTime target Timestamp; restJson1 default encoding is epoch-seconds.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. POST /group with a valid Name and inspect Group.CreatedTime / Group.LastModifiedTime in the 200 response: both are a raw float with seven fractional digits.
3. GET /group/<that group> and inspect the same two members: the same unrounded value is served back.
