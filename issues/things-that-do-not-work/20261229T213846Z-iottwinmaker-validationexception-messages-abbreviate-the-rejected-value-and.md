Issue-Source: trace-sweep-divergence
Issue-Trace: iottwinmaker-component-type-default-expression-length
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iottwinmaker-component-type-default-expression-length iottwinmaker-component-type-property-group-member-name-length-bound iottwinmaker-composite-relationship-target-component-name-pattern iottwinmaker-scene-metadata-entry-count iottwinmaker-tabular-property-filter-list-value-entry-bound iottwinmaker-tabular-property-filter-operator-pattern
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker|CreateComponentType|4xx->4xx|$.message
Issue-Key: iottwinmaker|UpdateEntity|4xx->4xx|$.message
Issue-Key: iottwinmaker|CreateScene|4xx->4xx|$.message
Issue-Key: iottwinmaker|GetPropertyValue|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iottwinmaker ValidationException messages abbreviate the rejected value and re-anchor patterns

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponentType

## Description
Four net-new WIRE causes in the iottwinmaker constraint-message renderer. In all four the HTTP status (400) and the error code (ValidationException) are correct -- only the message text diverges, and in each case the renderer substitutes a placeholder for the value AWS echoes or re-emits the model's regex verbatim. These are the WIRE-side occurrences of defects the open BEHAVIORAL issue 20261229T142237Z-iottwinmaker-5-net-new-causes-batchputpropertyvalues-refuses-an.md describes for other operations (its Cause 2 anchored pattern, Cause 3 elided value, Cause 5 collection rendering); that issue carries behavioral check ids only and no replay key for any of these fixture steps, so these are filed here with the bindings a fixer needs to re-replay.

Shared AWS rule: Smithy models ValidationException at httpError 400 for all four operations. Recorded behavior: AWS's constraint message is "1 validation error detected: Value '<the rejected value, rendered in full>' at '<member path>' failed to satisfy constraint: <clause>" -- the fixed text is that frame, and the variable parts are the COMPLETE rejected value taken from the request, the member path, and the bound/pattern/value-set taken from the model, with any @pattern reported UNANCHORED.
Shared fix: the single constraint-message renderer in the iottwinmaker crate's validation module -- render the rejected value in full (never a byte count, never an entry count, never a truncation marker), and strip a leading '^' / trailing '$' from the modeled pattern. All four causes live in that one component.

Cause 1 of 4: a @length violation on a long string echoes a truncated value with an emulator-authored size marker.
AWS: Smithy: PropertyDefinitionRequest.defaultValue targets DataValue, whose `expression` member targets Expression -- a string with @length min 1 max 316. A 317-character expression is refused 400 ValidationException with the value echoed in full: "1 validation error detected: Value '<the entire 317-character expression>' at 'propertyDefinitions.Label.member.defaultValue.expression' failed to satisfy constraint: Member must have length less than or equal to 316".
Emulator: emits the same frame but with the value cut short and an invented suffix: "Value '${Parameters.limitxxx...xxx... [317 bytes]' at 'propertyDefinitions.Label.member.defaultValue.expression' failed to satisfy constraint: Member must have length less than or equal to 316". The "... [<n> bytes]" token appears in no AWS message.
Why: a client reading the message to learn exactly which value was rejected gets a mangled string, and anything matching the refusal text sees a token AWS never emits.
Fix: as above -- do not abbreviate the echoed value for @length violations.
Traces: iottwinmaker-component-type-default-expression-length#task#5 (cluster also covers iottwinmaker-component-type-property-group-member-name-length-bound#task#7).

Cause 2 of 4: a @pattern violation re-emits the regex WITH the model's anchors.
AWS: Smithy: RelationshipValue.targetComponentName targets Name, @pattern "^[a-zA-Z_\\-0-9]+$". Recorded behavior: AWS renders the clause without anchors -- "...failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+".
Emulator: renders "...Member must satisfy regular expression pattern: ^[a-zA-Z_\\-0-9]+$" on UpdateEntity at 'compositeComponentUpdates.assembly/part.member.propertyUpdates.peer.member.value.relationshipValue.targetComponentName'. Status, code, member path and echoed value all match.
Why: clients and suites that compare or re-apply the reported pattern see one AWS never emits.
Fix: as above -- strip the anchors when rendering a @pattern clause, service-wide.
Traces: iottwinmaker-composite-relationship-target-component-name-pattern#task#11 (cluster also covers that fixture's task#12).

Cause 3 of 4: a map @length violation reports an entry COUNT instead of the map.
AWS: Smithy: CreateScene.sceneMetadata targets SceneMetadataMap, @length min 0 max 50. Recorded behavior: 51 entries are refused with the map rendered entry-by-entry -- "1 validation error detected: Value '{<key>=<value>, ...}' at 'sceneMetadata' failed to satisfy constraint: Member must have length less than or equal to 50"; the variable part is the whole rendered map and the bound 50 from the model.
Emulator: emits "Value '51 entries' at 'sceneMetadata' failed to satisfy constraint: Member must have length less than or equal to 50" -- the rendered map is replaced by the string "<n> entries".
Why: the message no longer tells the client which entries were sent, and "51 entries" is not a value AWS ever puts in that slot.
Fix: as above -- render a map/collection value in AWS's bracketed element form rather than a count.
Traces: iottwinmaker-scene-metadata-entry-count#task#5.

