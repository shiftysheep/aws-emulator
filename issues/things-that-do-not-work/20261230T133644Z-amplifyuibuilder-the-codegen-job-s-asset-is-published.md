Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifyuibuilder.codegen-job-asset-unsigned-download-refused amplifyuibuilder.create-theme-fresh-token-same-name-rejected
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder.codegen-job-asset-unsigned-download-refused|run#21|AssertionError|assert bare.endswith(f"/{app_id}/{job_id}/manifest.json"), "the download address does not name this job's manifest"
Issue-Key: amplifyuibuilder.create-theme-fresh-token-same-name-rejected|run#15|AssertionError|assert replay["values"] == theme["values"], f"replayed values {replay['values']!r}"
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 70208cba5f1de4852bbcd9dbcb023ff15e0a80a6

# amplifyuibuilder: the codegen job's asset is published at the wrong address (a zip under /codegen-artifacts/) instead of the job's manifest.json, and CreateTheme's echo injects an empty children list the request never sent

> _Note: this issue was identified against the code base at commit `70208cba5f1de4852bbcd9dbcb023ff15e0a80a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCodegenJob

## Description
This issue bundles 2 net-new root causes found by the behavioral suite against the amplifyuibuilder emulator. Both are in one service.

Related but NOT covering: open issue 20261230T063012Z-amplifyuibuilder-created-entity-ids-are-hyphenated-uuids-instead.md lists both check ids below in its Issue-Trace-Ids, but it covers ONLY the shape of the minted entity ids (c-/t-/f- + 18 of [A-Za-z0-9]) and the StartCodegenJob off-enum issue document. Those id assertions now pass; both checks fail further on, at assertions that issue does not describe and whose replay keys it does not carry (the suite report does not mark either check OWNED). Open issues 20261229T225532Z-amplifyuibuilder-refusal-contract-diverges-... and ...-refuses-requests-aws-accepts-... concern request refusals, not the two causes here.

Cause 1 of 2: a finished codegen job reports an asset address that does not name the job's manifest, and serves an archive rather than the manifest document (failing check: amplifyuibuilder.codegen-job-asset-unsigned-download-refused).
AWS: StartCodegenJob/GetCodegenJob answer with CodegenJob as the @httpPayload; Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json) models CodegenJobAsset with a single member `downloadUrl` (String, "The URL to use to access the asset") and places no pattern or length on it, so the concrete address is recorded behavior only. The recording shows: once the job settles `succeeded`, `asset.downloadUrl` is a query-presigned GET address (it carries `X-Amz-Signature=` in the query) whose path, with the query stripped, ENDS IN the fixed three-segment tail `/<appId>/<jobId>/manifest.json` — the two variable segments being the Amplify app id the job was started under and the job's own id, and the final segment the fixed literal `manifest.json`. Following that address as returned answers 200 with a JSON document whose `Output` member is a list of per-file entries carrying `fileName` and `schemaName` (the .jsx entries name exactly the components of the app environment that was generated); the SAME path with the signature query removed is refused HTTP 403 with an S3-style XML body whose `Code` is the fixed `AccessDenied` and whose `Message` is the fixed `Access Denied`.
Emulator: it publishes a different address and a different object. crate state/codegen_artifact.rs builds the path from `CODEGEN_ARTIFACT_PREFIX = "/codegen-artifacts/"` as `codegen_artifact_path(app_id, job_id) = "/codegen-artifacts/{appId}/{jobId}"` — two segments under a fixed prefix, with no `manifest.json` tail — and the bytes served there are a ZIP archive of the rendered project (`CODEGEN_ARTIFACT_MEDIA_TYPE = "application/zip"`, `archived()`), not a JSON manifest. The presign itself is present, so the check's signature assertion passes and it then fails on the path: AssertionError "the download address does not name this job's manifest".
Why: a caller takes `asset.downloadUrl` from a settled job and fetches the generated project's MANIFEST from it, reading `Output[].fileName` / `Output[].schemaName` to learn which files the run produced for which schema. Against the emulator it gets an address with a foreign shape and a zip body: anything that parses the manifest, derives the per-component file list, or asserts that the unsigned form of the same object is refused AccessDenied cannot work, while code written against the emulator's zip-at-/codegen-artifacts/ address breaks in production.
Fix: the artifact-publishing component of this service's state layer — the path builder and the published object — plus the routing seam that serves the published address. The path must end in `/<appId>/<jobId>/manifest.json`, the signed GET must answer 200 with the JSON manifest document described above, and the same path without the signature query must be refused 403 with the S3-style XML `AccessDenied` / `Access Denied` body. The job record and the signer are otherwise correct.
Traces: amplifyuibuilder.codegen-job-asset-unsigned-download-refused.

Cause 2 of 2: CreateTheme's 200 response does not echo `themeToCreate.values` verbatim — it injects an empty `children` list into every nested ThemeValue that carried none (failing check: amplifyuibuilder.create-theme-fresh-token-same-name-rejected).
AWS: CreateTheme answers 200 with Theme as the @httpPayload. Smithy models ThemeValue with exactly two optional members, `value` (String) and `children` (ThemeValuesList); neither has a @default, so a ThemeValue the request did not give `children` has no `children` on the wire. The recording shows the create response (including the idempotent REPLAY of a create under an already-used clientToken, which must return the original theme) echoing `values` exactly as submitted: a request carrying `[{key: tokens, value: {children: [{key: accent, value: {value: <color>}}]}}]` is echoed with the innermost ThemeValue holding only `value`. The fixed part of the requirement is the member set: the create echo carries only the members the request carried; the keys and colors are request values.
Emulator: the response adds the absent member, answering `[{'key': 'tokens', 'value': {'children': [{'key': 'accent', 'value': {'value': '#2a6f97', 'children': []}}]}}]` — an empty `children: []` materialised on the leaf ThemeValue. The check reports "replayed values [...]" where it compared the response against the submitted body. (Note the asymmetry AWS keeps and the emulator does not: the GetTheme READ does fill the empty `children` list — the cross-service check amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each asserts exactly that and passes — so the fill belongs to the read path, not to the create echo.)
Why: a client that round-trips a theme — submits `themeToCreate`, keeps the 200 payload and later compares it to what it sent, or re-submits it under the same clientToken expecting the identical document back — sees a body it never authored. Equality checks, diffs and idempotency assertions over the create response diverge, and a caller that stores the echo and replays it as a later UpdateTheme body ships members AWS's create never returns.
Fix: the CreateTheme handler's response projection / the ThemeValue serializer for the create path — it must emit the submitted member set rather than normalising absent `children` to an empty list. The stored record and the read projection are not what this cause is about.
Traces: amplifyuibuilder.create-theme-fresh-token-same-name-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 27/32 passed, 5 mismatched, 0 errored, 0 skipped, bootstrap_signal false. Per-service: amplifyuibuilder 24/27 (89%), 3 failed; amplifyuibuilder__cloudformation 1/3 (33%), 2 failed; amplify__amplifyuibuilder__cloudformation 2/2 ✓. The third amplifyuibuilder failure (start-codegen-job-off-enum-script-rejected) is marked OWNED by 20261230T063012Z-...-created-entity-ids-are-hyphenated-uuids-instead.md and is NOT part of this issue.

Cause 1 — [mismatch] amplifyuibuilder.codegen-job-asset-unsigned-download-refused
  check_amplifyuibuilder_codegen_job_asset_unsigned_download_refused.py, line 123:
    signed = ctx.endpoint_url(job["asset"]["downloadUrl"])
    bare, sep, query = signed.partition("?")
    assert sep and "X-Amz-Signature=" in query          # PASSED
    assert bare.endswith(f"/{app_id}/{job_id}/manifest.json")
  AssertionError: the download address does not name this job's manifest
  Expected: the presigned path ends in /<appId>/<jobId>/manifest.json; GET of the signed form -> 200 with JSON {"Output": [{"fileName": ..., "schemaName": ...}, ...]}; GET of the same path with the query stripped -> 403 with XML <Code>AccessDenied</Code><Message>Access Denied</Message> (lines 155-159 of the check).
  Actual (emulator, services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state/codegen_artifact.rs):
    line 74:  const CODEGEN_ARTIFACT_PREFIX: &str = "/codegen-artifacts/";
    line 140: pub fn codegen_artifact_path(app_id, job_id) -> format!("{CODEGEN_ARTIFACT_PREFIX}{app_id}/{job_id}")
    line 25:  pub const CODEGEN_ARTIFACT_MEDIA_TYPE: &str = "application/zip";
    line 362: fn archived(..) -> a ZipWriter archive of the rendered project, held as the published object
    line 211: let download_url = address.published(&job.app_id, &job.id)?;  // presigns that path
  So the address is correctly presigned but names /codegen-artifacts/<appId>/<jobId> and resolves to a zip, not to <appId>/<jobId>/manifest.json resolving to the manifest document.

Cause 2 — [mismatch] amplifyuibuilder.create-theme-fresh-token-same-name-rejected
  check_amplifyuibuilder_create_theme_fresh_token_same_name_rejected.py, line 117:
    theme = {"name": ..., "values": [{"key": "tokens", "value": {"children": [{"key": "accent", "value": {"value": "#2a6f97"}}]}}], "tags": {...}}
    original = uib.create_theme(appId=.., environmentName=.., clientToken=token, themeToCreate=theme)["entity"]
    replay   = uib.create_theme(appId=.., environmentName=.., clientToken=token, themeToCreate=theme)["entity"]
    assert replay["id"] == original["id"]            # PASSED
    assert replay["name"] == theme["name"]           # PASSED
    assert replay["values"] == theme["values"]
  AssertionError: replayed values [{'key': 'tokens', 'value': {'children': [{'key': 'accent', 'value': {'value': '#2a6f97', 'children': []}}]}}]
  Expected: the submitted member set, i.e. the leaf ThemeValue holding only `value`.
  Actual:   an added `children: []` on the leaf ThemeValue.
  The check never reaches its later assertions (the 409 "Item name already exists" refusal for a fresh token on a taken name, the post-refusal ListThemes, the GetTheme read), so nothing is claimed about those here.

Model (smithy_query, services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  CodegenJobAsset = structure { downloadUrl: String } — "The URL to use to access the asset"; no pattern/length, so the address shape is recorded behavior only.
  ThemeValue = structure { value: String, children: ThemeValuesList } — both optional, neither defaulted.
  GetCodegenJob GET /app/{appId}/environment/{environmentName}/codegen-jobs/{id}; appId @httpLabel @pattern ^d[a-z0-9]+$ @length 1-20; output job -> CodegenJob.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Cause 1: run check amplifyuibuilder.codegen-job-asset-unsigned-download-refused. By hand: amplify CreateApp; CreateComponent in environment <env>; StartCodegenJob with renderConfig.react = {module: es2020, target: es2015, script: jsx, apiConfiguration: {noApiConfig: {}}}; poll GetCodegenJob until status is `succeeded`; read job.asset.downloadUrl. Strip the query: the path is /codegen-artifacts/<appId>/<jobId>, where AWS's ends in /<appId>/<jobId>/manifest.json.
3. GET the signed address: AWS answers 200 with a JSON manifest whose Output entries carry fileName and schemaName (the .jsx entries naming exactly the app environment's components). The emulator serves an application/zip archive.
4. GET the same path with the signature query removed: AWS refuses 403 with XML <Error><Code>AccessDenied</Code><Message>Access Denied</Message></Error>. Confirm the emulator's artifact route does the same once the path is corrected.
5. Cause 2: run check amplifyuibuilder.create-theme-fresh-token-same-name-rejected. By hand: POST /app/<appId>/environment/<env>/themes?clientToken=<uuid> with themeToCreate.values = [{"key":"tokens","value":{"children":[{"key":"accent","value":{"value":"#2a6f97"}}]}}] and compare the 200 payload's `values` to the submitted body byte-for-member: the emulator adds `children: []` to the leaf ThemeValue.
6. Repeat the POST with the SAME clientToken (the idempotent replay) — the echo must again be the submitted member set, and the theme id must be unchanged.
7. Do not change the GetTheme read projection while fixing cause 2: the read IS expected to fill the empty `children` list (asserted and passing in amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each).
8. Re-replay both check ids in trace_ids before closing.
