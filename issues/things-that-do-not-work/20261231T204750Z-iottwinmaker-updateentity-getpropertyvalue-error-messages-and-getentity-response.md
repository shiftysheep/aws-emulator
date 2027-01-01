Issue-Source: trace-sweep-divergence
Issue-Trace: iottwinmaker-composite-relationship-target-component-name-pattern
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iottwinmaker-composite-relationship-target-component-name-pattern iottwinmaker-entity-component-name-length iottwinmaker-tabular-property-filter-operator-pattern
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker|UpdateEntity|4xx->4xx|$.message
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.components.vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv.properties.Pressure.definition.isInherited
Issue-Key: iottwinmaker|GetPropertyValue|4xx->4xx|$.message
Issue-Related: 20261229T213846Z-iottwinmaker-response-timestamps-are-serialized-at-sub-millisecond.md
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: ee1cb044e9ef99277e3ea5ed655d961bf37244fc

# iottwinmaker UpdateEntity/GetPropertyValue error messages and GetEntity response fields diverge from AWS

> _Note: this issue was identified against the code base at commit `ee1cb044e9ef99277e3ea5ed655d961bf37244fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEntity

## Description
Three net-new divergences in the iottwinmaker emulator, all of them cases where the emulator answers with its own wording or its own view of entity state instead of what AWS IoT TwinMaker returns. They are bundled because they share one service and one verdict; a fixer must close ALL THREE before submitting.

Cause 1 of 3: UpdateEntity rejects a compositeComponentUpdates entry for a composite component that DOES exist, with the wrong error message (fixture iottwinmaker-composite-relationship-target-component-name-pattern, step task#12).
AWS: UpdateEntity (Smithy: UpdateEntity input member compositeComponentUpdates -> CompositeComponentUpdatesMapRequest of CompositeComponentUpdateRequest; errors include ValidationException @httpError 400). When an update names a composite component that the entity carries and the update sets a relationship property whose target component is not valid for that composite component, AWS answers HTTP 400 with the ValidationException message "Relationship property: <propertyName> is not supported in CompositeComponent: <componentPath> in Component: <componentPath>". Fixed text: "Relationship property: ", " is not supported in CompositeComponent: ", " in Component: "; the variable parts are the request's relationship property name and the composite component path addressed by the compositeComponentUpdates key (the recording shows property "peer" and path "assembly/part"). Status and code taken from the recorded response.
Emulator: HTTP 400, but the message is "compositeComponentUpdates.<path> updates composite component <path>, which is not there" - i.e. it reports the composite component as absent even though the preceding steps of the fixture created it, so it never reaches the relationship-target check at all.
Why: a client that created a composite component and then updates one of its relationship properties is told the component does not exist. The diagnostic points at the wrong request field, so the real fault (an unsupported relationship target) is invisible, and the emulator's composite-component lookup silently disagrees with its own creation path.
Fix: UpdateEntity's handler/validation for compositeComponentUpdates - resolve the composite component from entity state by componentPath before validating, then emit AWS's relationship-property ValidationException wording.
Traces: iottwinmaker-composite-relationship-target-component-name-pattern#task#12.

Cause 2 of 3: GetEntity reports a locally defined component property as inherited, and serializes timestamps at sub-millisecond precision (fixture iottwinmaker-entity-component-name-length, step task#10).
AWS: GetEntity (Smithy: GetEntityResponse.components -> ComponentsMap -> ComponentResponse.properties -> PropertyResponse.definition -> PropertyDefinitionResponse). PropertyDefinitionResponse.isInherited is documented as "A Boolean value that specifies whether the property definition is inherited from a parent entity", so a property defined directly in the entity's own component update must come back isInherited=false. GetEntityResponse.creationDateTime/updateDateTime are @required Timestamp members; the recording shows them asserted as shaped epoch-second values rather than the sub-millisecond floats the emulator emits.
Emulator: returns isInherited=true for a property the request defined locally on the component, and emits creationDateTime/updateDateTime with microsecond-resolution fractional seconds.
Why: a client that keys off isInherited to decide which properties it may edit treats its own locally defined property as read-only inherited state, and timestamp fields do not round-trip at the precision AWS serializes.
Fix: GetEntity's response serializer/state projection - set isInherited from whether the definition came from the parent entity rather than defaulting it true, and round response timestamps to AWS's precision.
Note: open issues 20261229T213846Z-iottwinmaker-getentity-marks-locally-defined-properties-inherited-and.md and 20261229T213846Z-iottwinmaker-response-timestamps-are-serialized-at-sub-millisecond.md describe the same shapes of defect, but neither carries this fixture/step as its replay key, so this cluster is filed here.
Traces: iottwinmaker-entity-component-name-length#task#10.

Cause 3 of 3: GetPropertyValue validates tabularConditions.propertyFilters operator against a hard-coded operator set instead of the modeled pattern constraint, with non-AWS wording (fixture iottwinmaker-tabular-property-filter-operator-pattern, step task#10; same cause at task#11).
AWS: GetPropertyValue (Smithy: input member tabularConditions -> TabularConditions.propertyFilters -> PropertyFilter; PropertyFilter.operator targets String with @length min 1 max 256 and @pattern ".*"; error ValidationException @httpError 400). An operator containing a line feed fails the modeled ".*" pattern, and AWS answers HTTP 400 with the standard constraint message "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; variable parts are the rejected value from the request, the member path ("tabularConditions.propertyFilters.<n>.member.operator", index from the request) and the pattern from the model.
Emulator: HTTP 400 with "tabularConditions.propertyFilters operator <value> is not one of = != < <= > >=" - an invented enumeration check with no member path, no index and no pattern citation.
Why: a client parsing AWS's constraint message (member path, offending value, violated pattern) gets none of those, and the emulator's enumeration would also reject operators AWS's ".*" pattern accepts, so the validation boundary itself differs.
Fix: GetPropertyValue's input validation - apply PropertyFilter.operator's modeled @length/@pattern constraints and emit the standard "N validation error detected" ValidationException wording with the member path.
Traces: iottwinmaker-tabular-property-filter-operator-pattern#task#10, iottwinmaker-tabular-property-filter-operator-pattern#task#11.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (265/298 steps passed, 18 divergence clusters; the three below are the only clusters with no owning issue and no stub).

Cause 1 - iottwinmaker-composite-relationship-target-component-name-pattern#task#12, UpdateEntity, expected 400 / actual 400:
  $.message expected 'Relationship property: peer is not supported in CompositeComponent: assembly/part in Component: assembly/part'
  $.message actual   'compositeComponentUpdates.assembly/part updates composite component assembly/part, which is not there'

Cause 2 - iottwinmaker-entity-component-name-length#task#10, GetEntity, expected 200 / actual 200:
  $.components.<componentName>.properties.Pressure.definition.isInherited expected False, got True
  $.creationDateTime expected a shaped timestamp, got 1798749823.442017
  $.updateDateTime   expected a shaped timestamp, got 1798749823.442017

Cause 3 - iottwinmaker-tabular-property-filter-operator-pattern#task#10 (and #task#11), GetPropertyValue, expected 400 / actual 400:
  $.message expected "1 validation error detected: Value '=\n' at 'tabularConditions.propertyFilters.1.member.operator' failed to satisfy constraint: Member must satisfy regular expression pattern: .*"
  $.message actual   'tabularConditions.propertyFilters operator =\n is not one of = != < <= > >='

Model references: Smithy UpdateEntity (compositeComponentUpdates, ValidationException 400), GetEntity (GetEntityResponse.creationDateTime/updateDateTime @required Timestamp; PropertyDefinitionResponse.isInherited doc 'inherited from a parent entity'), GetPropertyValue (PropertyFilter.operator @length 1..256 @pattern '.*', ValidationException 400).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture iottwinmaker-composite-relationship-target-component-name-pattern through step task#12 - create a workspace, a component type with a relationship property, an entity with a component carrying composite component 'assembly/part', then call UpdateEntity with a compositeComponentUpdates entry keyed 'assembly/part' whose propertyUpdates set the relationship property to an unsupported target. Compare $.message with AWS's 'Relationship property: ... is not supported in CompositeComponent: ... in Component: ...'.
4. Cause 2: replay fixture iottwinmaker-entity-component-name-length through step task#10 - CreateEntity with a component whose properties are defined inline, then GetEntity and inspect $.components.<name>.properties.<prop>.definition.isInherited (must be false) and the precision of $.creationDateTime / $.updateDateTime.
5. Cause 3: replay fixture iottwinmaker-tabular-property-filter-operator-pattern through steps task#10 and task#11 - call GetPropertyValue with tabularConditions.propertyFilters[1].operator set to a value containing a line feed and compare $.message with AWS's '1 validation error detected: ... Member must satisfy regular expression pattern: .*'.
