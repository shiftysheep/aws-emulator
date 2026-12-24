Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-codegen-job-start-and-read
Issue-Step: setup#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-codegen-job-start-and-read amplifyuibuilder-component-list-membership amplifyuibuilder-component-update-then-export
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateComponent|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|StartCodegenJob|2xx->2xx|$.id
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 77358dd75b76d0c136cf8fce584798309e492626

# CreateComponent and StartCodegenJob mint resource ids outside the recorded identifier shape

> _Note: this issue was identified against the code base at commit `77358dd75b76d0c136cf8fce584798309e492626`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
This issue carries TWO causes. Both are the same fault — the shared id minter behind this crate's `Uuid` members hands back an identifier that is not an instance of the identifier shape the recorded AWS create response carries — reached through two different create operations. A fixer must close BOTH before submitting.

Cause 1 of 2: CreateComponent answers 200 with a Component payload whose `$.id` is not an acceptable instance of the recorded identifier shape. Fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2 (cluster of 4 steps).
  AWS: recorded behavior only. Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json): CreateComponent is POST /app/{appId}/environment/{environmentName}/components, http code 200 (codeDefaulted), @idempotent, input { appId @httpLabel @required, environmentName @httpLabel @required, clientToken @httpQuery(clientToken) @idempotencyToken, componentToCreate @httpPayload @required -> CreateComponentData }, output { entity @httpPayload -> Component }, errors InternalServerException(500), InvalidParameterException(400), ResourceConflictException(409), ServiceQuotaExceededException(402). Because the output's single member is @httpPayload, the response body IS the Component, so the asserted `$.id` is `Component$id`: @required targeting `Uuid`, doc "The unique ID of the component." Shape `Uuid` is a bare {"type": "string"} — no @length, no @pattern, no format trait — so the model states NOTHING about an id's spelling and the recorded wire is the only source of the requirement. The corpus records the create response's `id` as a shaped value (`<shaped-not-asserted>`) and asserts the served value against that shape rather than against one run's literal. The recorded status is 200 and every other Component member agrees with the recording.
  Emulator: answers 200 with the component payload, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got '65125117-f44d-4a44-9b02-0b6dc4dc16b4')`. That literal is THIS run's value and is NOT itself the requirement; it is quoted only to identify the value space the emulator draws from — a canonical lower-case RFC 4122 version-4 UUID (8-4-4-4-12 hex with the version and variant nibbles set) minted by the service's one shared id minter. No other key diverges and the status does not diverge (expected 200, actual 200).
  Why: the id a create hands back is the only handle a client has on the new component. GetComponent, UpdateComponent and DeleteComponent all address it through the @httpLabel `id` in their URIs, ListComponents and ExportComponents project it, and the component ARN the tagging surface parses is built from it. A client that stores the create's id, or that correlates it against ids recorded from the real service, is handed an identifier from a different value space than AWS issues, so request sequences recorded against AWS do not replay.
  Fix: the component create handler's id minting and the Component payload serializer that reports it — specifically the shared minter the create calls in services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs (`mint_unused_id` / `next_uuid`), not the handler's own body assembly.
  Traces: amplifyuibuilder-codegen-job-start-and-read#setup#2, plus the other members of the same cluster amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2.

Cause 2 of 2: StartCodegenJob answers 200 with a CodegenJob payload whose `$.id` is not an acceptable instance of the recorded identifier shape. Fixture amplifyuibuilder-codegen-job-start-and-read, step task#3 (cluster of 1).
  AWS: recorded behavior only. Smithy (same model): StartCodegenJob is POST /app/{appId}/environment/{environmentName}/codegen-jobs, http code 200 (codeDefaulted), input { appId @httpLabel @required -> AppId @length(1,20) @pattern(^d[a-z0-9]+$), environmentName @httpLabel @required, clientToken @httpQuery(clientToken) @idempotencyToken, codegenJobToCreate @httpPayload @required -> StartCodegenJobData }, output { entity @httpPayload -> CodegenJob }, errors InternalServerException(500), InvalidParameterException(400), ThrottlingException(429). The response body IS the CodegenJob, so the asserted `$.id` is `CodegenJob$id`: @required targeting the same unconstrained `Uuid`, doc "The unique ID for the code generation job." Again the model constrains nothing about the spelling, so the recording's shaped value is the only requirement; the recorded status is 200.
  Emulator: answers 200 with the codegen-job payload, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got '652e17f8-be0c-4b6a-bd89-d0ddd526bb8a')`. Again the literal is a per-run value, not a requirement — it identifies the value space (a canonical lower-case version-4 UUID from the same shared minter). Status does not diverge (expected 200, actual 200) and no other key diverges.
  Why: GetCodegenJob and ListCodegenJobs address and project this id, and the tagging surface builds the codegen-job ARN from it. A client that records a job id against AWS and replays the poll sequence against the emulator — exactly what this fixture records (start, then read) — gets an id from a value space AWS does not issue.
  Fix: the codegen-job start handler's id minting and the CodegenJob payload serializer — again the shared minter in services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs (`mint_unused_id` / `next_uuid`), which is the one place this fault lives for both causes.
  Traces: amplifyuibuilder-codegen-job-start-and-read#task#3.

