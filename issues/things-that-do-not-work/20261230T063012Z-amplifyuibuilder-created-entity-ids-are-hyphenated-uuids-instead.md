Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifyuibuilder.codegen-job-asset-unsigned-download-refused amplifyuibuilder.create-theme-fresh-token-same-name-rejected amplifyuibuilder.list-forms-small-pages-concatenate-to-unpaged-set amplifyuibuilder.update-form-reused-client-token-applies-each-body amplifyuibuilder.start-codegen-job-off-enum-script-rejected
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder.codegen-job-asset-unsigned-download-refused|run#10|AssertionError|assert _ENTITY_ID.fullmatch(cid), f"component id of length {len(cid)} is not c- and 18 alphanumerics"
Issue-Key: amplifyuibuilder.create-theme-fresh-token-same-name-rejected|run#10|AssertionError|assert re.fullmatch(r"t-[A-Za-z0-9]{18}", original["id"]), (
Issue-Key: amplifyuibuilder.list-forms-small-pages-concatenate-to-unpaged-set|run#5|AssertionError|assert re.fullmatch(r"f-[A-Za-z0-9]{18}", form["id"]), (
Issue-Key: amplifyuibuilder.update-form-reused-client-token-applies-each-body|run#9|AssertionError|assert re.fullmatch(r"f-[A-Za-z0-9]{18}", form_id), (
Issue-Key: amplifyuibuilder.start-codegen-job-off-enum-script-rejected|run#16|AssertionError|assert entry.get("message") == _expected_issue(bad), f"field message was {entry.get('message')!r}"
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: d141522c386ad3a1f62f6298c9df79df70ef1125

# amplifyuibuilder: created entity ids are hyphenated UUIDs instead of the prefixed c-/t-/f- entity ids, and StartCodegenJob's off-enum refusal omits AWS's nested union-branch issue document

> _Note: this issue was identified against the code base at commit `d141522c386ad3a1f62f6298c9df79df70ef1125`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
This issue bundles 4 net-new root causes found by the behavioral suite against the amplifyuibuilder emulator. Causes 1-3 are the id shape minted for created entities; cause 4 is the wording/structure of the body-rejection document for an out-of-enum member of a union payload. All four are in one service.

Related but NOT covering: open issue 20261229T225532Z-amplifyuibuilder-mints-hyphenated-uuids-for-created-entity-ids.md reports the same id fault from the WIRE corpus, where the recorded id values are redacted ('<shaped-not-asserted>') so the concrete shape could not be determined. It carries only wire replay keys, none of the behavioral check ids below, and it explicitly says the exact recorded shape still has to be re-checked. The behavioral checks here settle that question: the shape is a two-character type prefix plus 18 characters of [A-Za-z0-9]. Open issue 20261213T022536Z-amplifyuibuilder-createform-body-rejection-document-words-the-admitted-enum.md covers only the separator used between values inside one admitted-value list; cause 4 below is a structural difference (a whole missing union layer) that that issue does not describe and does not carry this check id.

Cause 1 of 4: CreateComponent mints a hyphenated UUID as the component id (failing check: amplifyuibuilder.codegen-job-asset-unsigned-download-refused).
AWS: CreateComponent POST /app/{appId}/environment/{environmentName}/components answers 200 with the Component as the @httpPayload; its `id` is the entity id GetComponent/UpdateComponent/DeleteComponent take as the {id} @httpLabel. Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json) places no @pattern/@length on the minted id, so its concrete form is recorded behavior only: the recording shows a component id of the fixed literal prefix 'c-' followed by exactly 18 characters drawn from [A-Za-z0-9] (regex `c-[A-Za-z0-9]{18}`, total length 20). The prefix and the length are the fixed part of the shape; the 18 characters are per-entity values.
Emulator: a lowercase hyphenated UUIDv4 of total length 36 (8-4-4-4-12), which has neither the 'c-' prefix nor the 20-character length. The check's assertion reports 'component id of length 36 is not c- and 18 alphanumerics'.
Why: callers persist, log, pattern-match and re-present these ids and build {id}-label URIs from them. An id of the wrong shape round-trips against the emulator and is refused as a malformed id in production; anything that validates or derives a key from the id shape diverges. The same check also asserts the StartCodegenJob job id against `c-[A-Za-z0-9]{18}` and the Amplify app id against `d[a-z0-9]{1,19}` further down, so those assertions are reached only once the component id is corrected — codegen job ids carry the same 'c-' + 18 shape.
Fix: the id-minting component of this service's state layer for component (and codegen job) entities — not the serializer. The minted id must keep the recorded shape and stay stable across the entity's later reads, listings and {id}-label round-trips, because the checks bind the created id into subsequent calls.
Traces: amplifyuibuilder.codegen-job-asset-unsigned-download-refused.

