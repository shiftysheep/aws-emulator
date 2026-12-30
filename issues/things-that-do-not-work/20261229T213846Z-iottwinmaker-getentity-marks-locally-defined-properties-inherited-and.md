Issue-Source: trace-sweep-divergence
Issue-Trace: iottwinmaker-entity-component-property-group-name-length-bound
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iottwinmaker-entity-component-property-group-name-length-bound iottwinmaker-composite-relationship-target-component-name-pattern iottwinmaker-entity-composite-component-property-name-length iottwinmaker-update-entity-property-configuration-key-pattern
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.components.sensor.properties.reading.definition.isInherited
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.components.assembly.compositeComponents.part
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.components.assembly.properties.serial.definition.isInherited
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.components.mill.properties.Line.definition.isInherited
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.components.tag.properties.label.definition.isInherited
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.components.tag.status.state
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.status.state
Issue-Related: 20261229T213846Z-iottwinmaker-response-timestamps-are-serialized-at-sub-millisecond.md
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iottwinmaker GetEntity marks locally defined properties inherited and leaves components UPDATING

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEntity

## Description
Five net-new causes in the GetEntity response projection: the emulator reports every component property definition as inherited, never settles a component's status back to ACTIVE after an update, and omits composite components from the component it hangs them under. No open iottwinmaker issue covers the GetEntity response body.

AWS: Smithy: GetEntity returns `components` (ComponentsMap of ComponentResponse). ComponentResponse.properties values carry a PropertyDefinitionResponse whose @required `isInherited` is documented as "A Boolean value that specifies whether the property definition is inherited from a parent entity" -- i.e. it marks inheritance through a parent component type's extendsFrom chain, NOT the fact that a property comes from the component type the component instantiates. ComponentResponse.status targets Status{state: State}, State being one of CREATING/UPDATING/DELETING/ACTIVE/ERROR, and ComponentResponse.compositeComponents is a CompositeComponentResponse map of ComponentSummary keyed by Name. Recorded behavior: for a property the component's own component type declares directly, AWS returns isInherited false; once an UpdateEntity has settled, both the entity's `status.state` and the component's `status.state` read ACTIVE; and a composite component created under a component appears in that component's `compositeComponents` map with componentName, componentPath, componentTypeId and status{state ACTIVE, error {}}.
Emulator: returns isInherited true for those same locally declared properties; leaves `status.state` and `components.<name>.status.state` at UPDATING after an UpdateEntity has returned; and returns no `compositeComponents` entry at all on the parent component.
Why: isInherited is how a client decides whether a property definition may be overridden or updated on the entity -- reporting it true for every property makes the entire definition look read-only/parent-owned, so tooling that filters out inherited definitions shows an empty property set and refuses edits AWS allows. A component stuck in UPDATING makes any client that polls for ACTIVE before its next call (the documented pattern for this service) hang or time out. A missing compositeComponents map means a composite component a client just created is invisible on read-back, so it cannot be navigated, updated or deleted.
Fix: the GetEntity response projection in the iottwinmaker crate (the state-to-ComponentResponse mapper, plus the entity/component status transition in the UpdateEntity handler) -- derive isInherited from the component type's extendsFrom chain rather than defaulting it to true, transition entity and component status to ACTIVE when an update completes, and populate compositeComponents from the stored composite components.

