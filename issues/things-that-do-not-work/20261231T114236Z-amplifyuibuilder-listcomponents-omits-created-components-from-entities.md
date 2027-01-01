Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-create-component-type-length-unenforced
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-create-component-type-length-unenforced
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realEmpty2698d2d3"]
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realOver2b541fbd"]
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: b3224e40ac4ec91d12294c47bff09b304b01404c

# amplifyuibuilder ListComponents omits created components from entities

> _Note: this issue was identified against the code base at commit `b3224e40ac4ec91d12294c47bff09b304b01404c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListComponents

## Description
This issue carries 1 cause.

Cause 1 of 1: ListComponents answers HTTP 200 but its `entities` list does not contain the components the fixture created in the same app/environment earlier in the sequence (fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8).

AWS: ListComponents is GET /app/{appId}/environment/{environmentName}/components, success 200, errors InvalidParameterException (400) and InternalServerException (500) (Smithy: ListComponents, http {method GET, uri /app/{appId}/environment/{environmentName}/components}). Its output member `entities` is @required and targets ComponentSummaryList; every component stored in that app/environment is reported as one ComponentSummary, whose members appId, environmentName, id, name and componentType are all @required (Smithy: ComponentSummary; ComponentName and ComponentType are each @length min 1 max 255), and the recording additionally carries createdAt and modifiedAt on each row. Recorded behavior only for the preceding creates: the recording shows the fronting layer admitting a CreateComponent whose componentToCreate.componentType is the empty string and one whose componentType runs one character past ComponentType's modeled 255 maximum (Smithy: CreateComponent POST on the same URI, componentToCreate @httpPayload @required -> CreateComponentData, success 200), so by the time this listing is issued both components exist and both must appear in entities.

Emulator: the listing is HTTP 200, but the ComponentSummary rows for BOTH of those components are absent from $.entities — the replay reports $.entities[name="<empty-componentType component>"] missing (expected an object with id, name, appId, environmentName, createdAt, modifiedAt; got None) and $.entities[name="<over-long-componentType component>"] missing (expected the same plus componentType; got None). No status or error divergence: the emulator returns 200 with a short list. The names, ids, appId and environmentName in the recorded expectations are per-run generated values and are not part of the requirement; the requirement is that every component the preceding creates stored is listed.

Why: a client that creates components and then enumerates them to render, update or export its UI library sees a listing that silently omits entities the service holds. There is no error anywhere in the read path, so the caller concludes those components do not exist and will either re-create them (hitting a conflict) or skip them in a codegen/export pass. This is the read-side half of the same fault: the emulator's CreateComponent refuses bodies AWS admits, so the listing it later serves is consistent with its own refusal rather than with AWS's state.

Fix: the component state this service keeps for an app/environment, reached through CreateComponent's request-validation step — the body-member length checks applied to componentToCreate.componentType (empty string and one character past the modeled maximum) must not refuse what the recorded frontend admits, after which ListComponents' handler will enumerate the stored components without change. No change is expected in ListComponents' own serializer.

Related but NOT covering: the open issue 20261229T225532Z-amplifyuibuilder-refuses-requests-aws-accepts-modeled-length-and.md describes the same family of over-enforced length bounds and names a ListComponents consequence, but its recorded replay keys are pinned to the component names of an earlier run, so this cluster is reported un-owned (owned_by []) and its replay key is carried by no open issue. Closing that issue does not re-run this step; this issue exists to carry the key.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, bootstrap_signal false; 201/234 steps passed, 27 steps mismatched, 18 divergence clusters). This cluster is the only one reported with owned_by [] and stub_path "":

  divergence_key: service=amplifyuibuilder|ListComponents|status=200->200|keys=$.entities[name="Sim2realEmpty2698d2d3"],$.entities[name="Sim2realOver2b541fbd"]
  fixture_id: amplifyuibuilder-create-component-type-length-unenforced
  step_key: task#8   (affected_count 1)
  verdict: mismatch, expected_status 200, actual_status 200
  detail:
    $.entities[name="<empty-componentType component>"]: missing — expected {'id': '{{empty_id}}', 'name': <generated>, 'appId': <generated>, 'environmentName': <generated>, 'createdAt': '<shaped-not-asserted>', 'modifiedAt': '<shaped-not-asserted>'}, got None
    $.entities[name="<over-long-componentType component>"]: missing — expected the same members plus 'componentType': a 256-character type string, got None

Upstream in the same fixture (reported separately and owned): service=amplifyuibuilder|CreateComponent|status=200->400 at steps task#4/task#5, where the create of each of those two components is answered 400 instead of 200 and every Component member comes back missing — which is why the listing is short.

Model (smithy_query on services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  - ListComponents: GET /app/{appId}/environment/{environmentName}/components, success code 200 (defaulted), @paginated (inputToken nextToken / pageSize maxResults / items entities), errors InvalidParameterException 400, InternalServerException 500; output entities @required -> ComponentSummaryList.
  - ComponentSummary: appId, environmentName, id, name, componentType all @required; name -> ComponentName @length 1..255; componentType -> ComponentType @length 1..255.
  - CreateComponent: POST on the same URI, componentToCreate @httpPayload @required -> CreateComponentData, success 200 (defaulted), errors InvalidParameterException 400 / ResourceConflictException 409 / ServiceQuotaExceededException 402 / InternalServerException 500. No modeled error covers the recorded ACCEPTANCE of an empty or over-long componentType, so that non-enforcement is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Observe the divergence cluster service=amplifyuibuilder|ListComponents|status=200->200 at fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8.
3. By hand: create an app and a backend environment, then POST /app/<appId>/environment/<env>/components twice — once with componentToCreate.componentType set to the empty string, once with componentToCreate.componentType one character longer than 255 — all other required members of CreateComponentData well-formed. AWS answers each 200 with the created Component; the emulator answers 400 (steps task#4/task#5).
4. GET /app/<appId>/environment/<env>/components. Expect entities to contain one ComponentSummary per created component (appId, environmentName, id, name, componentType, plus createdAt/modifiedAt as recorded). The emulator answers 200 with both rows absent.
5. The step passes on re-replay only when the listing reports both components; replay key amplifyuibuilder-create-component-type-length-unenforced#task#8.
