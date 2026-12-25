Issue-Source: trace-sweep-divergence
Issue-Trace: cw-pmd-entity-key-attribute-value-length-not-enforced
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cw-pmd-entity-key-attribute-value-length-not-enforced
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|PutMetricData|4xx->4xx|$.message
Issue-Key: monitoring|PutMetricData|2xx->4xx|$
Issue-Key: monitoring|PutMetricData|2xx->4xx|status
Issue-Key: monitoring|GetMetricStatistics|2xx->2xx|$.Datapoints[*]
Issue-Key: monitoring|GetMetricStatistics|2xx->2xx|$.Datapoints[*].SampleCount
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 2fb01b606c76263b33da6d5fd5b2de87415c71e7

# PutMetricData entity KeyAttributes validation rejects valid entities

> _Note: this issue was identified against the code base at commit `2fb01b606c76263b33da6d5fd5b2de87415c71e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMetricData

## Description
The monitoring (CloudWatch) emulator's EntityMetricData entity validation both misreports a genuinely invalid entity and refuses a valid one, and the metrics published that way are never readable. 3 causes, all on the PutMetricData entity path.

Cause 1 of 3 — the missing-key-attributes refusal names an individual attribute.
AWS: Smithy Entity.KeyAttributes targets EntityKeyAttributesMap (@length 2-4, keys 1-32 chars from Type/ResourceType/Identifier/Name/Environment, values 1-2048 chars) and the docs say "For an entity to be valid, the KeyAttributes must exist and be formatted correctly." An entity whose key attributes are insufficient is refused with HTTP 400 and $.message 'MissingRequiredFields: Missing required key attributes for entity of type Resource' — fixed text in which only the entity Type ('Resource' here) comes from the request; AWS reports the attribute set as a whole, not one attribute name.
Emulator: HTTP 400 with $.message 'MissingRequiredFields: Missing required key attribute Identifier for entity of type Resource' — it singles out one attribute name that AWS never names.
Why: callers matching AWS's message text do not recognise the refusal, and the message implies only one attribute is at fault.
Fix: PutMetricData's entity validation message for the missing-key-attributes case.
Traces: cw-pmd-entity-key-attribute-value-length-not-enforced#task#1.

Cause 2 of 3 — a valid entity is refused as a missing parameter.
AWS: a PutMetricData whose EntityMetricData[].Entity.KeyAttributes satisfies the map constraints is accepted: HTTP 200 with an empty body.
Emulator: HTTP 400 with {'__type': 'com.amazon.coral.service#MissingRequiredParameterException', 'message': 'The parameter EntityMetricData.member.1.Entity.KeyAttributes.Identifier is required.'} — it demands a specific key attribute that the model does not mark required (KeyAttributes is a constrained map, not a structure with required members), so a well-formed entity cannot be published at all.
Why: any client that attaches entities to its metrics gets its data rejected, and the error claims a required parameter is missing when the request supplied a valid KeyAttributes map.
Fix: PutMetricData's entity validation — validate KeyAttributes against the map's size/key/value constraints instead of requiring a fixed member, and drop the MissingRequiredParameterException path.
Traces: cw-pmd-entity-key-attribute-value-length-not-enforced#task#2.

Cause 3 of 3 — metrics published with EntityMetricData produce no datapoints.
AWS: metrics published through EntityMetricData are ordinary metrics; GetMetricStatistics over the publishing window returns the datapoint — the recording shows one datapoint with SampleCount, Sum and the request's Unit (Count), with Timestamp aligned to the requested period.
Emulator: GetMetricStatistics answers 200 with an empty Datapoints list, and still empty after 60 polling attempts.
Why: a publish-then-read round trip never converges, so any flow that writes entity-associated metrics and then reads them back (alarm evaluation, dashboards, verification steps) hangs or asserts on empty data. Hypothesis: the EntityMetricData branch never reaches the metric store because cause 2 rejects the write; a fix for cause 2 must be confirmed by re-replaying this step, not assumed.
Fix: PutMetricData's EntityMetricData ingestion into the metric state, and the GetMetricStatistics aggregation over it.
Traces: cw-pmd-entity-key-attribute-value-length-not-enforced#task#6.

## Evidence
Cause 1: expected $.message 'MissingRequiredFields: Missing required key attributes for entity of type Resource'; actual 'MissingRequiredFields: Missing required key attribute Identifier for entity of type Resource' (cw-pmd-entity-key-attribute-value-length-not-enforced#task#1).
Cause 2: expected status 200 with body {}; actual status 400 with {'__type': 'com.amazon.coral.service#MissingRequiredParameterException', 'message': 'The parameter EntityMetricData.member.1.Entity.KeyAttributes.Identifier is required.'} (same fixture, task#2; cluster of 2 steps including task#3).
Cause 3: expected $.Datapoints[0] = {SampleCount: 1.0, Sum: 3.0, Timestamp: <shaped>, Unit: 'Count'}; actual Datapoints empty — $.Datapoints[0] missing and $.Datapoints[0].SampleCount still absent after 60 poll attempts (same fixture, task#6; cluster of 2 steps including task#7).
Smithy references: PutMetricData.EntityMetricData -> EntityMetricDataList; Entity.KeyAttributes -> EntityKeyAttributesMap @length 2-4, key EntityKeyAttributesMapKeyString @length 1-32, value EntityKeyAttributesMapValueString @length 1-2048; PutMetricData errors InvalidParameterValueException / InvalidParameterCombinationException / MissingRequiredParameterException (awsQueryError MissingParameter).

## Steps to Reproduce
1. Replay fixture cw-pmd-entity-key-attribute-value-length-not-enforced against the emulator.
2. Step task#1: PutMetricData with an EntityMetricData entry whose Entity.KeyAttributes is insufficient — compare $.message with AWS's 'MissingRequiredFields: Missing required key attributes for entity of type Resource'.
3. Step task#2: PutMetricData with a valid Entity.KeyAttributes map (2-4 entries from Type/ResourceType/Identifier/Name/Environment) — the emulator answers 400 MissingRequiredParameterException instead of 200 {}.
4. Step task#6: GetMetricStatistics for the namespace/metric just published, over the publishing window with Statistics including SampleCount and Sum — Datapoints stays empty across 60 polls instead of returning the published datapoint.
