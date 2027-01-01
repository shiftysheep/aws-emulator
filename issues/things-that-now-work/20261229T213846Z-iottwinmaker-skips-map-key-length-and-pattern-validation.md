Issue-Source: trace-sweep-divergence
Issue-Trace: iottwinmaker-component-type-property-group-name-pattern
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iottwinmaker-component-type-property-group-name-pattern iottwinmaker-entity-component-name-length iottwinmaker-entity-component-property-group-name-length-bound iottwinmaker-entity-composite-component-property-name-length iottwinmaker-update-entity-property-configuration-key-pattern
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker|CreateComponentType|4xx->2xx|$.message
Issue-Key: iottwinmaker|CreateComponentType|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iottwinmaker|CreateComponentType|4xx->2xx|status
Issue-Key: iottwinmaker|GetComponentType|4xx->2xx|$.message
Issue-Key: iottwinmaker|GetComponentType|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iottwinmaker|GetComponentType|4xx->2xx|status
Issue-Key: iottwinmaker|CreateComponentType|2xx->4xx|$.arn
Issue-Key: iottwinmaker|CreateComponentType|2xx->4xx|$.creationDateTime
Issue-Key: iottwinmaker|CreateComponentType|2xx->4xx|$.state
Issue-Key: iottwinmaker|CreateComponentType|2xx->4xx|status
Issue-Key: iottwinmaker|CreateEntity|4xx->2xx|$.message
Issue-Key: iottwinmaker|CreateEntity|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iottwinmaker|CreateEntity|4xx->2xx|status
Issue-Key: iottwinmaker|GetEntity|4xx->2xx|$.message
Issue-Key: iottwinmaker|GetEntity|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iottwinmaker|GetEntity|4xx->2xx|status
Issue-Key: iottwinmaker|CreateEntity|2xx->4xx|$.arn
Issue-Key: iottwinmaker|CreateEntity|2xx->4xx|$.creationDateTime
Issue-Key: iottwinmaker|CreateEntity|2xx->4xx|$.entityId
Issue-Key: iottwinmaker|CreateEntity|2xx->4xx|$.state
Issue-Key: iottwinmaker|CreateEntity|2xx->4xx|status
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.components.vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv
Issue-Key: iottwinmaker|UpdateEntity|4xx->2xx|$.message
Issue-Key: iottwinmaker|UpdateEntity|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iottwinmaker|UpdateEntity|4xx->2xx|status
Issue-Related: 20261229T213846Z-iottwinmaker-response-timestamps-are-serialized-at-sub-millisecond.md
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iottwinmaker skips map-key length and pattern validation on request maps

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponentType

## Description
Eight net-new causes sharing one fault: the emulator never validates the KEYS of iottwinmaker request maps against the Name constraints, so a request AWS refuses with 400 ValidationException is accepted with 200 -- and because the resource is then created under an illegal key, the fixture's following steps diverge too (a 404 probe answers 200, and the subsequent legitimate create answers 409 Conflict). No open iottwinmaker issue covers map-key validation; the open 20261229T142237Z-iottwinmaker-5-net-new-causes-batchputpropertyvalues-refuses-an.md concerns the TEXT of messages the emulator already emits, not these missing refusals.

AWS: Smithy: ComponentsMapRequest (CreateEntity.components), PropertyGroupsRequest (CreateComponentType.propertyGroups) and Configuration (PropertyDefinitionRequest.configuration) are all maps whose KEY targets com.amazonaws.iottwinmaker#Name -- @length min 1 max 256, @pattern "^[a-zA-Z_\\-0-9]+$". All three operations model ValidationException with httpError 400. Recorded behavior: a key that breaks either constraint is refused 400 ValidationException whose message aggregates the key constraints in one clause -- fixed text "1 validation error detected: Value '<the rejected map, rendered>' at '<member path>' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+]" -- the variable parts being the rendered map, the member path, and the bounds/pattern from the model (the pattern reported UNANCHORED).
Emulator: answers 200 and creates the resource under the illegal key. No `message`, no `x-amzn-errortype` header.
Why: a client gets a resource it could never create on AWS, keyed by a name AWS rejects; the client then cannot reproduce or clean up that state against the real service, and the validation it relies on to catch typos and injected separators ('.', '/', spaces) silently does not run. The cascade is worse than the single call: the emulator's state now holds an object the recording says does not exist, so a later legitimate create of the SAME id fails 409 and a 404 existence probe wrongly answers 200 -- the emulator's resource namespace diverges permanently from AWS's for the rest of the session.
Fix: the shared request-validation module in the iottwinmaker crate -- validate map KEYS against the key shape's @length and @pattern for every map member of every operation input (at minimum components, propertyGroups and configuration), raising one aggregated 400 ValidationException before the handler mutates state. The 404/409 causes below need no separate fix; they are the same state divergence and will clear once the refusal lands, but each must be re-replayed.

