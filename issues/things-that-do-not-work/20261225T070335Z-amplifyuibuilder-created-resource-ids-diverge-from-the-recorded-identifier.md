Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-codegen-job-start-and-read
Issue-Step: setup#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-codegen-job-start-and-read amplifyuibuilder-component-list-membership amplifyuibuilder-component-update-then-export amplifyuibuilder-form-create-list-export
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateComponent|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|StartCodegenJob|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|CreateForm|2xx->2xx|$.id
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 628d8028b152713ca64c9e362c800141ce89d744

# Created resource ids diverge from the recorded identifier shape on all three create paths

> _Note: this issue was identified against the code base at commit `628d8028b152713ca64c9e362c800141ce89d744`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
This bundle carries THREE causes that share one fault: the identifier the emulator mints for a newly created resource is not an acceptable instance of the identifier shape the recorded create response carries. All three must be closed before this issue is submitted. They are bundled because all three creates of this service draw their id from one shared minter, so one correction closes all three — but each has its own replay key and each must be re-replayed.

Shared root cause. Each of the three operations returns its resource as the HTTP payload (Smithy: CreateComponent output member `entity` @httpPayload -> Component; StartCodegenJob output `entity` @httpPayload -> CodegenJob; CreateForm output `entity` @httpPayload -> Form), so the asserted `$.id` is the resource's own identifier at the top level of the body. The model constrains that member only as `Component$id` / `CodegenJob$id` / `Form$id`, each @required targeting `Uuid`, and shape `Uuid` is a bare {"type":"string"} with NO @length, NO @pattern and no format trait (smithy_query query=shape shape=Component,Form,CodegenJob,Uuid), so the model states no id format at all and this is RECORDED BEHAVIOR ONLY: the corpus records the create response's `id` as a shaped value (`<shaped-not-asserted>`) and asserts the served value against that shape rather than against one run's literal. On every one of the three clusters the HTTP status (200) and every other member of the body agree with the recording; `$.id` is the sole diverging key. Hypothesis: the identifier the recorded wire carries for a newly created resource of this service is not drawn the way the emulator draws one, so the minted value is not an instance of the recorded identifier shape; neither the model nor the recording states the generator, so only the divergence itself is asserted.

Cause 1 of 3 — CreateComponent returns an `id` the corpus does not accept. Fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2 (cluster of 4).
  AWS: recorded behavior only. A CreateComponent 200 carries the created component's `id` at the top of the payload (Smithy: CreateComponent POST /app/{appId}/environment/{environmentName}/components, code 200 codeDefaulted, output { entity @httpPayload -> Component }; Component$id @required -> Uuid, doc "The unique ID of the component."; Uuid is an unconstrained string). The corpus asserts the served value against the shape the recorded service returned.
  Emulator: answers 200 with the component body, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got '959160f7-a481-48f8-ae9f-25e8e8ac1474')`. That literal is THIS run's value and is NOT the requirement; it is quoted only to identify the value space the emulator draws from — a canonical lower-case RFC 4122 version-4 UUID (8-4-4-4-12 hex with the version and variant nibbles set) minted by the service's one shared id minter. No other key, and not the status, diverges on this step.
  Why: the id a create hands back is the only handle a client has on the new component. GetComponent, UpdateComponent and DeleteComponent all address it through the @httpLabel `id` in their URIs, ListComponents and ExportComponents project it, and the component ARN the tagging surface parses is built from it. A client that stores the create's id, or that correlates it against ids recorded from the real service, is handed an identifier from a different value space than AWS issues, so request sequences recorded against AWS do not replay.
  Fix: the component create handler's id minting — specifically the shared minter that create calls, not the handler's own body assembly and not the Component serializer's layout of the rest of the payload.
  Traces: amplifyuibuilder-codegen-job-start-and-read#setup#2, and the cluster's other members amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2.

Cause 2 of 3 — StartCodegenJob returns an `id` the corpus does not accept. Fixture amplifyuibuilder-codegen-job-start-and-read, step task#3 (cluster of 1).
  AWS: recorded behavior only. A StartCodegenJob 200 carries the started job's `id` at the top of the payload (Smithy: StartCodegenJob POST /app/{appId}/environment/{environmentName}/codegen-jobs, output { entity @httpPayload -> CodegenJob }; CodegenJob$id @required -> Uuid, doc "The unique ID for the code generation job."), recorded as a shaped value and asserted as a shape.
  Emulator: answers 200 with the job body, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got '36018cac-d839-4eac-bddc-22e48ee4bc6a')` — again a per-run version-4 UUID from the same shared minter, quoted only to name the value space. Status and the rest of the body agree.
  Why: the job id is the only handle a client has on an asynchronous codegen job; GetCodegenJob is addressed by that id as an @httpLabel and the job's ARN is built from it, so a client replaying or comparing recorded job handles cannot match them.
  Fix: the codegen-job start handler's id minting — the same shared minter as cause 1.
  Traces: amplifyuibuilder-codegen-job-start-and-read#task#3.

