Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iottwinmaker.batch-put-property-values-expression-over-length-rejected iottwinmaker.create-entity-relationship-target-component-name-off-pattern-rejected iottwinmaker.get-property-value-component-name-over-256-characters-rejected iottwinmaker.property-value-history-unknown-order-by-time-rejected iottwinmaker.update-entity-property-group-name-off-pattern-rejected
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker.batch-put-property-values-expression-over-length-rejected|run#39|AssertionError|assert accepted["errorEntries"] == [], (
Issue-Key: iottwinmaker.create-entity-relationship-target-component-name-off-pattern-rejected|run#18|AssertionError|assert got == expected, f"an off-pattern targetComponentName was refused with {got!r}, expected {expected!r}"
Issue-Key: iottwinmaker.get-property-value-component-name-over-256-characters-rejected|run#23|AssertionError|assert got == expected, f"a 257-character componentName was refused with {got!r}, expected {expected!r}"
Issue-Key: iottwinmaker.property-value-history-unknown-order-by-time-rejected|run#38|AssertionError|assert refused == ("ValidationException", (
Issue-Key: iottwinmaker.update-entity-property-group-name-off-pattern-rejected|run#18|AssertionError|assert got == expected, f"an off-pattern property name was refused with {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: 6f4e9afb957c8f1c207157f482517be2c43373b7

# iottwinmaker: 5 net-new causes — BatchPutPropertyValues refuses an expression DataValue, and four ValidationException messages diverge (anchored pattern, truncated value, enum order, list-level aggregation)