Cause 1 of 8: CreateComponentType accepts a `propertyGroups` key 'motor.readings' that violates Name's @pattern (the '.' is not in [a-zA-Z_\\-0-9]). Expected 400 ValidationException; got 200 with no message and no x-amzn-errortype. Fixture iottwinmaker-component-type-property-group-name-pattern step task#5.
Cause 2 of 8: because Cause 1 created the type, GetComponentType for that component type answers 200 where the recording expects 404 ResourceNotFoundException with message "Cannot find component type <componentTypeId> in workspace <workspaceId>." (fixed text "Cannot find component type " / " in workspace " / "."; variables are the requested componentTypeId and workspaceId). Fixture iottwinmaker-component-type-property-group-name-pattern step task#6.
Cause 3 of 8: the subsequent legitimate CreateComponentType with the SAME componentTypeId and a valid propertyGroups key answers 409 ConflictException instead of 200 with `arn`, `creationDateTime` and `state` ACTIVE, because the illegal-key object from Cause 1 already occupies that id. Fixture iottwinmaker-component-type-property-group-name-pattern step task#7.
Cause 4 of 8: CreateEntity accepts a `components` map key of 267 characters, over Name's @length max 256. Expected 400 ValidationException with the "Map keys must satisfy constraint: [...]" message at 'components'; got 200. Fixture iottwinmaker-entity-component-name-length step task#7 (cluster also covers iottwinmaker-entity-component-property-group-name-length-bound task#9 and iottwinmaker-entity-composite-component-property-name-length task#9).
Cause 5 of 8: the GetEntity existence probe that follows answers 200 instead of 404 ResourceNotFoundException with message "Entity <entityId> in workspace <workspaceId> not found." (fixed text "Entity " / " in workspace " / " not found."; variables are the requested entityId and workspaceId). Fixture iottwinmaker-entity-component-name-length step task#8 (cluster also covers the two sibling fixtures' task#10).
Cause 6 of 8: the following legitimate CreateEntity with the same entityId answers 409 ConflictException instead of 200 with `entityId`, `arn`, `creationDateTime` and `state`. Fixture iottwinmaker-entity-component-name-length step task#9 (cluster also covers iottwinmaker-entity-composite-component-property-name-length task#11).
Cause 7 of 8: the GetEntity that reads the entity back is missing the whole `components.<256-char name>` entry (componentName, componentTypeId, the Pressure property definition and value, status ACTIVE) because the entity that exists is the one from Cause 4, not the one the recording created. Fixture iottwinmaker-entity-component-name-length step task#10.
Cause 8 of 8: UpdateEntity accepts a property-definition `configuration` map key 'source.key' that violates Name's @pattern. Expected 400 ValidationException "...at 'componentUpdates.tag.member.propertyUpdates.serial.member.definition.configuration' failed to satisfy constraint: Map keys must satisfy constraint: [...]"; got 200 and the update was applied. Fixture iottwinmaker-update-entity-property-configuration-key-pattern step task#9.

Traces: the eight fixture#step bindings above.

## Evidence
Replay of simparity-wire-aws-v1: 298 steps, 250 passed, 48 mismatched, score 83.9%.