Cause 3 of 3 — CreateForm returns an `id` the corpus does not accept. Fixture amplifyuibuilder-form-create-list-export, step task#2 (cluster of 1).
  AWS: recorded behavior only. A CreateForm 200 carries the created form's `id` at the top of the payload (Smithy: CreateForm POST /app/{appId}/environment/{environmentName}/forms, output { entity @httpPayload -> Form }; Form$id @required -> Uuid, doc "The unique ID of the form."), recorded as a shaped value and asserted as a shape.
  Emulator: answers 200 with the form body, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got '215418a0-3028-4a98-b09d-d5928b4db188')` — a per-run version-4 UUID from the same minter, quoted only to name the value space. Status and every other Form member agree.
  Why: GetForm, UpdateForm and DeleteForm address the form by that id as an @httpLabel, ListForms and ExportForms project it, and the form ARN the tagging surface parses is built from it, so the whole addressing space of the resource is the thing that diverges.
  Fix: the form create handler's id minting — the same shared minter as causes 1 and 2.
  Traces: amplifyuibuilder-form-create-list-export#task#2.

What does NOT cover these causes. The replay reports all three clusters with an EMPTY `owned_by` and an EMPTY `stub_path`, so no open issue carries their replay keys and no unimplemented operation blocks them. The only open amplifyuibuilder issue, "CreateForm body-rejection document words the admitted enum values differently from the recorded refusal" (20261213T022536Z-amplifyuibuilder-createform-body-rejection-document-words-the-admitted-enum.md), is about the HTTP 400 body-rejection document's enum wording on CreateForm#task#6, not about a minted id, and the replay reports that separate cluster as owned by it. Two RESOLVED issues once named this fault — "Generated resource ids in CreateComponent and StartCodegenJob responses diverge from the recorded wire" (20261212T101707Z-...) and "CreateForm mints a form id outside the recorded identifier shape" (20261217T045535Z-...) — but a resolved issue never covers a live failure, and the corpus still reports all three clusters against this checkout.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :46753 data listener accepts"), bootstrap_signal false, 16 fixtures replayed, 138 steps total, 131 passed, 7 mismatched, 0 blocked, 0 errored, score 94.9%, 4 divergence clusters (one of which, CreateForm#task#6, is owned by an open issue and is not filed here).

Cause 1 cluster (the representative carried in Issue-Trace / Issue-Step):
- service amplifyuibuilder, operation CreateComponent, fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2
- divergence_key: service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200 (the status MATCHES)
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got '959160f7-a481-48f8-ae9f-25e8e8ac1474')"
- affected_count 4: amplifyuibuilder-codegen-job-start-and-read#setup#2, amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2
- stub_path empty; owned_by empty

Cause 2 cluster:
- service amplifyuibuilder, operation StartCodegenJob, fixture amplifyuibuilder-codegen-job-start-and-read, step task#3
- divergence_key: service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got '36018cac-d839-4eac-bddc-22e48ee4bc6a')"
- affected_count 1; stub_path empty; owned_by empty

Cause 3 cluster:
- service amplifyuibuilder, operation CreateForm, fixture amplifyuibuilder-form-create-list-export, step task#2
- divergence_key: service=amplifyuibuilder|CreateForm|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got '215418a0-3028-4a98-b09d-d5928b4db188')"
- affected_count 1; stub_path empty; owned_by empty

Expected vs actual, for all three: expected an `id` that is an instance of the shape the recorded 200 create response carries; actual a store-minted canonical lower-case version-4 UUID. The three quoted UUIDs are this run's values and are NOT requirements — they are shown only to identify the value space the emulator draws from. The status, the error-free outcome and every other member of each payload agree with the recording, so the divergence is confined to the identifier's value space.

Model evidence (smithy_query, model_path services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
- CreateComponent: POST /app/{appId}/environment/{environmentName}/components, code 200 (codeDefaulted), input { appId @httpLabel @required, environmentName @httpLabel @required, clientToken @httpQuery @idempotencyToken, componentToCreate @httpPayload @required -> CreateComponentData }, output { entity @httpPayload -> Component }, errors InternalServerException(500), InvalidParameterException(400), ResourceConflictException(409), ServiceQuotaExceededException(402), @idempotent.
- StartCodegenJob: POST /app/{appId}/environment/{environmentName}/codegen-jobs, output { entity @httpPayload -> CodegenJob }, errors InternalServerException(500), InvalidParameterException(400), ThrottlingException(429).
- CreateForm: POST /app/{appId}/environment/{environmentName}/forms, output { entity @httpPayload -> Form }, errors as CreateComponent, @idempotent.
- Component$id, CodegenJob$id and Form$id are each @required -> Uuid; shape Uuid is {"type":"string"} with no @length, no @pattern and no format trait, so the model states no id format and the recording is the only source of the requirement.

Code evidence (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs, this checkout):
- `mint_component_id` l.1299-1304, `mint_codegen_job_id` l.1437-1442 and `mint_form_id` l.1444-1449 each delegate to the same `mint_unused_id`.
- `mint_unused_id` l.1709-1737 — its doc states it is "[t]he one place the minting rule lives: every resource of this service that is addressed by (appId, environmentName, id) mints its id the same way".
- `next_uuid` l.1739-1773 — doc: "a version 4 UUID whose 122 free bits are the leading bits of a SHA-256 digest over this store's seed, a counter and the clock" and "[s]hared by every `Uuid` this service mints"; the body hashes the per-store OS seed, `id_seq` and the wall clock with sha2 and hands sixteen bytes to `::service_common::uuid_from_random_bytes`, which renders the version-4 layout. That one generator is what backs all three causes.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it (the replay reports /__admin/health 200 and the data listener accepting).
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus) — no arguments; it replays all 16 fixtures.
3. Cause 1: fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2 issues POST /app/{appId}/environment/{environmentName}/components with a valid componentToCreate payload. The emulator answers 200 and the response payload's `$.id` fails the corpus's shaped-id assertion: detail "$.id: value_mismatch (expected '<shaped-not-asserted>', got '<a version-4 UUID minted by the store>')". The same step recurs in amplifyuibuilder-component-list-membership (setup#2 and setup#3) and amplifyuibuilder-component-update-then-export (setup#2), all with the same result.
4. Cause 2: step task#3 of the same fixture issues POST /app/{appId}/environment/{environmentName}/codegen-jobs with a valid codegenJobToCreate. The emulator answers 200 and the payload's `$.id` fails the same assertion.
5. Cause 3: fixture amplifyuibuilder-form-create-list-export, step task#2 issues POST /app/{appId}/environment/{environmentName}/forms with a valid formToCreate. The emulator answers 200 and the payload's `$.id` fails the same assertion.
6. All three steps report verdict `mismatch` with expected status 200 and actual status 200, the sole diverging key being `$.id`, and all three carry an empty `owned_by` and an empty `stub_path`.
7. Equivalently by hand: POST any of the three create URIs with a well-formed payload and read the top-level `id` of the 200 body — it is a canonical lower-case version-4 UUID from services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs `next_uuid` (l.1739-1773), not an instance of the recorded identifier shape.
8. After a fix, re-replay ALL THREE keys to confirm each cause is closed: amplifyuibuilder-codegen-job-start-and-read#setup#2, amplifyuibuilder-codegen-job-start-and-read#task#3 and amplifyuibuilder-form-create-list-export#task#2.
