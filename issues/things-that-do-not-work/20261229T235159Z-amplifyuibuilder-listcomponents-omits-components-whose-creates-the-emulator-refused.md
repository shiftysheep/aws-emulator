Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-create-component-type-length-unenforced
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-create-component-type-length-unenforced
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realEmpty20ed6c9e"]
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realOverc230cc81"]
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: deddbcabfdb0924307012d8625a2d590b0d41eba

# ListComponents omits components whose creates the emulator refused, so the listing under-reports app state

> _Note: this issue was identified against the code base at commit `deddbcabfdb0924307012d8625a2d590b0d41eba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListComponents

## Description
This issue carries 1 cause.

Cause 1 of 1: ListComponents returns a short entities list — the ComponentSummary rows for the components the fixture created earlier in the sequence are absent entirely (fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8).

AWS: ListComponents is GET /app/{appId}/environment/{environmentName}/components, success 200 (codeDefaulted), modeled errors InvalidParameterException (client, httpError 400) and InternalServerException (server, httpError 500); it is @paginated (inputToken/outputToken nextToken, pageSize maxResults, items entities) and @readonly (Smithy: ListComponents, input appId/environmentName @httpLabel @required, maxResults -> ListEntityLimit @range min 1 max 100). Its output member `entities` is @required and targets ComponentSummaryList, one ComponentSummary per component that exists in that app/environment; ComponentSummary's members appId, environmentName, id (Uuid), name (ComponentName @length 1..255) and componentType (ComponentType @length 1..255) are all @required. Recorded behavior only for the creates that populate this listing: the recording shows the AWS frontend ADMITS a CreateComponent whose componentToCreate.componentType is an empty string and one whose componentType runs one character past ComponentType's modeled 255 maximum — both answered 200 with the created Component — so by the time this step runs, AWS's state holds both components and the listing enumerates both.

Emulator: the listing is answered HTTP 200, but both of those components are missing from $.entities. The replay reports $.entities[name="<empty-componentType component>"]: missing (expected a ComponentSummary with id, name, appId, environmentName, createdAt, modifiedAt; got None) and $.entities[name="<over-length componentType component>"]: missing (expected the same members plus the submitted componentType string; got None). The two entity names and ids in the recording are per-run generated values and are not part of the requirement — the requirement is that every component the service accepted a create for appears as a row.

Why: a client that creates components and then enumerates them gets a listing that silently omits them. Nothing in the listing signals an error — the status is 200 and entities is present — so the caller concludes the components do not exist and either re-creates them (duplicating work, or colliding once the create is fixed) or reports the import as having produced nothing. Read-after-write is broken for exactly the components whose creates the emulator refused, and the omission is invisible at the ListComponents call site.

Fix: this is a state consequence of the component-creation path, not of the listing's own serializer: the creates must be admitted so the components exist in this service's component state, after which ListComponents enumerates them. The component-create request-validation step in the amplifyuibuilder service's validation layer is the component to change (the ComponentType length check applied to componentToCreate.componentType, both its lower bound against an empty string and its upper bound against a 256-character value); ListComponents' handler and serializer are expected to need no change once the entities are present.

Related but NOT covering: open issue 20261229T225532Z-amplifyuibuilder-refuses-requests-aws-accepts-modeled-length-and.md describes the same family of over-strict length enforcement and even names a ListComponents consequence, but its recorded replay keys embed the entity names from an earlier run (Sim2realEmpty11844811 / Sim2realOver455f9902) rather than this cluster's, so the replay reports this cluster as unowned (owned_by []) and re-replaying that issue's pointer does not exercise this step. It is filed here so the ListComponents step is gated in its own right. Open issue 20261229T151314Z-amplifyuibuilder-cloudformation-component-form-and-theme-ids-are.md concerns the id SHAPE of created entities and does not cover a missing row.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, bootstrap_signal false, score_pct 79.5, 186/234 steps passed, 42 mismatched, 6 blocked, 22 divergence clusters).

Divergence cluster (verdict "mismatch", stub_path "", owned_by []):
  divergence_key: service=amplifyuibuilder|ListComponents|status=200->200|keys=$.entities[name="Sim2realEmpty20ed6c9e"],$.entities[name="Sim2realOverc230cc81"]
  fixture_id: amplifyuibuilder-create-component-type-length-unenforced
  step_key: task#8
  affected_count: 1
  expected_status 200, actual_status 200
  detail:
    $.entities[name="<empty-componentType component>"]: missing (expected {id, name, appId, environmentName, createdAt, modifiedAt}, got None)
    $.entities[name="<over-length componentType component>"]: missing (expected {id, name, appId, environmentName, createdAt, modifiedAt, componentType}, got None)
  (The literal names/ids/timestamps in the recording are per-run generated values quoted here only to identify the cluster; the requirement is the presence of a row per accepted component.)

Upstream steps in the same fixture, for context: task#4 and task#5 (CreateComponent) are answered HTTP 400 by the emulator where the recording shows HTTP 200 with the created Component — those steps are owned by 20261229T225532Z-amplifyuibuilder-refuses-requests-aws-accepts-modeled-length-and.md and are NOT re-filed here.

Model (smithy_query on services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  - ListComponents: GET /app/{appId}/environment/{environmentName}/components, success 200 (codeDefaulted), readonly, paginated {inputToken nextToken, outputToken nextToken, pageSize maxResults, items entities}; errors InvalidParameterException (client, 400), InternalServerException (server, 500).
  - ListComponentsResponse.entities: @required -> ComponentSummaryList; nextToken -> String.
  - ComponentSummary: appId @required, environmentName @required, id @required -> Uuid, name @required -> ComponentName @length 1..255, componentType @required -> ComponentType @length 1..255.
  - ComponentType: string, @length min 1 max 255.
  The non-enforcement of that componentType bound by the recorded frontend is recorded behavior only; no modeled error describes the acceptance.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Observe the divergence cluster service=amplifyuibuilder|ListComponents|status=200->200 at fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8.
3. By hand: POST /app/<appId>/environment/<env>/components with componentToCreate.componentType set to the empty string (all other required members well-formed), and again with componentToCreate.componentType one character longer than 255. AWS answers 200 with the created Component for both.
4. GET /app/<appId>/environment/<env>/components and inspect $.entities: both components must appear as ComponentSummary rows carrying id, name, appId, environmentName, createdAt, modifiedAt (and componentType for the over-length one). The emulator answers 200 with neither row present.
5. Re-replay amplifyuibuilder-create-component-type-length-unenforced#task#8 and require it to pass before closing this issue.
