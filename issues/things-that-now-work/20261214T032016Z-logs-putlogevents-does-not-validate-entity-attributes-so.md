Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.deep-logs-2-logcmk-malformed-entity-rejected-events-kept
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.deep-logs-2-logcmk-malformed-entity-rejected-events-kept|run#18|AssertionError|assert got == want, (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 25c0b49c2726aa6cb7ddae79f8421ff3a85e20fb

# logs: PutLogEvents does not validate entity.attributes, so an entity with an unsupported attribute value is accepted with no rejectedEntityInfo instead of errorType InvalidAttributes

> _Note: this issue was identified against the code base at commit `25c0b49c2726aa6cb7ddae79f8421ff3a85e20fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLogEvents

## Description
One net-new root cause in the CloudWatch Logs data plane, grounded in one failing behavioral check.

Cause 1 of 1: PutLogEvents never classifies a malformed entity.attributes map, so the entity is silently accepted and the response omits rejectedEntityInfo.

AWS: Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328): PutLogEvents.entity -> Entity, whose members are keyAttributes -> EntityKeyAttributes (map, @length 2..4, documented "There are five allowed attributes (key names): Type, ResourceType, Identifier, Name, and Environment") and attributes -> EntityAttributes (map, @length 0..10, key EntityAttributesKey @length 1..256, value EntityAttributesValue @length 1..512). PutLogEventsResponse.rejectedEntityInfo -> RejectedEntityInfo, whose @required member errorType -> EntityRejectionErrorType has values InvalidEntity, InvalidTypeValue, InvalidKeyAttributes, InvalidAttributes, EntitySizeTooLarge, UnsupportedLogGroupType, MissingRequiredFields. A malformed entity is NOT a refusal: the call still returns HTTP 200 and still ingests the batch, and the entity fault is reported in-band as rejectedEntityInfo.errorType, one value per fault class. When the non-identifying `attributes` map carries a value the service does not recognise for that key (recorded behavior: keyAttributes {Type: Service, Name: <service>, Environment: <env>} with attributes {PlatformType: "NotAPlatform"} — PlatformType is a service-recognised attribute key whose value must be one of the platform values the service knows), the entity is rejected with errorType "InvalidAttributes" (PascalCase on the wire, as modelled) while rejectedLogEventsInfo is absent and every event of the batch stays readable through GetLogEvents in submission order. The sibling classes on the same operation are reported the same way: a keyAttributes Type outside the known set gives InvalidTypeValue and keyAttributes missing the required identifying keys gives MissingRequiredFields.

Emulator: the keyAttributes half is classified correctly — in the same check the Type=Bogus case returned InvalidTypeValue and the {Foo, Bar} case returned MissingRequiredFields, and the valid control returned no rejectedEntityInfo. The attributes half is not classified at all: for the entity carrying attributes {PlatformType: "NotAPlatform"} the response carries no rejectedEntityInfo member whatsoever (rejectedEntityInfo=None, so rejectedEntityInfo.errorType=None), i.e. the malformed entity is reported as accepted.

Why: rejectedEntityInfo is the only signal a producer has that its entity metadata was dropped — the call succeeds either way, so a client that writes entity-tagged telemetry (CloudWatch Application Signals, the agent, any SDK caller doing PutLogEvents(entity=...)) reads "accepted" for an entity the service discarded. Its telemetry is then silently unlinked from the entity it claims to belong to, and client-side validation or retry logic keyed on errorType == "InvalidAttributes" never fires, while callers that distinguish the fault classes cannot tell an unsupported attribute value from a well-formed entity.

Fix: the PutLogEvents handler's entity validation — the classifier that decides RejectedEntityInfo.errorType. It covers the keyAttributes classes (InvalidTypeValue, MissingRequiredFields, InvalidKeyAttributes) but has no branch for the `attributes` map, so EntityRejectionErrorType::InvalidAttributes is never produced; the batch must continue to be ingested and rejectedLogEventsInfo must stay absent for this class. Note the FIXED issue 20261207T162706Z-logs-3-net-new-causes-a-live-tail.md, which added the InvalidKeyAttributes classification and the accepted-entity attachment for this same operation: this is the remaining, unclassified `attributes` fault class, not a regression of that fix (the earlier keyAttributes cases of this check pass).

Traces: logs.deep-logs-2-logcmk-malformed-entity-rejected-events-kept (the three preceding cases of the same check — valid, bad-type, no-required-keys — pass, so the divergence is isolated to the attributes class).

## Evidence
Check logs.deep-logs-2-logcmk-malformed-entity-rejected-events-kept [mismatch]

  Expected (AWS): PutLogEvents(logGroupName=<CMK-encrypted group>, logStreamName=s1, logEvents=[2 events], entity={'keyAttributes': {'Type': 'Service', 'Name': <service>, 'Environment': <env>}, 'attributes': {'PlatformType': 'NotAPlatform'}}) returns HTTP 200 with rejectedEntityInfo={'errorType': 'InvalidAttributes'}, no rejectedLogEventsInfo, and all events of the batch readable afterwards in order.

  Actual (emulator): HTTP 200 with no rejectedEntityInfo member at all.
  check_logs_deep_logs_2_logcmk_malformed_entity_rejected_events_kept.py, line 66:
    AssertionError: bad-attribute: rejectedEntityInfo.errorType=None, expected 'InvalidAttributes' (full rejectedEntityInfo=None)

  Same check, earlier cases that PASSED against the emulator (so the defect is scoped to entity.attributes):
    - entity.keyAttributes {Type: 'Service', Name: <service>, Environment: <env>}  -> no rejectedEntityInfo (correct)
    - entity.keyAttributes {Type: 'Bogus', Name: <service>}                        -> errorType 'InvalidTypeValue' (correct)
    - entity.keyAttributes {Foo: 'a', Bar: 'b'}                                    -> errorType 'MissingRequiredFields' (correct)

  Not asserted (never reached, the check stopped at the failing case): that the batch sent with the rejected attributes entity is still ingested and read back in order, and that rejectedLogEventsInfo is absent for it.

  Model citation: EntityRejectionErrorType values = [InvalidEntity, InvalidTypeValue, InvalidKeyAttributes, InvalidAttributes, EntitySizeTooLarge, UnsupportedLogGroupType, MissingRequiredFields]; RejectedEntityInfo.errorType is @required; Entity.attributes -> EntityAttributes @length 0..10.

  Message-rule note: this divergence is a MISSING response member on a 200, not a refusal — there is no HTTP status, error code or error message to compare. The required value is the fixed enum token 'InvalidAttributes'; nothing in it is per-run.

## Steps to Reproduce
Replay the behavioral suite and re-run the check logs.deep-logs-2-logcmk-malformed-entity-rejected-events-kept under the `logs` service.

Manually:
1. CreateKey (kms) with a key policy granting logs.<region>.amazonaws.com kms:Encrypt*/Decrypt*/ReEncrypt*/GenerateDataKey*/Describe*.
2. CreateLogGroup <group>; CreateLogStream <group>/s1; AssociateKmsKey(logGroupName=<group>, kmsKeyId=<key ARN>); poll DescribeLogGroups until kmsKeyId reflects the key.
3. PutLogEvents(logGroupName=<group>, logStreamName=s1, logEvents=[2 events], entity={'keyAttributes': {'Type': 'Service', 'Name': <service>, 'Environment': 'sim2real'}}) — expect no rejectedEntityInfo.
4. Repeat with entity.keyAttributes {'Type': 'Bogus', 'Name': <service>} — expect rejectedEntityInfo.errorType 'InvalidTypeValue'; and with {'Foo': 'a', 'Bar': 'b'} — expect 'MissingRequiredFields'. Both already hold.
5. Repeat with entity={'keyAttributes': {'Type': 'Service', 'Name': <service>, 'Environment': 'sim2real'}, 'attributes': {'PlatformType': 'NotAPlatform'}} — expect HTTP 200 with rejectedEntityInfo={'errorType': 'InvalidAttributes'} and no rejectedLogEventsInfo. Observed: no rejectedEntityInfo member.
6. GetLogEvents(<group>, s1, startFromHead=True) — every event written in steps 3-5 must be readable, in submission order; a rejected entity must not drop its batch.
