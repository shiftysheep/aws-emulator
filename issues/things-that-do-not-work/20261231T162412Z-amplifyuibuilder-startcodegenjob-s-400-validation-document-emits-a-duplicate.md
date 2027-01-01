Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifyuibuilder.start-codegen-job-off-enum-script-rejected amplifyuibuilder.start-codegen-job-unknown-data-source-type-rejected
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder.start-codegen-job-off-enum-script-rejected|run#14|AssertionError|assert isinstance(fields, dict) and set(fields) == {"codegenJobToCreate"}, (
Issue-Key: amplifyuibuilder.start-codegen-job-unknown-data-source-type-rejected|run#13|AssertionError|assert set(fields) == {"codegenJobToCreate"}, f"refused fields were {sorted(fields)!r}"
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 0d64a803dac47dc20901e225693c503aac051ae0

# StartCodegenJob's 400 validation document emits a duplicate errors.fields entry keyed by the nested member path alongside the top-level codegenJobToCreate entry

> _Note: this issue was identified against the code base at commit `0d64a803dac47dc20901e225693c503aac051ae0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCodegenJob

## Description
This issue carries 1 net-new root cause found by the behavioral suite against the amplifyuibuilder emulator, grounded in 2 failing checks.

Related but NOT covering: open issue 20261230T063012Z-amplifyuibuilder-created-entity-ids-are-hyphenated-uuids-instead.md (cause 4) described the MESSAGE of the same document (the missing inner union layer); that layer is now emitted correctly — the surviving divergence is the SET of keys under errors.fields, which that issue does not describe and whose assertion (the `set(fields)` check, reached before the message assertion) it does not carry. Fixed issue 20261127T145920Z-amplifyuibuilder-startcodegenjob-refuses-an-out-of-enum-genericdataschema-datasourcetype.md corrected the message text for the dataSourceType case; the refusal it fixed is still a refusal AWS also makes, so this is not a reopening of it — only the document's field map diverges.

Cause 1 of 1: the body-rejection document for StartCodegenJob names BOTH the top-level @httpPayload member and the full dotted path of the offending leaf under errors.fields, where AWS names only the top-level member (failing checks: amplifyuibuilder.start-codegen-job-off-enum-script-rejected, amplifyuibuilder.start-codegen-job-unknown-data-source-type-rejected).
AWS: StartCodegenJob is POST /app/{appId}/environment/{environmentName}/codegen-jobs with `codegenJobToCreate` as the @httpPayload (@required, target StartCodegenJobData); modeled client refusal InvalidParameterException with httpError 400 (Smithy: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json). Smithy: StartCodegenJobData.renderConfig -> union CodegenJobRenderConfig, member react -> ReactStartCodegenJobData, member script -> enum JSScript values exactly [jsx, tsx, js]; StartCodegenJobData.genericDataSchema.dataSourceType -> enum CodegenJobGenericDataSourceType with the single value [DataStore]. The shape of the untyped 400 document the fronting layer emits is recorded behavior only: HTTP status 400, Error.Code '400', Error.Message empty, body {"errors": {"message": "One or more request parameters were not valid", "fields": {...}}}. Its fixed text is 'One or more request parameters were not valid'; the `fields` map has EXACTLY ONE key, the name of the top-level input member that carried the bad payload — here the literal member name 'codegenJobToCreate' — whose `message` is the nested 'Could not match the intersection against every type. Issues: ' / 'Could not match the union against any of the items. Issues: ' document (the dotted member path, the admitted enum values in model order and the submitted value are the variable parts) and whose `value` echoes the whole submitted payload. The dotted leaf path appears only INSIDE those nested issue documents, never as a key of `fields` itself.
Emulator: it answers the 400 with the right status, code, top-level message and (for the script case) the right nested per-member message, but `fields` carries a SECOND entry keyed by the dotted leaf path in addition to 'codegenJobToCreate'. For an off-enum react script the keys are {'codegenJobToCreate', 'codegenJobToCreate.renderConfig.react.script'}; for an off-enum dataSourceType they are {'codegenJobToCreate', 'codegenJobToCreate.genericDataSchema.dataSourceType'} (the check reports: refused fields were ['codegenJobToCreate', 'codegenJobToCreate.genericDataSchema.dataSourceType']). The extra entry repeats the leaf's own message and the leaf's own value rather than the submitted payload.
Why: a client — and the Amplify Studio console, which parses this document — enumerates errors.fields to learn WHICH request parameters were rejected. A duplicated leaf entry makes one rejected parameter look like two, so a caller that counts fields, iterates them to build a per-parameter error list, or keys a form control by the field name renders a phantom parameter and a `value` of the wrong scope (the leaf value rather than the echoed payload). Code written against the emulator's two-entry map breaks in production and vice versa.
Fix: the body-rejection document builder in this service's request-validation layer — the helper that assembles errors.fields must key the map solely by the top-level input member that carried the payload and keep every nested path inside that member's issue document, instead of also hoisting each offending leaf path into the map. The handler, the state and the success serializer are not involved.
Traces: amplifyuibuilder.start-codegen-job-off-enum-script-rejected, amplifyuibuilder.start-codegen-job-unknown-data-source-type-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 26/32 passed, 6 mismatched, 0 errored, 0 skipped, bootstrap_signal false. Per-service: amplifyuibuilder 23/27 (85%), 4 failed; amplifyuibuilder__cloudformation 1/3, 2 failed (both OWNED by 20261231T024957Z-...-a-409-name-collision-is-classified.md and excluded); 2 further amplifyuibuilder failures are OWNED by 20261230T133644Z-...-the-codegen-job-s-asset-is-published.md and are excluded.

[mismatch] amplifyuibuilder.start-codegen-job-unknown-data-source-type-rejected
  check_amplifyuibuilder_start_codegen_job_unknown_data_source_type_rejected.py, line 129:
    assert set(fields) == {"codegenJobToCreate"}, f"refused fields were {sorted(fields)!r}"
  AssertionError: refused fields were ['codegenJobToCreate', 'codegenJobToCreate.genericDataSchema.dataSourceType']
  Request: StartCodegenJob with codegenJobToCreate = {renderConfig: {react: {module: esnext, target: es2020, script: tsx}}, genericDataSchema: {dataSourceType: <value outside the enum>, models: {...}, enums: {}, nonModels: {}}}.
  Expected: 400, Error.Code '400', empty Error.Message, body errors.message 'One or more request parameters were not valid', errors.fields with the single key 'codegenJobToCreate' whose message is "Could not match the intersection against every type. Issues: " + compact JSON of [{"codegenJobToCreate.genericDataSchema.dataSourceType": {"message": "should be one of the following; ['DataStore']", "value": <the submitted value>}}] and whose value echoes the submitted codegenJobToCreate.
  Actual: the status, code, empty message and errors.message all agree; errors.fields holds two keys — the expected 'codegenJobToCreate' plus a duplicate 'codegenJobToCreate.genericDataSchema.dataSourceType'.

[mismatch] amplifyuibuilder.start-codegen-job-off-enum-script-rejected
  check_amplifyuibuilder_start_codegen_job_off_enum_script_rejected.py, line 148:
    assert isinstance(fields, dict) and set(fields) == {"codegenJobToCreate"}
  AssertionError: refusal named fields {'codegenJobToCreate': {'message': 'Could not match the intersection against every type. Issues: [{"codegenJobToCreate.renderConfig.react.script":{"message":"Could not match the union against any of the items. Issues: [...one branch per admitted script...]","value":"<submitted>"}}]', 'value': {...the submitted payload...}}, 'codegenJobToCreate.renderConfig.react.script': {'message': 'Could not match the union against any of the items. Issues: [...]', 'value': '<submitted>'}}
  Request: StartCodegenJob with codegenJobToCreate = {renderConfig: {react: {module: es2020, target: es2020, script: <value outside [jsx, tsx, js]>}}}.
  Expected: errors.fields with exactly the key 'codegenJobToCreate'. Actual: that key — now carrying the correct nested intersection/union message — plus a second entry keyed by the dotted leaf path 'codegenJobToCreate.renderConfig.react.script' that repeats the inner union message and echoes only the leaf value.
  Note: this check's earlier (status, code, message) assertion and its errors.message assertion pass, so the divergence is confined to the field map's key set; the message assertion that open issue 20261230T063012Z reported is now only reachable past this one.

Model (smithy_query, services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  StartCodegenJob POST /app/{appId}/environment/{environmentName}/codegen-jobs, codegenJobToCreate @httpPayload @required -> StartCodegenJobData, output entity @httpPayload -> CodegenJob, errors InvalidParameterException (400), ThrottlingException (429), InternalServerException (500); appId @httpLabel @pattern ^d[a-z0-9]+$ @length 1-20.
  CodegenJobRenderConfig: union, single member react -> ReactStartCodegenJobData; JSScript enum values [jsx, tsx, js]; CodegenJobGenericDataSourceType enum values [DataStore].

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Run check amplifyuibuilder.start-codegen-job-unknown-data-source-type-rejected. By hand: CreateApp on amplify, then POST /app/<appId>/environment/<env>/codegen-jobs with codegenJobToCreate = {renderConfig: {react: {module: esnext, target: es2020, script: tsx}}, genericDataSchema: {dataSourceType: 'Relational', models: {Note: {fields: {id: {dataType: ID, dataTypeValue: ID, required: true, readOnly: false, isArray: false}}, primaryKeys: [id]}}, enums: {}, nonModels: {}}}.
3. Read the raw 400 body and list the keys of errors.fields: the emulator reports two — 'codegenJobToCreate' and 'codegenJobToCreate.genericDataSchema.dataSourceType'. AWS reports only 'codegenJobToCreate', with the dotted path appearing solely inside that entry's nested issues document.
4. Run check amplifyuibuilder.start-codegen-job-off-enum-script-rejected. By hand: POST .../codegen-jobs with codegenJobToCreate.renderConfig.react.script set to any string outside [jsx, tsx, js]; read errors.fields and observe the same duplicate, here keyed 'codegenJobToCreate.renderConfig.react.script'.
5. The duplicate is emitted for every offending leaf reached through the payload (e.g. renderConfig.react.module admitting [es2020, esnext]), so fix it once in the shared errors.fields builder rather than per operation; keep the existing nested intersection/union message and the whole-payload echo in the single top-level entry.
6. Re-replay both check ids in trace_ids before closing.