Cause 1 -- iottwinmaker-component-type-property-group-name-pattern#task#5 (CreateComponentType):
  status: expected 400, got 200
  $.message: missing -- expected "1 validation error detected: Value '{motor.readings=PropertyGroupRequest(groupType=TABULAR, propertyNames=[Temp, Speed])}' at 'propertyGroups' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+]"
  $headers.x-amzn-errortype: missing

Cause 2 -- #task#6 (GetComponentType): status expected 404, got 200; $.message missing (expected 'Cannot find component type sim2real.probe.twin.grp.79a39f6f in workspace sim2real-probe-twin-ws-871912e8.'); x-amzn-errortype missing.

Cause 3 -- #task#7 (CreateComponentType): status expected 200, got 409; $.arn, $.creationDateTime and $.state ('ACTIVE') all missing from the body.

Cause 4 -- iottwinmaker-entity-component-name-length#task#7 (CreateEntity): status expected 400, got 200; $.message missing -- expected "1 validation error detected: Value '{vvv...v=ComponentRequest(description=null, componentTypeId=sim2real.probe.twin.valve.8ac056d2, properties=null, propertyGroups=null)}' at 'components' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+]" (the key is 267 'v' characters). affected_count 3.

Cause 5 -- #task#8 (GetEntity): status expected 404, got 200; $.message missing (expected 'Entity sim2real-probe-twin-ent-55ad3416 in workspace sim2real-probe-twin-ws-de2da401 not found.'). affected_count 3.

Cause 6 -- #task#9 (CreateEntity): status expected 200, got 409; $.arn, $.creationDateTime, $.entityId, $.state missing. affected_count 2.

Cause 7 -- #task#10 (GetEntity): $.components.<267-character name> missing entirely (expected the component with componentName, componentTypeId sim2real.probe.twin.valve.8ac056d2, properties.Pressure definition dataType DOUBLE / defaultValue doubleValue 4.25, status state ACTIVE).

Cause 8 -- iottwinmaker-update-entity-property-configuration-key-pattern#task#9 (UpdateEntity): status expected 400, got 200; $.message missing -- expected "1 validation error detected: Value '{source.key=plant-7}' at 'componentUpdates.tag.member.propertyUpdates.serial.member.definition.configuration' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+]"; x-amzn-errortype missing.

Workspace ids, entity ids and the specific key spellings above are per-recording values filling the template; the requirements are the 400/404/409 statuses, the ValidationException / ResourceNotFoundException codes and the message templates.

## Steps to Reproduce
Common setup: CreateWorkspace, then CreateComponentType for a valve/sensor component type and wait ACTIVE.

Cause 1-3: CreateComponentType(workspaceId, componentTypeId, propertyGroups={'motor.readings': {'groupType':'TABULAR','propertyNames':['Temp','Speed']}}) -- expect 400 ValidationException with the aggregated map-key clause; the emulator returns 200. Then GetComponentType(workspaceId, componentTypeId) -- expect 404 ResourceNotFoundException; the emulator returns 200. Then CreateComponentType again with propertyGroups={'motor_readings-1': {...}} -- expect 200 with arn/creationDateTime/state; the emulator returns 409.

Cause 4-7: CreateEntity(workspaceId, entityId, entityName, components={'v'*267: {'componentTypeId': <valve type>}}) -- expect 400; the emulator returns 200. Then GetEntity(workspaceId, entityId) -- expect 404; the emulator returns 200. Then CreateEntity again with components={'v'*256: {...}} -- expect 200; the emulator returns 409. Then GetEntity and look for the 256-character component entry.

Cause 8: UpdateEntity(workspaceId, entityId, componentUpdates={'tag': {'propertyUpdates': {'serial': {'definition': {'configuration': {'source.key': 'plant-7'}}}}}}) -- expect 400 ValidationException naming 'componentUpdates.tag.member.propertyUpdates.serial.member.definition.configuration'; the emulator returns 200 and applies the update.

Replay fixtures iottwinmaker-component-type-property-group-name-pattern (task#5, task#6, task#7), iottwinmaker-entity-component-name-length (task#7, task#8, task#9, task#10) and iottwinmaker-update-entity-property-configuration-key-pattern (task#9).