Cause 4 of 4: a list @length violation on a DataValue list renders the collection wrongly in the same way.
AWS: Smithy: PropertyFilter.value targets DataValue, whose `listValue` member targets DataValueList, @length min 0 max 50. Recorded behavior: 51 elements are refused 400 ValidationException with the whole list echoed element-by-element -- "1 validation error detected: Value '[DataValue(booleanValue=null, doubleValue=null, integerValue=null, longValue=null, stringValue=<value>, listValue=null, mapValue=null, relationshipValue=null, expression=null), ...]' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to 50"; the fixed text is the frame plus the DataValue(...) field ordering, and the variables are the elements' own values and the bound 50.
Emulator: emits a 400 ValidationException whose message diverges only in that value rendering. NOTE: the replay report's own detail field was size-capped before the emulator's full actual text; Hypothesis: it is the same "<n> entries" substitution as Cause 3, since both stem from the one renderer -- a fixer must re-replay this step to read the actual.
Why: the client cannot see which filter values were rejected.
Fix: as above.
Traces: iottwinmaker-tabular-property-filter-list-value-entry-bound#task#10 (cluster also covers iottwinmaker-tabular-property-filter-operator-pattern task#10 and task#11).

## Evidence
Replay of simparity-wire-aws-v1: 298 steps, 250 passed, 48 mismatched. All four clusters are 400 -> 400 with $.message as the only diverging key.

Cause 1 -- iottwinmaker-component-type-default-expression-length#task#5 (CreateComponentType), affected_count 2:
  expected: "1 validation error detected: Value '${Parameters.limitxxxx...<317 chars in full>...xxx}' at 'propertyDefinitions.Label.member.defaultValue.expression' failed to satisfy constraint: Member must have length less than or equal to 316"
  actual:   "1 validation error detected: Value '${Parameters.limitxxxx...xxx... [317 bytes]' at 'propertyDefinitions.Label.member.defaultValue.expression' failed to satisfy constraint: Member must have length less than or equal to 316"

Cause 2 -- iottwinmaker-composite-relationship-target-component-name-pattern#task#11 (UpdateEntity), affected_count 2:
  expected: "1 validation error detected: Value 'assembly part' at 'compositeComponentUpdates.assembly/part.member.propertyUpdates.peer.member.value.relationshipValue.targetComponentName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+"
  actual:   same, but "... regular expression pattern: ^[a-zA-Z_\\-0-9]+$"

Cause 3 -- iottwinmaker-scene-metadata-entry-count#task#5 (CreateScene):
  expected: "1 validation error detected: Value '{0=x, 1=x, 2=x, ... , o=x}' at 'sceneMetadata' failed to satisfy constraint: Member must have length less than or equal to 50"
  actual:   "1 validation error detected: Value '51 entries' at 'sceneMetadata' failed to satisfy constraint: Member must have length less than or equal to 50"

Cause 4 -- iottwinmaker-tabular-property-filter-list-value-entry-bound#task#10 (GetPropertyValue), affected_count 3:
  expected: "1 validation error detected: Value '[DataValue(booleanValue=null, doubleValue=null, integerValue=null, longValue=null, stringValue=north, listValue=null, mapValue=null, relationshipValue=null, expression=null), <... 51 such elements ...>]' at '<propertyFilters value listValue path>' failed to satisfy constraint: Member must have length less than or equal to 50"
  actual:   message diverges (the replay report truncated its own detail before the actual text; re-replay this step to capture it).

The specific expression text, 'assembly part', the 50/51 metadata keys and 'north' are per-recording values filling these templates.

## Steps to Reproduce
Cause 1: CreateComponentType(workspaceId, componentTypeId, propertyDefinitions={'Label': {'dataType': {'type':'STRING'}, 'defaultValue': {'expression': '${Parameters.limit' + 'x'*N + '}'}}}) with the expression 317 characters long; read the 400 ValidationException message and check whether the echoed value is complete or carries a '... [317 bytes]' marker.

Cause 2: UpdateEntity(workspaceId, entityId, compositeComponentUpdates={'assembly/part': {'propertyUpdates': {'peer': {'value': {'relationshipValue': {'targetEntityId': <id>, 'targetComponentName': 'assembly part'}}}}}}); compare the pattern clause (anchored vs unanchored).

Cause 3: CreateScene(workspaceId, sceneId, contentLocation='s3://...', sceneMetadata=<51 entries>); compare the echoed value ('51 entries' vs the rendered map).

Cause 4: GetPropertyValue(workspaceId, entityId, componentName, selectedProperties=[...], tabularConditions={'propertyFilters': [{'propertyName': 'zone', 'operator': '=', 'value': {'listValue': [{'stringValue': 'north'}]*51}}]}); compare the echoed collection.

Replay fixtures iottwinmaker-component-type-default-expression-length (task#5), iottwinmaker-composite-relationship-target-component-name-pattern (task#11), iottwinmaker-scene-metadata-entry-count (task#5) and iottwinmaker-tabular-property-filter-list-value-entry-bound (task#10).
