Issue-Source: trace-sweep-divergence
Issue-Trace: iottwinmaker-component-type-default-expression-length
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iottwinmaker-component-type-default-expression-length iottwinmaker-component-type-default-string-value-keeps-line-feed iottwinmaker-component-type-property-group-member-name-length-bound iottwinmaker-component-type-property-group-name-pattern
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker|CreateComponentType|2xx->2xx|$.creationDateTime
Issue-Key: iottwinmaker|GetComponentType|2xx->2xx|$.creationDateTime
Issue-Key: iottwinmaker|GetComponentType|2xx->2xx|$.updateDateTime
Issue-Key: iottwinmaker|GetComponentType|2xx->2xx|$.propertyGroups.motor_readings-1
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: 59850daf0f90a7297b0337875567d5806143e6c4

# iottwinmaker component-type responses: sub-millisecond timestamps and missing propertyGroups

> _Note: this issue was identified against the code base at commit `59850daf0f90a7297b0337875567d5806143e6c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetComponentType

## Description
Three net-new causes, all on the iottwinmaker component-type read/write path, all status-matching (200 -> 200) body divergences. Causes 1 and 2 are the component-type operations' share of the Timestamp rendering fault; cause 3 is a GetComponentType response that drops a propertyGroups entry. Two open iottwinmaker issues are adjacent but do NOT cover these clusters, and the replay report confirms neither owns them: 20261229T213846Z-iottwinmaker-response-timestamps-are-serialized-at-sub-millisecond.md enumerates CreateEntity / GetEntity / UpdateEntity / ListEntities / GetScene and does not reach CreateComponentType or GetComponentType, and 20261229T213846Z-iottwinmaker-skips-map-key-length-and-pattern-validation.md covers the missing 400/404/409 refusals on the component-type fixture but not the propertyGroups projection in the read-back. Fixing those two does not close these three; each must be re-replayed.

=== Cause 1 of 3: CreateComponentType response creationDateTime is rendered at sub-millisecond precision ===
AWS: Smithy (services/service-com-amazonaws-iottwinmaker-awsiottwinmaker): CreateComponentType output member creationDateTime targets com.amazonaws.iottwinmaker#Timestamp, @required, a plain `timestamp` with NO @timestampFormat trait, so the restJson1 default (epoch seconds as a JSON number) applies; the shape's documentation reads "supports epoch seconds value". Recorded behavior only: the recording renders epoch seconds at millisecond resolution -- a JSON number with at most three fractional digits. The replay harness asserts the SHAPE of this member and not its clock reading (it reports it as '<shaped-not-asserted>'), so this is not a per-run clock difference; it is the rendering of the number.
Emulator: emits the backing clock float at full precision, six or more fractional digits (the recorded run shows 1798641527.632552), i.e. sub-microsecond resolution the service never reports. Status 200 and every other response member match.
Why: a client that round-trips the value -- caching it, re-sending it in a filter, string-comparing or hashing the serialized body, or formatting it for display -- sees a resolution AWS never emits, so strict SDK/fixture comparisons diverge on every CreateComponentType call.
Fix: the iottwinmaker crate's response serializer for the Timestamp shape (the shared epoch-seconds encoder), reached from the CreateComponentType handler -- round/truncate to millisecond resolution before emitting. This is the same encoder the open timestamp issue names; that issue's causes just never reach the component-type handlers.
Traces: iottwinmaker-component-type-default-expression-length#task#7 (cluster also covers iottwinmaker-component-type-default-string-value-keeps-line-feed#task#5 and #task#7 and iottwinmaker-component-type-property-group-member-name-length-bound#task#5).

=== Cause 2 of 3: GetComponentType response creationDateTime and updateDateTime are rendered at sub-millisecond precision ===
AWS: Smithy: GetComponentType output members creationDateTime and updateDateTime both target com.amazonaws.iottwinmaker#Timestamp and are both @required; same default epoch-seconds restJson1 encoding as cause 1. Recorded behavior only: both members are epoch seconds at millisecond resolution (<= 3 fractional digits), asserted by shape and not by value.
Emulator: emits both at the full float precision of its clock (recorded run: 1798641527.632552 for both members).
Why: identical to cause 1, on the read path a client uses to poll for ACTIVE state and to compare a cached component type against the service.
Fix: same shared Timestamp encoder, reached from the GetComponentType handler's response serializer.
Traces: iottwinmaker-component-type-default-expression-length#task#8 (cluster also covers iottwinmaker-component-type-default-string-value-keeps-line-feed#task#6 and #task#8 and iottwinmaker-component-type-property-group-member-name-length-bound#task#6).

=== Cause 3 of 3: GetComponentType omits the propertyGroups entry that was created under a legal key ===
AWS: Smithy: GetComponentType output member propertyGroups targets PropertyGroupsResponse, a map keyed by com.amazonaws.iottwinmaker#Name (@length 1..256, @pattern "^[a-zA-Z_\\-0-9]+$"), each value a PropertyGroupResponse carrying groupType, propertyNames and isInherited. Recorded behavior: after a CreateComponentType that declares a property group under a legal key, GetComponentType returns that key with groupType as declared, the declared propertyNames, and isInherited false for a group defined locally on this component type.
Emulator: returns 200 with no entry for the legally keyed property group at all -- the key is absent from $.propertyGroups -- while the illegal-key group that the emulator wrongly accepted earlier in the fixture occupies the component type instead. Alongside it, the same response's creationDateTime/updateDateTime show the cause 1/2 precision fault.
Why: a client that declares a property group and reads the component type back cannot see it, so property-group driven reads (tabular queries, UI grouping, any code that enumerates $.propertyGroups) behave as if the group was never declared, even though the create returned success. The resource the emulator serves is permanently a different resource from the one the recording created.
Fix: the GetComponentType handler's propertyGroups projection and the component-type state it reads from -- the stored property groups must be keyed and returned as declared by the accepted CreateComponentType, including isInherited false for locally defined groups. Hypothesis: the surviving object here is the one created by the request the map-key validation issue says should have been refused, so landing that refusal is a prerequisite, but this projection must be re-replayed on its own because the open map-key issue does not name this step.
Traces: iottwinmaker-component-type-property-group-name-pattern#task#8.

The workspace ids, component-type ids, group key spellings and clock readings quoted above are per-recording values filling the templates; the requirements are the 200 status, the millisecond-resolution epoch-seconds encoding of every Timestamp member, and the presence of the declared propertyGroups entry with its groupType, propertyNames and isInherited false.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator: 298 steps, 254 passed, 44 mismatched, score 85.2%, emulator_up true, bootstrap_signal false. Of 28 divergence clusters, 25 carry a non-empty owned_by; these three carry owned_by [] and stub_path "".

Cause 1 -- iottwinmaker-component-type-default-expression-length#task#7 (CreateComponentType), expected 200 / actual 200, affected_count 4:
  $.creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798641527.632552)
  divergence_key: service=iottwinmaker|CreateComponentType|status=200->200|keys=$.creationDateTime
  affected: iottwinmaker-component-type-default-expression-length#task#7, iottwinmaker-component-type-default-string-value-keeps-line-feed#task#5, iottwinmaker-component-type-default-string-value-keeps-line-feed#task#7, iottwinmaker-component-type-property-group-member-name-length-bound#task#5

Cause 2 -- iottwinmaker-component-type-default-expression-length#task#8 (GetComponentType), expected 200 / actual 200, affected_count 4:
  $.creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798641527.632552)
  $.updateDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798641527.632552)
  divergence_key: service=iottwinmaker|GetComponentType|status=200->200|keys=$.creationDateTime,$.updateDateTime
  affected: iottwinmaker-component-type-default-expression-length#task#8, iottwinmaker-component-type-default-string-value-keeps-line-feed#task#6, iottwinmaker-component-type-default-string-value-keeps-line-feed#task#8, iottwinmaker-component-type-property-group-member-name-length-bound#task#6

Expected per the recording for causes 1 and 2: an epoch-seconds JSON number at millisecond resolution (<= 3 fractional digits). Actual: six fractional digits. The harness asserts the shape of these members and not their value, so the divergence is the precision, not the clock reading.

Cause 3 -- iottwinmaker-component-type-property-group-name-pattern#task#8 (GetComponentType), expected 200 / actual 200, affected_count 1:
  $.propertyGroups.motor_readings-1: missing (expected {'groupType': 'TABULAR', 'isInherited': False, 'propertyNames': ['Temp', 'Speed']}, got None)
  $.creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798641349.1378863)
  $.updateDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798641349.1378863)
  divergence_key: service=iottwinmaker|GetComponentType|status=200->200|keys=$.creationDateTime,$.propertyGroups.motor_readings-1,$.updateDateTime

In cause 3 the component type returned by the emulator carries neither the declared property group nor a millisecond-resolution timestamp; the recording's 'motor_readings-1' key, 'TABULAR' groupType and ['Temp','Speed'] propertyNames are the values that fixture supplies, and the requirement is that whatever key and group the accepted CreateComponentType declared comes back with isInherited false.

## Steps to Reproduce
Common setup: CreateWorkspace in the iottwinmaker emulator.

Cause 1: CreateComponentType(workspaceId, componentTypeId, propertyDefinitions={...with a defaultValue expression...}). Read $.creationDateTime from the 200 response and count the fractional digits of the JSON number -- the emulator returns six (e.g. 1798641527.632552); AWS returns epoch seconds at millisecond resolution (<= 3).

Cause 2: GetComponentType(workspaceId, componentTypeId) on that component type. Inspect $.creationDateTime and $.updateDateTime -- both come back at the same full-float precision.

Cause 3: CreateComponentType(workspaceId, componentTypeId, propertyGroups={'motor_readings-1': {'groupType':'TABULAR','propertyNames':['Temp','Speed']}}) with a legal map key (after the fixture's earlier create with the illegal key 'motor.readings'), then GetComponentType(workspaceId, componentTypeId). The response has no 'motor_readings-1' entry under $.propertyGroups; AWS returns it with groupType TABULAR, propertyNames ['Temp','Speed'] and isInherited false.

Replay fixtures iottwinmaker-component-type-default-expression-length (task#7, task#8) and iottwinmaker-component-type-property-group-name-pattern (task#8) to confirm; the sibling fixtures iottwinmaker-component-type-default-string-value-keeps-line-feed (task#5-task#8) and iottwinmaker-component-type-property-group-member-name-length-bound (task#5, task#6) exercise causes 1 and 2 as well.
