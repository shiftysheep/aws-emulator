Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-codegen-job-start-and-read
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-codegen-job-start-and-read amplifyuibuilder-component-list-membership amplifyuibuilder-component-update-then-export amplifyuibuilder-form-create-list-export
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateComponent|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|StartCodegenJob|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|CreateForm|2xx->2xx|$.id
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: eb88c577dd0f9f88073b68ef08e46483404e742b

# Minted entity id shape diverges from recorded create responses

> _Note: this issue was identified against the code base at commit `eb88c577dd0f9f88073b68ef08e46483404e742b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
Three divergence clusters, one shared fault: EVERY identifier this service mints for a newly created resource is put on the wire in a shape the recorded AWS create response does not carry. The replay asserts `$.id` by SHAPE, not by value (the harness renders the expectation as the placeholder `<shaped-not-asserted>`, because a minted id is per-run and its literal value is never a requirement), and on every create step of the corpus that shape assertion FAILS while every other member of the same 200 response agrees. The three causes below are the three operations the corpus mints an id through; they are one root cause because all of them draw the id from the single minting helper in this service's state module, so each must be re-replayed after the fix.

Cause 1 of 3: CreateComponent (fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2; cluster affected_count 4 — also amplifyuibuilder-component-list-membership#setup#2 and #setup#3 and amplifyuibuilder-component-update-then-export#setup#2).
AWS: CreateComponent is POST /app/{appId}/environment/{environmentName}/components and returns the `Component` entity as the `@httpPayload`, so the response body IS the component and `$.id` is `Component$id` (Smithy: CreateComponent output member `entity` -> `Component`; `Component$id` @required, target `Uuid`; errors InvalidParameterException 400, ResourceConflictException 409, ServiceQuotaExceededException 402, InternalServerException 500). The model constrains that id no further: the shape `com.amazonaws.amplifyuibuilder#Uuid` is a bare `string` with NO @pattern, @length or @format trait, and `CreateComponentData` carries no `id` member, so the id is entirely service-minted. What its text looks like is therefore RECORDED BEHAVIOR ONLY: the recording for this step is an HTTP 200 whose body carries an `id` whose textual SHAPE the fixture pins (character set, grouping and length) while leaving its exact value unasserted, and that shape is the requirement. Hypothesis: the recorded id is not a canonical RFC 4122 version-4 UUID text — the remaining difference once the status, the payload envelope and every other member agree is the grouping/alphabet of the id text (e.g. an unhyphenated 32-character lowercase hex form, or a form that does not pin the version/variant nibbles the `uuid` crate writes).
Emulator: the step is answered 200, as recorded, and the replay reports exactly ONE diverging key, `$.id` (verdict mismatch, expected status 200, actual status 200; detail `$.id: value_mismatch (expected '<shaped-not-asserted>', got '8d098d17-aaa0-4b92-b2c5-d98bd6be3390')`). The handler takes the id from `store.mint_component_id(&key)` and stores it on the record, which `to_component()` reports verbatim; `mint_component_id` delegates to `mint_unused_id`, which draws candidates from `next_uuid`, which digests (os seed, counter, clock nanos) with SHA-256 and hands the leading 16 bytes to `service_common::uuid_from_random_bytes`. That helper renders them through `uuid::Builder::from_random_bytes(...).into_uuid().hyphenated()`, i.e. ALWAYS lowercase hexadecimal in hyphenated 8-4-4-4-12 groups with the version nibble forced to `4` and the variant nibble to one of 8/9/a/b. So the emulator's id is a textbook v4 UUID string, and that text is what the recorded shape rejects.
Why: the id is the resource's identity — a client stores it, puts it in a URL path label for GetComponent/UpdateComponent/DeleteComponent, embeds it in the resource ARN and, for the Amplify Studio console, matches it against ids it already holds. A client that validates or parses the id in AWS's form (fixed width, fixed alphabet, no hyphens, or hyphenated — whichever the recording pins) rejects or mis-parses every id this emulator mints, so code written against the emulator ships an id validator that fails in production and vice versa.
Fix: the id-minting layer of this service's state module — `mint_unused_id`/`next_uuid` and the `Uuid` rendering they call — NOT the handler, which correctly stores and reports whatever it is handed, and not the serializer. Rendering every `Uuid` of this service in the recorded form in that ONE place fixes all four kinds at once (component, form, theme, codegen job); the uniqueness retry and the (appId, environmentName) scoping must be kept.
Traces: amplifyuibuilder-codegen-job-start-and-read#setup#2 (representative), plus amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2.