Hypothesis (both causes): the identifier the recorded wire carries for a newly created resource of this service is not drawn the way the emulator draws one, so the minted value is not an instance of the recorded identifier shape. Neither the model nor the recording states the generator, so only the divergence itself is asserted.

Related open issues that do NOT cover these causes: "CreateForm mints a form id outside the recorded identifier shape" (20261220T135452Z-amplifyuibuilder-createform-mints-a-form-id-outside-the-recorded--r2.md) carries the SAME fault in the SAME shared minter, but only for CreateForm, and the replay reports it as owning only amplifyuibuilder-form-create-list-export#task#2; it does not carry either replay key filed here, and the replay reports BOTH clusters here with an EMPTY `owned_by` and an EMPTY `stub_path`. "CreateForm body-rejection document words the admitted enum values differently from the recorded refusal" (20261213T022536Z-...) is a different fault on a different operation and owns its own replay key. A resolved issue never covers a failure, so the fixed entries "Generated resource ids in CreateComponent and StartCodegenJob responses diverge from the recorded wire" (20261212T101707Z-...) and "CreateForm mints a form id outside the recorded identifier shape" (20261217T045535Z-...) do not cover these either — the corpus still reports both clusters as diverging.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :45859 data listener accepts"), bootstrap_signal false, 16 fixtures replayed, 138 steps total, 131 passed, 7 mismatched, 0 blocked, 0 errored, score 94.9%, 4 divergence clusters. amplifyuibuilder is serving (get_bootstrap_status reports an EMPTY pending list, so no amplifyuibuilder bootstrap gap is outstanding).

Cause 1 cluster (this issue's representative binding):
- operation CreateComponent, service amplifyuibuilder, fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2
- divergence_key: service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200 (the status MATCHES)
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got '65125117-f44d-4a44-9b02-0b6dc4dc16b4')"
- affected_count 4: amplifyuibuilder-codegen-job-start-and-read#setup#2, amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2
- stub_path empty; owned_by EMPTY (no open issue carries this replay key)

Cause 2 cluster:
- operation StartCodegenJob, service amplifyuibuilder, fixture amplifyuibuilder-codegen-job-start-and-read, step task#3
- divergence_key: service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got '652e17f8-be0c-4b6a-bd89-d0ddd526bb8a')"
- affected_count 1: amplifyuibuilder-codegen-job-start-and-read#task#3
- stub_path empty; owned_by EMPTY

Expected vs actual, both causes: expected an `id` that is an instance of the shape the recorded 200 create response carries; actual a store-minted canonical version-4 UUID. The status, the error-free outcome and every other member of the Component / CodegenJob payload agree with the recording, so the divergence is confined to the identifier's value space. The quoted UUIDs are per-run values and are not themselves requirements.

Model evidence (smithy_query, model_path services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
- CreateComponent: POST /app/{appId}/environment/{environmentName}/components, code 200 (codeDefaulted), @idempotent, output { entity @httpPayload -> Component }.
- StartCodegenJob: POST /app/{appId}/environment/{environmentName}/codegen-jobs, code 200 (codeDefaulted), output { entity @httpPayload -> CodegenJob }.
- shape Component: member `id` @required -> Uuid, doc "The unique ID of the component."
- shape CodegenJob: member `id` @required -> Uuid, doc "The unique ID for the code generation job."
- shape Uuid: { "type": "string" } — no @length, no @pattern, no format trait, so the model constrains nothing about an id's spelling and the recording is the only source of the requirement.

Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs (3108 lines) holds the one shared minter for every resource addressed by (appId, environmentName, id) — `mint_unused_id`, drawing candidates from `next_uuid` — so the component id and the codegen-job id come from the same generator, which is why these two causes are bundled as one fault.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it (the replay reports /__admin/health 200 and the data listener accepting).
2. Replay fixture amplifyuibuilder-codegen-job-start-and-read from trace set simparity-wire-aws-v1.
3. Step setup#2 issues POST /app/{appId}/environment/{environmentName}/components with a valid componentToCreate payload. The emulator answers 200 and the response payload's `$.id` fails the corpus's shaped-id assertion: detail "$.id: value_mismatch (expected '<shaped-not-asserted>', got '<a version-4 UUID minted by the store>')". verdict mismatch, expected status 200, actual status 200, sole diverging key `$.id`; cluster key service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id, 4 steps affected.
4. Step task#3 of the same fixture issues POST /app/{appId}/environment/{environmentName}/codegen-jobs with a valid codegenJobToCreate payload. The emulator answers 200 and the CodegenJob payload's `$.id` fails the same shaped-id assertion; cluster key service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id, 1 step affected.
5. After a fix, re-replay BOTH bindings to confirm each served id is an instance of the recorded identifier shape: amplifyuibuilder-codegen-job-start-and-read#setup#2 (and its cluster siblings amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2) and amplifyuibuilder-codegen-job-start-and-read#task#3, and that the subsequent read/list/export steps of those fixtures still pass.
