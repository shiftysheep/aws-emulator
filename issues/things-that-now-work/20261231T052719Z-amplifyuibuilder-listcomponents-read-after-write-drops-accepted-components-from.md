Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-create-component-type-length-unenforced
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-create-component-type-length-unenforced
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realEmpty1a2c5884"]
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realOverc934492f"]
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 462a0449491076cafba1e4d496f8d3e49a422233

# ListComponents read-after-write drops accepted components from the entities listing

> _Note: this issue was identified against the code base at commit `462a0449491076cafba1e4d496f8d3e49a422233`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListComponents

## Description
This issue carries 1 cause.

Cause 1 of 1: ListComponents answers HTTP 200 with an entities list that omits every component the service accepted a create for earlier in the same app/environment, so read-after-write silently under-reports state (fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8).

AWS: Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json) models ListComponents as GET /app/{appId}/environment/{environmentName}/components, success 200 (codeDefaulted), @readonly, @paginated {inputToken nextToken, outputToken nextToken, pageSize maxResults, items entities}; input appId/environmentName are @httpLabel @required and maxResults targets ListEntityLimit @range min 1 max 100; modeled errors are InvalidParameterException (client, httpError 400) and InternalServerException (server, httpError 500). Output member `entities` is @required and targets ComponentSummaryList, i.e. exactly one ComponentSummary per component that exists in that app/environment; ComponentSummary's appId, environmentName, id (Uuid), name (ComponentName @length 1..255) and componentType (ComponentType @length 1..255) are all @required. CreateComponent (POST on the same URI, success 200, componentToCreate bound as the @httpPayload CreateComponentData; errors InvalidParameterException 400 / ResourceConflictException 409 / ServiceQuotaExceededException 402 / InternalServerException 500) is the only way those entities come to exist. Recorded behavior only for the creates that populate this listing: the recording shows the AWS frontend ADMITS a CreateComponent whose componentToCreate.componentType is the empty string and one whose componentType runs one character past ComponentType's modeled 255 maximum, answering each 200 with the created Component — so when the listing runs, AWS enumerates a ComponentSummary row for both. No modeled error corresponds to either acceptance, so the acceptance itself is recorded behavior only; what the model does require is that `entities` carry a row per existing component.