Cause 2 of 4: CreateTheme mints a hyphenated UUID as the theme id (failing check: amplifyuibuilder.create-theme-fresh-token-same-name-rejected).
AWS: CreateTheme POST .../themes answers 200 with the Theme @httpPayload whose `id` GetTheme/UpdateTheme/DeleteTheme take as the {id} @httpLabel. Recorded behavior only (the model places no pattern on the id): a theme id is the fixed literal prefix 't-' followed by exactly 18 characters of [A-Za-z0-9] (`t-[A-Za-z0-9]{18}`, length 20).
Emulator: a hyphenated UUID of length 36; the check reports "CreateTheme id of length 36 is not 't-' and 18 letters or digits".
Why: as cause 1, for themes — and the same check goes on to exercise the client-token/same-name refusal of CreateTheme, which is never reached while the id shape fails.
Fix: the id-minting component for theme entities in the state layer.
Traces: amplifyuibuilder.create-theme-fresh-token-same-name-rejected.

Cause 3 of 4: CreateForm mints a hyphenated UUID as the form id (failing checks: amplifyuibuilder.list-forms-small-pages-concatenate-to-unpaged-set, amplifyuibuilder.update-form-reused-client-token-applies-each-body).
AWS: CreateForm POST .../forms answers 200 with the Form @httpPayload whose `id` GetForm/UpdateForm/DeleteForm take as the {id} @httpLabel. Recorded behavior only: a form id is the fixed literal prefix 'f-' followed by exactly 18 characters of [A-Za-z0-9] (`f-[A-Za-z0-9]{18}`, length 20).
Emulator: a hyphenated UUID of length 36; both checks report "CreateForm id of length 36 is not 'f-' and 18 letters or digits".
Why: as cause 1, for forms. Both checks then exercise ListForms paging and UpdateForm client-token reuse against ids they can no longer trust, so a listing/paging or idempotency defect behind this one is invisible until the id shape is right.
Fix: the id-minting component for form entities in the state layer.
Traces: amplifyuibuilder.list-forms-small-pages-concatenate-to-unpaged-set, amplifyuibuilder.update-form-reused-client-token-applies-each-body.