Cause 2 of 3: StartCodegenJob (fixture amplifyuibuilder-codegen-job-start-and-read, step task#3; cluster affected_count 1).
AWS: StartCodegenJob is POST /app/{appId}/environment/{environmentName}/codegen-jobs and returns the `CodegenJob` entity as the `@httpPayload`, so `$.id` is `CodegenJob$id` (Smithy: `CodegenJob$id` @required, target `Uuid`; `StartCodegenJobData` carries no id member; errors InvalidParameterException 400, ThrottlingException 429, InternalServerException 500). As in cause 1 the model puts no constraint on `Uuid`, so the id text is recorded behavior only: the recording is an HTTP 200 whose `id` carries the shape the fixture pins, with the value itself unasserted.
Emulator: 200 as recorded, one diverging key `$.id` (detail `$.id: value_mismatch (expected '<shaped-not-asserted>', got '9de86cf7-e366-4752-b337-480402bdc8d2')`). The job id comes from `mint_codegen_job_id`, which is the same `mint_unused_id` -> `next_uuid` -> `uuid_from_random_bytes` path as a component's, so it carries the same canonical hyphenated v4 UUID text the recorded shape rejects.
Why: the codegen job id is what a caller polls GetCodegenJob with and what ListCodegenJobs summaries are keyed by; a client that validates it in AWS's form cannot use the id the emulator hands it, and a recorded-id fixture of its own will not round-trip.
Fix: the same minting layer as cause 1 — once the shared `Uuid` rendering matches the recording, this operation needs no change of its own.
Traces: amplifyuibuilder-codegen-job-start-and-read#task#3; no other cluster member.

Cause 3 of 3: CreateForm (fixture amplifyuibuilder-form-create-list-export, step task#2; cluster affected_count 1).
AWS: CreateForm is POST /app/{appId}/environment/{environmentName}/forms and returns the `Form` entity as the `@httpPayload`, so `$.id` is `Form$id` (Smithy: `Form$id` @required, target `Uuid`; `CreateFormData` carries no id member; errors InvalidParameterException 400, ResourceConflictException 409, ServiceQuotaExceededException 402, InternalServerException 500). Again `Uuid` is an unconstrained string, so the id text is recorded behavior only and the fixture asserts its shape rather than its value.
Emulator: 200 as recorded, one diverging key `$.id` (detail `$.id: value_mismatch (expected '<shaped-not-asserted>', got '77906675-1679-431e-b0b3-8e0a1be0b495')`). The form id comes from `mint_form_id`, the same shared path, so the same canonical v4 UUID text is emitted.
Why: as above — the form id addresses GetForm/UpdateForm/DeleteForm, appears in ExportForms output and in the form's ARN on the tagging routes, so a client validating or re-presenting it in AWS's form breaks on every form this emulator creates.
Fix: the same shared minting layer; no per-operation change.
Traces: amplifyuibuilder-form-create-list-export#task#2; no other cluster member.

Note on scope: `mint_theme_id` draws from the same helper, so CreateTheme is affected identically even though the corpus has no theme-create step to prove it; the fix belongs in the shared helper rather than in any one handler. This issue is unrelated to the open issue 20261213T022536Z-amplifyuibuilder-createform-body-rejection-document-words-the-admitted-enum.md, which owns the fourth divergence of this service (CreateForm's 400 body-rejection wording at amplifyuibuilder-form-create-list-export#task#6) and carries no key for any of the three causes above.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, 138 steps, 131 passed, 7 mismatched, score 94.9%). Three of the four reported divergence clusters are these, and none carries a `stub_path` or an `owned_by` owner:

1) cluster `service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id`
   fixture_id: amplifyuibuilder-codegen-job-start-and-read  step_key: setup#2
   verdict: mismatch, expected_status 200, actual_status 200
   detail: $.id: value_mismatch (expected '<shaped-not-asserted>', got '8d098d17-aaa0-4b92-b2c5-d98bd6be3390')
   affected_count 4: amplifyuibuilder-codegen-job-start-and-read#setup#2, amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2
   owned_by: []   stub_path: ""

2) cluster `service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id`
   fixture_id: amplifyuibuilder-codegen-job-start-and-read  step_key: task#3
   verdict: mismatch, expected_status 200, actual_status 200
   detail: $.id: value_mismatch (expected '<shaped-not-asserted>', got '9de86cf7-e366-4752-b337-480402bdc8d2')
   affected_count 1   owned_by: []   stub_path: ""

3) cluster `service=amplifyuibuilder|CreateForm|status=200->200|keys=$.id`
   fixture_id: amplifyuibuilder-form-create-list-export  step_key: task#2
   verdict: mismatch, expected_status 200, actual_status 200
   detail: $.id: value_mismatch (expected '<shaped-not-asserted>', got '77906675-1679-431e-b0b3-8e0a1be0b495')
   affected_count 1   owned_by: []   stub_path: ""