Emulator: the listing step is answered HTTP 200 — no status or error code diverges — but $.entities carries neither component. The replay reports $.entities[name="<empty-componentType component>"]: missing (expected a ComponentSummary with id, name, appId, environmentName, createdAt, modifiedAt; got None) and $.entities[name="<over-length-componentType component>"]: missing (expected the same members plus the submitted componentType string; got None). Upstream in the same fixture the emulator answered both CreateComponent calls HTTP 400 from its request-validation layer (steps task#4/task#5, reported as a separate cluster owned by 20261229T225532Z-amplifyuibuilder-refuses-requests-aws-accepts-modeled-length-and.md and NOT re-filed here), so no component ever entered state and the read-back enumerates an app/environment the emulator believes is empty. The component names, ids and timestamps in the recording are per-run generated values and are not part of the requirement.

Why: the divergence is invisible at the call site. A caller gets a well-formed 200 with the @required entities member present, not an error, so a design-source importer reconciling what it just pushed, or a CI step that lists before exporting, concludes the components do not exist and either re-creates them (duplicating work, or colliding with a 409 once the create path is fixed) or reports the import as having produced nothing. A caller paginating with nextToken sees a consistent, shorter corpus with no signal that rows were dropped at write time.

Fix: this is a state consequence of the component-create path, not a defect in the listing's own serializer. It belongs in CreateComponent's request-validation step in this service's validation layer — the ComponentType length check applied to componentToCreate.componentType, both its lower bound against the empty string and its upper bound against a 256-character value — which must stop refusing what the recorded frontend admits. Once the creates are admitted and the components enter this service's component state, ListComponents' handler and serializer need no separate change; the listing is the observable that proves the state is wrong.

Related but NOT covering: open issues 20261231T004232Z-amplifyuibuilder-listcomponents-omits-components-whose-creation-the-emulator.md and 20261229T235159Z-amplifyuibuilder-listcomponents-omits-components-whose-creates-the-emulator-refused.md describe this same behavior, but their recorded Issue-Key entries embed the per-run generated component names of earlier runs (Sim2realEmpty04092d81/Sim2realOverac2e3605 and Sim2realEmpty20ed6c9e/Sim2realOverc230cc81) rather than the names this replay exercised, so the replay reports this cluster as unowned (owned_by []) and re-replaying either pointer does not gate this step. Open issue 20261229T225532Z-amplifyuibuilder-refuses-requests-aws-accepts-modeled-length-and.md owns the upstream create refusals but not this listing step.

Traces: amplifyuibuilder-create-component-type-length-unenforced#task#8 (ListComponents, service amplifyuibuilder).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, bootstrap_signal false, steps_total 234, steps_passed 201, steps_mismatched 27, steps_blocked 6, score_pct 85.9, divergence_count 18).

Divergence cluster (verdict "mismatch", stub_path "", owned_by []):
  divergence_key: service=amplifyuibuilder|ListComponents|status=200->200|keys=$.entities[name="Sim2realEmpty1a2c5884"],$.entities[name="Sim2realOverc934492f"]
  fixture_id: amplifyuibuilder-create-component-type-length-unenforced
  step_key: task#8
  operation: ListComponents, service: amplifyuibuilder
  expected_status 200 / actual_status 200
  affected_count 1 (amplifyuibuilder-create-component-type-length-unenforced#task#8)
  detail:
    $.entities[name="<empty-componentType component>"]: missing (expected {id, name, appId, environmentName, createdAt, modifiedAt}, got None)
    $.entities[name="<over-length-componentType component>"]: missing (expected {id, name, appId, environmentName, createdAt, modifiedAt, componentType}, got None)

Expected vs actual: AWS returns 200 whose @required entities list holds one ComponentSummary per component created in that app/environment — here both. The emulator returns 200 whose entities list holds neither. Nothing about the status, error code or error message differs; the entire divergence is the absent rows. The literal names, ids and timestamps quoted above are per-run values used only to identify the cluster and are not requirements.

Context from the same fixture: steps task#4 and task#5 (CreateComponent) were answered HTTP 400 by the emulator where the recording shows HTTP 200 with the created Component — a separate cluster, owned by 20261229T225532Z-amplifyuibuilder-refuses-requests-aws-accepts-modeled-length-and.md.

Model evidence (smithy_query, model_path=services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  - ListComponents: GET /app/{appId}/environment/{environmentName}/components, code 200 (codeDefaulted), readonly true, paginated {inputToken nextToken, outputToken nextToken, pageSize maxResults, items entities}; errors InternalServerException (server, 500), InvalidParameterException (client, 400).
  - ListComponentsResponse.entities: required true -> ComponentSummaryList; nextToken -> String.
  - ComponentSummary: appId required, environmentName required, id required -> Uuid, name required -> ComponentName @length 1..255, componentType required -> ComponentType @length 1..255.
  - ComponentType: string, @length min 1 max 255.
  - CreateComponent: POST on the same URI, code 200 (codeDefaulted), componentToCreate httpPayload+required -> CreateComponentData; errors 500/400/409/402. No modeled error describes refusing the componentType values the recording shows accepted.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout, then replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Observe the divergence cluster service=amplifyuibuilder|ListComponents|status=200->200 at fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8 (operation ListComponents, service amplifyuibuilder, owned_by []).
3. By hand against the emulator's data listener:
   a. Create an app and a backend environment so an appId and environmentName exist (fixture steps setup#1..task#3 do this).
   b. POST /app/<appId>/environment/<env>/components with componentToCreate.componentType set to the empty string, all other required members well-formed. AWS answers 200 with the created Component; the emulator answers 400.
   c. POST the same URI again with componentToCreate.componentType one character longer than 255. AWS answers 200; the emulator answers 400.
   d. GET /app/<appId>/environment/<env>/components.
4. Expected: HTTP 200 whose entities list carries a ComponentSummary (id, name, appId, environmentName, createdAt, modifiedAt, and componentType where set) for BOTH components created in 3b and 3c.
   Actual: HTTP 200 whose entities list carries neither row.
5. Re-replay amplifyuibuilder-create-component-type-length-unenforced#task#8 and require it to pass before closing this issue.