Cause 4 of 4: StartCodegenJob's 400 body-rejection document for an out-of-enum `renderConfig.react.script` flattens AWS's nested union document into a single admitted-value list (failing check: amplifyuibuilder.start-codegen-job-off-enum-script-rejected).
AWS: StartCodegenJob POST /app/{appId}/environment/{environmentName}/codegen-jobs takes `codegenJobToCreate` as the @httpPayload (StartCodegenJobData); `renderConfig` targets the union CodegenJobRenderConfig whose only member `react` targets ReactStartCodegenJobData, whose `script` targets the enum JSScript with values exactly [jsx, tsx, js] (modeled client refusal InvalidParameterException, httpError 400). The shape of the untyped 400 document AWS's fronting layer emits is recorded behavior only; the recording shows a TWO-level nesting keyed by the full dotted member path 'codegenJobToCreate.renderConfig.react.script'. Its fixed texts are, outermost, 'Could not match the intersection against every type. Issues: ' followed by a compact JSON array of one object keyed by that dotted path, whose `message` is in turn 'Could not match the union against any of the items. Issues: ' followed by a compact JSON array with ONE branch object PER admitted enum value, each branch keyed by the same dotted path with message 'should be one of the following; ' plus a bracketed, single-quoted list holding only that one value, and `value` echoing what the request sent. The variable parts are the dotted member path, the enum's declared values in model order (jsx, tsx, js — taken from the model, not from one run) and the submitted value echoed in every `value` member.
Emulator: it answers the request refused but emits only the outer intersection layer with a single flattened branch: 'Could not match the intersection against every type. Issues: [{"codegenJobToCreate.renderConfig.react.script":{"message":"should be one of the following; ['jsx', 'tsx', 'js']","value":"py"}}]'. The whole inner 'Could not match the union against any of the items. Issues: ' layer and its one-branch-per-value array are missing, and the admitted values are joined into one list instead ('py' here is the value the check's request carried, not part of the requirement).
Why: a client — and the Amplify Studio console, which this emulator's own notes say parses this document — reads `errors.fields` to learn which member was rejected and what it admits. A caller that matches, logs or re-presents the issue structure for any enum member reached through a union payload sees a document AWS never emits; a test written against the emulator's flattened form passes here and fails in production, and vice versa.
Fix: the body-rejection document builder in this service's request-validation layer (the helper that renders an issues array for a member of a union branch) — it must wrap the per-value branches in the union layer before embedding them in the intersection layer. The handler and the state are not involved.
Traces: amplifyuibuilder.start-codegen-job-off-enum-script-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 24/32 passed, 8 mismatched, 0 errored, 0 skipped, bootstrap_signal false. Per-service: amplifyuibuilder 22/27 (81%), 5 failed. The 3 amplifyuibuilder__cloudformation failures are marked OWNED by 20261229T151314Z-...-component-form-and-theme-ids-are.md and are not part of this issue.

Cause 1 — [mismatch] amplifyuibuilder.codegen-job-asset-unsigned-download-refused
  check_amplifyuibuilder_codegen_job_asset_unsigned_download_refused.py, line 95:
    assert _ENTITY_ID.fullmatch(cid)  # _ENTITY_ID = re.compile(r"c-[A-Za-z0-9]{18}")
  AssertionError: component id of length 36 is not c- and 18 alphanumerics
  Expected: CreateComponent 200 payload `id` matching `c-[A-Za-z0-9]{18}` (length 20).
  Actual:   a lowercase hyphenated UUIDv4 (length 36).
  The same check further asserts `c-[A-Za-z0-9]{18}` for the StartCodegenJob id and `d[a-z0-9]{1,19}` for the app id (the app id assertion passed).

Cause 2 — [mismatch] amplifyuibuilder.create-theme-fresh-token-same-name-rejected
  assert re.fullmatch(r"t-[A-Za-z0-9]{18}", original["id"])
  AssertionError: CreateTheme id of length 36 is not 't-' and 18 letters or digits
  Expected: CreateTheme 200 payload `id` matching `t-[A-Za-z0-9]{18}`. Actual: hyphenated UUID, length 36.

Cause 3 — [mismatch] amplifyuibuilder.list-forms-small-pages-concatenate-to-unpaged-set and [mismatch] amplifyuibuilder.update-form-reused-client-token-applies-each-body
  assert re.fullmatch(r"f-[A-Za-z0-9]{18}", form["id"]) / (..., form_id)
  AssertionError: CreateForm id of length 36 is not 'f-' and 18 letters or digits
  Expected: CreateForm 200 payload `id` matching `f-[A-Za-z0-9]{18}`. Actual: hyphenated UUID, length 36.

Cause 4 — [mismatch] amplifyuibuilder.start-codegen-job-off-enum-script-rejected
  check_amplifyuibuilder_start_codegen_job_off_enum_script_rejected.py, line 152:
    assert entry.get("message") == _expected_issue(bad)
  where the check builds the expected message as:
    branches = [{"codegenJobToCreate.renderConfig.react.script": {"message": f"should be one of the following; ['{name}']", "value": bad}} for name in ("jsx", "tsx", "js")]
    union = "Could not match the union against any of the items. Issues: " + compact(branches)
    expected = "Could not match the intersection against every type. Issues: " + compact([{ "codegenJobToCreate.renderConfig.react.script": {"message": union, "value": bad} }])
  AssertionError: field message was 'Could not match the intersection against every type. Issues: [{"codegenJobToCreate.renderConfig.react.script":{"message":"should be one of the following; [\'jsx\', \'tsx\', \'js\']","value":"py"}}]'
  So the status and the outer envelope agree; the diverging part is the per-member `message`: the emulator drops the inner union layer and emits one flattened admitted-value list where AWS emits one branch per admitted value, each listing a single value.

Model (smithy_query, services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  StartCodegenJob POST /app/{appId}/environment/{environmentName}/codegen-jobs, codegenJobToCreate @httpPayload @required -> StartCodegenJobData, output entity @httpPayload -> CodegenJob, errors InvalidParameterException (400), ThrottlingException (429), InternalServerException (500); appId @httpLabel @pattern ^d[a-z0-9]+$ @length 1-20.
  CodegenJobRenderConfig is a union with member react -> ReactStartCodegenJobData; ReactStartCodegenJobData.script -> enum JSScript values [jsx, tsx, js] (module -> JSModule [es2020, esnext], target -> JSTarget [es2015, es2020]).
  CreateComponent/CreateTheme/CreateForm each answer 200 with Component/Theme/Form as the @httpPayload; the read/update/delete paths take the id as an @httpLabel and the model places no @pattern or @length on the minted id, so the id's concrete shape is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Cause 1: run check amplifyuibuilder.codegen-job-asset-unsigned-download-refused. By hand: CreateApp on amplify, then POST /app/<appId>/environment/<env>/components with a well-formed componentToCreate and read `id` of the 200 response — it is a hyphenated UUID, not `c-` + 18 of [A-Za-z0-9]. Then POST .../codegen-jobs and read the job `id`, which carries the same `c-` + 18 shape.
3. Cause 2: run check amplifyuibuilder.create-theme-fresh-token-same-name-rejected. By hand: POST /app/<appId>/environment/<env>/themes and read `id` — expected `t-` + 18 of [A-Za-z0-9].
4. Cause 3: run checks amplifyuibuilder.list-forms-small-pages-concatenate-to-unpaged-set and amplifyuibuilder.update-form-reused-client-token-applies-each-body. By hand: POST /app/<appId>/environment/<env>/forms and read `id` — expected `f-` + 18 of [A-Za-z0-9].
5. For causes 1-3, after changing the generator confirm the new id is stable across GetX/UpdateX/DeleteX {id}-label round-trips, listings and the codegen manifest paths (the asset download address is asserted to end in /<appId>/<jobId>/manifest.json).
6. Cause 4: run check amplifyuibuilder.start-codegen-job-off-enum-script-rejected. By hand: POST /app/<appId>/environment/<env>/codegen-jobs with codegenJobToCreate.renderConfig.react.script set to any string outside [jsx, tsx, js] and the other members well-formed. Observe the 400 untyped document and read errors.fields["codegenJobToCreate.renderConfig.react.script"].message: the emulator emits only the intersection layer with one flattened list of all admitted values, where AWS nests a 'Could not match the union against any of the items. Issues: ' array with one branch per admitted value, each branch listing exactly one value and echoing the submitted value.
7. The same union-nesting is reachable for every other enum member behind a union payload (e.g. codegenJobToCreate.renderConfig.react.module admitting [es2020, esnext]), so fix it in the shared issue-document builder, not per operation.
8. Re-replay all five check ids in Issue-Trace-Ids before closing.