Expected (AWS, per the recording; the model constrains nothing): a 200 whose payload entity carries an `id` of the SHAPE the recorded create response carries. The value is per-run and is NOT a requirement; the shape is, and it is what the harness tested and what failed. Only `$.id` is reported for all three steps, so the status, the bare-payload envelope and every other reported member (appId, environmentName, name, the data members, tags, createdAt/modifiedAt, and the codegen job's status/asset) already agree.

Actual (emulator): a canonical RFC 4122 version-4 UUID in text form — lowercase hexadecimal, hyphenated 8-4-4-4-12, version nibble `4` and variant nibble in 8/9/a/b — for the component, the codegen job and the form alike. The three values quoted above are examples of that form, not requirements.

Emulator source backing the actual string:
  - services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/ops/create_component.rs:282 — `let id = store.mint_component_id(&key);`, stored at :287-309 and reported verbatim by `to_component()`.
  - services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs:1299-1304 `mint_component_id`, :1437-1442 `mint_codegen_job_id`, :1444-1449 `mint_form_id`, :1556-1561 `mint_theme_id` — all four delegate to the one helper.
  - services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs:1709-1737 `mint_unused_id` (uniqueness retry per app environment) and :1739-1773 `next_uuid`, whose doc states "a version 4 UUID whose 122 free bits are the leading bits of a SHA-256 digest over this store's seed, a counter and the clock" and which hands 16 bytes to `service_common::uuid_from_random_bytes`.
  - services/common/src/lib.rs:1515-1537 `uuid_from_random_bytes`: "lowercase hexadecimal in the hyphenated 8-4-4-4-12 groups, carrying the version and variant bits a UUID built from random bytes has", implemented as `uuid::Builder::from_random_bytes(bytes).into_uuid().hyphenated().to_string()`.
  - state.rs:531, 625, 776, 868 — each stored record's doc notes only that the member "targets `Uuid`"; no file in this crate mentions the recorded form of that id, so nothing here was written against the recording.

Model (smithy_query, services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  - `com.amazonaws.amplifyuibuilder#Uuid`: {"type": "string"} — no pattern, no length, no format.
  - `Component$id`, `Form$id`, `CodegenJob$id`, `Theme$id`: @required, target `Uuid`.
  - `CreateComponentData`, `CreateFormData`, `StartCodegenJobData`: no `id` member — the id is minted by the service.
  - CreateComponent / CreateForm: POST .../components and .../forms, `entity` @httpPayload, success 200 (defaulted). StartCodegenJob: POST .../codegen-jobs, `entity` @httpPayload, success 200 (defaulted).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Cause 1: look at fixture `amplifyuibuilder-codegen-job-start-and-read`, step `setup#2` — a CreateComponent with well-formed required members. Equivalently by hand: POST /app/<appId>/environment/<environmentName>/components with a valid `componentToCreate` body. Observe 200 and read `$.id` of the bare `Component` payload: it is a lowercase hyphenated version-4 UUID (8-4-4-4-12). Compare its SHAPE with the `id` the recorded response carries — the value differs per run and is not asserted, the shape is.
3. Cause 2: fixture `amplifyuibuilder-codegen-job-start-and-read`, step `task#3` — POST /app/<appId>/environment/<environmentName>/codegen-jobs with a valid `codegenJobToCreate`. Observe 200 and the same UUID text form at `$.id` of the `CodegenJob` payload.
4. Cause 3: fixture `amplifyuibuilder-form-create-list-export`, step `task#2` — POST /app/<appId>/environment/<environmentName>/forms with a valid `formToCreate` (`formActionType` one of create|update). Observe 200 and the same UUID text form at `$.id` of the `Form` payload.
5. Confirm the common origin: all three ids are drawn from services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs `mint_unused_id` -> `next_uuid`, which renders through services/common/src/lib.rs `uuid_from_random_bytes`; CreateTheme reaches the same helper via `mint_theme_id`, so changing that one rendering changes all four kinds.
6. After the fix, re-replay all three bindings — amplifyuibuilder-codegen-job-start-and-read#setup#2, amplifyuibuilder-codegen-job-start-and-read#task#3 and amplifyuibuilder-form-create-list-export#task#2 — plus the cluster members amplifyuibuilder-component-list-membership#setup#2/#setup#3 and amplifyuibuilder-component-update-then-export#setup#2, and check that the later steps of those fixtures (the reads, lists and exports that echo the id, which pass today) still correlate.