> _Note: this issue was identified against the code base at commit `6f4e9afb957c8f1c207157f482517be2c43373b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchPutPropertyValues, CreateEntity, GetPropertyValue, GetPropertyValueHistory, UpdateEntity

## Description
Five independent root causes in the iottwinmaker crate, all grounded in failing behavioral checks. No open iottwinmaker issue covers any of them (the only open iottwinmaker issues are the CloudFormation resource-type registration issue 20261109T223435Z-cloudformation-iottwinmaker-cloudformation-does-not-register-any-aws.md and the service-quotas row issue, neither of which touches these paths). Sibling-service issues describe the same SHAPES of message defect in other crates — 20261229T120035Z-applicationinsights-validationexception-messages-echo-the-rejected-value-and.md (re-anchored pattern), 20261229T140006Z-wisdom-updatecontent-length-refusal-elides-the-rejected-revisionid-at.md (elided value), 20261227T230533Z-apiportal-enum-constraint-validation-message-lists-the-discoverysource.md (enum set order) — but none of them is this service, so these are net-new here.

Cause 1 of 5: BatchPutPropertyValues refuses a DataValue carrying `expression` for an externally-stored STRING time-series property.
AWS: Smithy: DataValue has mutually alternative members booleanValue/doubleValue/integerValue/longValue/stringValue/listValue/mapValue/relationshipValue/expression; DataValue.expression targets Expression, a string with @length min 1 max 316 and @pattern "^(^\\$\\{Parameters\\.[a-zA-z]+([a-zA-z_0-9]*)}$)$". Nothing in the model requires stringValue for a property whose propertyDefinition dataType is STRING, and BatchPutPropertyValues on a component type whose dataWriter is implemented by a Lambda connector forwards each accepted value to that connector. Recorded behavior: a well-formed 316-character `${Parameters.<name>}` expression on a STRING, isTimeSeries, isStoredExternally property is ACCEPTED — the call answers 200 with errorEntries == [] and the expression reaches the dataWriter connector verbatim.
Emulator: the same call answers 200 but with a populated errorEntries: errorCode "ValidationException", errorMessage "Missing STRING data value for STRING data type property <propertyName> in Component: <componentName>" (fixed text "Missing STRING data value for STRING data type property " / " in Component: "; the variable parts are the entry's propertyName and componentName), echoing the whole entry back. The value never reaches the dataWriter connector.
Why: a client writing computed/expression-backed telemetry — the documented use of DataValue.expression — gets every point silently rejected in a per-entry error instead of written. Because the refusal is reported inside errorEntries rather than as a thrown error, naive clients that only check the HTTP status see success while no data is stored.
Fix: the BatchPutPropertyValues handler's per-entry value validation — it must treat `expression` as a valid DataValue variant for any property dataType (validating it against Expression's @length 316 and @pattern instead of demanding the dataType's scalar member), and hand it to the dataWriter connector.
Traces: iottwinmaker.batch-put-property-values-expression-over-length-rejected (this check also asserts that a 317-character expression is refused with ValidationException "1 validation error detected: Value '<expression>' at 'entries.1.member.propertyValues.1.member.value.expression' failed to satisfy constraint: Member must have length less than or equal to 316"; that assertion was never reached because the accept case failed first, so the fixer must confirm both).

Cause 2 of 5: pattern-constraint ValidationException messages re-emit the regex WITH the model's anchors, which AWS strips.
AWS: Smithy: Name (the target of RelationshipValue.targetComponentName and of PropertyNames' member) carries @pattern "^[a-zA-Z_\\-0-9]+$". Recorded behavior: AWS renders the constraint clause WITHOUT the anchors — "...failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+". The fixed text is "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the variable parts are the rejected value, the member path, and the pattern — and the pattern is reported unanchored.
Emulator: emits "...Member must satisfy regular expression pattern: ^[a-zA-Z_\\-0-9]+$" (observed on CreateEntity at 'components.outlet.member.properties.feeds.member.value.relationshipValue.targetComponentName' and on UpdateEntity at the propertyNames member path). Error code and 400 status match; only the pattern rendering diverges.
Why: clients and test suites that compare or parse the reported pattern (and any tooling that re-applies it) see a pattern AWS never emits; fixtures asserting on refusal text fail against the emulator.
Fix: the shared constraint-message renderer in the iottwinmaker crate's validation module — strip a leading '^' and trailing '$' from the modeled @pattern when rendering the clause, service-wide, not per operation.
Traces: iottwinmaker.create-entity-relationship-target-component-name-off-pattern-rejected, iottwinmaker.update-entity-property-group-name-off-pattern-rejected.

Cause 3 of 5: length-constraint ValidationException messages elide long rejected values.
AWS: Smithy: GetPropertyValue.componentName targets Name, @length min 1 max 256. Recorded behavior: a 257-character componentName is refused 400 ValidationException with the value echoed IN FULL — "1 validation error detected: Value '<the entire 257-character value>' at 'componentName' failed to satisfy constraint: Member must have length less than or equal to 256". Fixed text is the template; the variable parts are the complete rejected value, the member path and the bound (256, from the model).
Emulator: truncates the echoed value and appends a size annotation, e.g. "Value 'nameplate_nnnn…nnn... [257 bytes]' at 'componentName' failed to satisfy constraint: Member must have length less than or equal to 256". The "... [<n> bytes]" suffix is emulator-authored; AWS emits no such marker.
Why: a client that reads the message to learn which value was rejected (or a suite that asserts on the refusal text) gets a mangled value; the invented "[N bytes]" token is not part of any AWS message.
Fix: the same constraint-message renderer — do not abbreviate the echoed value for @length violations; echo the request's value as received.
Traces: iottwinmaker.get-property-value-component-name-over-256-characters-rejected.

Cause 4 of 5: enum-constraint ValidationException lists the value set in the wrong order.
AWS: Smithy: GetPropertyValueHistory.orderByTime targets OrderByTime (values ASCENDING, DESCENDING). Recorded behavior: an out-of-enum orderByTime is refused 400 ValidationException with "1 validation error detected: Value '<value>' at 'orderByTime' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]" — the bracketed set is emitted in AWS's own member order, DESCENDING then ASCENDING, which is not the model's declaration order and not sorted order. Hypothesis: AWS renders the service-internal enum order.
Emulator: emits "...Member must satisfy enum value set: [ASCENDING, DESCENDING]". Code, status, path and value all match; only the set order diverges.
Why: any client or fixture matching the refusal message exactly diverges; the value set is part of the message requirement.
Fix: the orderByTime enum-validation clause in the GetPropertyValueHistory handler/validation — render the value set in AWS's order for this enum rather than the model/sorted order.
Traces: iottwinmaker.property-value-history-unknown-order-by-time-rejected (the check then asserts DESCENDING and ASCENDING both round-trip through the dataReader connector and that the refused value never reaches it; those assertions were not reached).

Cause 5 of 5: a list-member constraint violation is reported at the ELEMENT path with a single clause instead of at the LIST path with the member's combined constraint set.
AWS: Smithy: UpdateEntity's propertyGroupUpdates propertyNames targets PropertyNames, a @uniqueItems list whose member is Name (@length min 1 max 256, @pattern "^[a-zA-Z_\\-0-9]+$"). Recorded behavior: an off-pattern element is refused 400 ValidationException naming the LIST and echoing the whole collection: "1 validation error detected: Value '[<elements, comma-joined, in brackets>]' at 'componentUpdates.<component>.member.propertyGroupUpdates.<group>.member.propertyNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+]" — i.e. the member's three constraints aggregated in that order inside one bracketed clause. Fixed text is that template; the variable parts are the list rendering, the component and property-group keys in the path, and the bounds/pattern from the model.
Emulator: reports the single offending element at an indexed element path with one clause: "Value '<element>' at 'componentUpdates.<component>.member.propertyGroupUpdates.<group>.member.propertyNames.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z_\\-0-9]+$" (the anchoring there is Cause 2; the path and the missing aggregation are this cause and remain wrong even once anchors are stripped).
Why: a client diagnosing the refusal is pointed at a member path AWS never emits and is told only one of the three constraints the list member must satisfy; the echoed value is one element rather than the collection AWS reports.
Fix: the list/collection validation path in the iottwinmaker validation module — for a constrained list member, raise ONE error against the list's own path, echo the collection in AWS's bracketed form, and aggregate the member's length and pattern constraints into the single "Member must satisfy constraint: [...]" clause.
Traces: iottwinmaker.update-entity-property-group-name-off-pattern-rejected.

## Evidence
Behavioral suite: 33/41 passed; iottwinmaker 33/38 (5 failed).

Cause 1 — iottwinmaker.batch-put-property-values-expression-over-length-rejected:
  expected: batch_put_property_values(...value={'expression': '${Parameters.v' + 'k'*301 + '}'}) -> 200, errorEntries == [], the value handed to the dataWriter connector
  actual:   errorEntries == [{'errors': [{'errorCode': 'ValidationException', 'errorMessage': 'Missing STRING data value for STRING data type property formula in Component: panel', 'entry': {...}}]}]

Cause 2 — iottwinmaker.create-entity-relationship-target-component-name-off-pattern-rejected:
  expected: ('ValidationException', "1 validation error detected: Value 'inlet.port' at 'components.outlet.member.properties.feeds.member.value.relationshipValue.targetComponentName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+")
  actual:   ('ValidationException', "... Member must satisfy regular expression pattern: ^[a-zA-Z_\\-0-9]+$")

Cause 3 — iottwinmaker.get-property-value-component-name-over-256-characters-rejected:
  expected: "1 validation error detected: Value '<full 257-character componentName>' at 'componentName' failed to satisfy constraint: Member must have length less than or equal to 256"
  actual:   "1 validation error detected: Value 'nameplate_nnnn…nnn... [257 bytes]' at 'componentName' failed to satisfy constraint: Member must have length less than or equal to 256"

Cause 4 — iottwinmaker.property-value-history-unknown-order-by-time-rejected:
  expected: "1 validation error detected: Value 'NEWEST_FIRST' at 'orderByTime' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]"
  actual:   "... Member must satisfy enum value set: [ASCENDING, DESCENDING]"

Cause 5 — iottwinmaker.update-entity-property-group-name-off-pattern-rejected:
  expected: "1 validation error detected: Value '[flow.rate]' at 'componentUpdates.gauge.member.propertyGroupUpdates.readings.member.propertyNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+]"
  actual:   "1 validation error detected: Value 'flow.rate' at 'componentUpdates.gauge.member.propertyGroupUpdates.readings.member.propertyNames.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z_\\-0-9]+$"

All five are 400 ValidationException / errorEntries paths; status codes and error codes match, the divergences are the message content and, for Cause 1, the accept/refuse decision itself.

## Steps to Reproduce
Common setup (every check does this): create an S3 bucket plus a Lambda connector, CreateWorkspace, CreateComponentType with a time-series property (isStoredExternally true) whose dataReader/dataWriter are implemented by the Lambda, wait ACTIVE, CreateEntity with that component, wait ACTIVE.

Cause 1: BatchPutPropertyValues with entries=[{entityPropertyReference:{entityId,componentName:'panel',propertyName:'formula'}, propertyValues:[{time:'2026-03-01T08:00:00Z', value:{expression:'${Parameters.v' + 'k'*301 + '}'}}]}] (expression length 316). Expect 200 with errorEntries == [] and the expression stored by the writer; the emulator returns a ValidationException entry in errorEntries. Then repeat with a 317-character expression and expect the @length 316 refusal message.

Cause 2: CreateEntity with components={'outlet': {componentTypeId, properties: {'feeds': {value: {relationshipValue: {targetEntityId: <entity>, targetComponentName: 'inlet.port'}}}}}}; compare the ValidationException message's pattern clause.

Cause 3: GetPropertyValue(workspaceId, entityId, componentName=<257-character name>, selectedProperties=[...]); compare the echoed value in the message.

Cause 4: GetPropertyValueHistory(workspaceId, entityId, componentName='panel', selectedProperties=['mode'], startTime='2026-03-01T07:00:00Z', endTime='2026-03-01T09:00:00Z', orderByTime='NEWEST_FIRST'); compare the bracketed enum value set.

Cause 5: UpdateEntity with componentUpdates={'gauge': {propertyGroupUpdates: {'readings': {groupType:'TABULAR', propertyNames:['flow.rate']}}}}; compare the member path, the echoed collection and the aggregated constraint clause.