Cause 1 of 5: isInherited is true for a property declared directly on the component's own component type. Fixture iottwinmaker-entity-component-property-group-name-length-bound step task#8 ($.components.sensor.properties.reading.definition.isInherited expected False, got True).
Cause 2 of 5: the same defect for a composite-component property. Fixture iottwinmaker-entity-composite-component-property-name-length step task#12 ($.components.mill.properties.Line.definition.isInherited expected False, got True).
Cause 3 of 5: the same defect after UpdateEntity, read back twice. Fixture iottwinmaker-update-entity-property-configuration-key-pattern step task#12 ($.components.tag.properties.label.definition.isInherited expected False, got True).
Cause 4 of 5: entity and component status stay UPDATING after UpdateEntity returned. Fixture iottwinmaker-update-entity-property-configuration-key-pattern step task#10 ($.status.state and $.components.tag.status.state expected 'ACTIVE', got 'UPDATING'); this step also carries the isInherited defect.
Cause 5 of 5: the parent component's `compositeComponents` map is empty where the recording has the composite component. Fixture iottwinmaker-composite-relationship-target-component-name-pattern step task#13 ($.components.assembly.compositeComponents.part missing -- expected componentName 'part', componentPath 'assembly/part', the composite componentTypeId and status {error {}, state ACTIVE}); this step also carries the isInherited defect on $.components.assembly.properties.serial.definition.isInherited.

Traces: the five fixture#step bindings above. These steps additionally report the `creationDateTime`/`updateDateTime` precision defect filed as "iottwinmaker response timestamps are serialized at sub-millisecond precision".

## Evidence
Replay of simparity-wire-aws-v1: 298 steps, 250 passed, 48 mismatched. All five clusters are 200 -> 200 GetEntity mismatches.

Cause 1 -- iottwinmaker-entity-component-property-group-name-length-bound#task#8:
  $.components.sensor.properties.reading.definition.isInherited: value_mismatch (expected False, got True)

Cause 2 -- iottwinmaker-entity-composite-component-property-name-length#task#12:
  $.components.mill.properties.Line.definition.isInherited: value_mismatch (expected False, got True)

Cause 3 -- iottwinmaker-update-entity-property-configuration-key-pattern#task#12:
  $.components.tag.properties.label.definition.isInherited: value_mismatch (expected False, got True)

Cause 4 -- iottwinmaker-update-entity-property-configuration-key-pattern#task#10:
  $.components.tag.status.state: value_mismatch (expected 'ACTIVE', got 'UPDATING')
  $.status.state: value_mismatch (expected 'ACTIVE', got 'UPDATING')
  $.components.tag.properties.label.definition.isInherited: value_mismatch (expected False, got True)

Cause 5 -- iottwinmaker-composite-relationship-target-component-name-pattern#task#13:
  $.components.assembly.compositeComponents.part: missing (expected {'componentName': 'part', 'componentPath': 'assembly/part', 'componentTypeId': 'sim2real.probe.tmcr.part.5ab96065', 'status': {'error': {}, 'state': 'ACTIVE'}}, got None)
  $.components.assembly.properties.serial.definition.isInherited: value_mismatch (expected False, got True)

The component names, property names and component-type ids are per-recording values; the requirements are isInherited false for a locally declared definition, status.state ACTIVE after a settled update, and a populated compositeComponents map.

## Steps to Reproduce
Common setup: CreateWorkspace; CreateComponentType with property definitions declared directly on the type (no extendsFrom) and wait ACTIVE.

Cause 1/2/3: CreateEntity with a component of that type (and, for Cause 2, a composite component), wait ACTIVE, then GetEntity and read components.<name>.properties.<prop>.definition.isInherited -- AWS returns false for a definition the component's own type declares; the emulator returns true.

Cause 4: UpdateEntity(workspaceId, entityId, componentUpdates={'tag': {'propertyUpdates': {...}}}), let it return, then GetEntity and read status.state and components.tag.status.state -- AWS reports ACTIVE; the emulator stays at UPDATING indefinitely.

Cause 5: CreateEntity with components={'assembly': {...}} and a composite component 'part' at componentPath 'assembly/part', then GetEntity and read components.assembly.compositeComponents -- AWS returns the 'part' ComponentSummary; the emulator returns nothing.

Replay fixtures iottwinmaker-entity-component-property-group-name-length-bound (task#8), iottwinmaker-entity-composite-component-property-name-length (task#12), iottwinmaker-update-entity-property-configuration-key-pattern (task#10, task#12) and iottwinmaker-composite-relationship-target-component-name-pattern (task#13).
