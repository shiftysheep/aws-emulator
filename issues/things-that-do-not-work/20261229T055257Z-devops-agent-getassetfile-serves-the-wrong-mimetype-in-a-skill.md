Issue-Source: trace-sweep-divergence
Issue-Trace: devops-agent-agent-space-asset-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: devops-agent-agent-space-asset-lifecycle
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent|GetAssetFile|2xx->2xx|$.file.metadata.mimeType
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: 333c434ccdb0ab710a869caac29a65d04b541382

# GetAssetFile serves the wrong mimeType in a skill asset file's metadata document

> _Note: this issue was identified against the code base at commit `333c434ccdb0ab710a869caac29a65d04b541382`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAssetFile

## Description
Cause 1 of 1: GetAssetFile reports a `mimeType` member in `$.file.metadata` that does not match the media type the real service maintains for a file of a `skill` asset.

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-devopsagent-devopsagent) types `AssetFile$metadata` as an open `Document` (`smithy_query shape=AssetFile`: member `metadata` -> `Document`, `document: true`, doc "The metadata for this file") and `AssetType` is an open string, so the model states nothing about which members that document carries or what value any of them takes. What the recording shows is that for a file of a `skill` asset — an asset whose item the agent plane AUTHORS as a set of files, read back through `GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+}` with HTTP 200 — the served document's `mimeType` member is `text/markdown`, the media type of the authored text form the file is held in. The `mimeType` member is service-maintained: its value is a property of the stored file (the asset's type and the form its content is held in), not a value echoed from the request that wrote the file. The emulator's own tree already records this reading: services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs lines 177-183 note that in corpus `simparity-wire-aws-v1` "a skill's file stored under the very same suffix is served as the markdown it was authored as (fixture `devops-agent-agent-space-asset-lifecycle`)", while an artifact's one file is served as the type its suffix publishes.

Emulator: the same step answers HTTP 200 — status and overall response shape are correct — but `$.file.metadata.mimeType` is `application/json` instead of `text/markdown`. The replay reports exactly `$.file.metadata.mimeType: value_mismatch (expected 'text/markdown', got 'application/json')`; every other member of the response (`path`, `content`, `version`, `createdAt`, `updatedAt`, and the caller-described metadata members) matched. Here `mimeType` is the fixed member name and `text/markdown`/`application/json` are the values; the value is not a per-run value — it is derived from the asset's type and the stored body form, so it is stable for a given asset type and stored form and is a requirement, not an environment artifact.

Hypothesis: the only route by which `application/json` can reach that document in the current implementation is the caller-described metadata winning over the service-maintained value. `AssetFileRecord::metadata_to_api` (state.rs ~1782) computes the maintained media type via `maintained_media_type(asset_type, path, body)` — which for `skill` (`files_typed_by_name: false`, state.rs ~212) returns `stored_form_media_type(body)` = `text/markdown` for a `Text` body — and then merges it through `metadata_with_maintained` (state.rs ~2072), which inserts the maintained pair only with `entry(...).or_insert_with(...)`. So any `mimeType` a caller wrote into the file's own metadata document on the create/update is kept and the service's own value is dropped. The recording shows the service-maintained media type is what is served, so the precedence is inverted: a service-maintained member describes the stored resource and must replace, not defer to, a caller-supplied member of the same name. (Only `mimeType` diverged in this fixture, so the caller-described members that are genuinely the caller's — e.g. a skill's `name`/`agent_types` — must keep round-tripping unchanged.)

Why: a client that reads `file.metadata.mimeType` to decide how to decode or render an asset file — the documented purpose of a media type — is told the file is JSON when the service actually holds authored markdown. Any client that content-negotiates, pretty-prints, parses, or picks a viewer off that member mis-handles every skill file whose writer declared a different type, and a client that round-trips a file through write-then-read sees a media type the service would never report. Because the status is 200 and the rest of the body is correct, the error is silent: nothing signals that the media type is the caller's stale declaration rather than the service's.

Fix: the metadata-rendering seam in this service's state, not the GetAssetFile handler (the handler correctly delegates to `AssetFileRecord::to_api`). The maintained-member merge must make the service-maintained `mimeType` authoritative over a described member of the same name, keeping every other described member as written; because `to_api`/`to_summary` share `metadata_to_api`, fixing it there also fixes `ListAssetFiles`/`GetAssetContent` summaries, which must not disagree about the same file's media type.

Traces: fixture `devops-agent-agent-space-asset-lifecycle`, step `task#5` (GetAssetFile, expected 200 / actual 200, `$.file.metadata.mimeType` expected 'text/markdown', got 'application/json'). The artifact-asset fixtures `devops-agent-delete-asset-file-path-validation`, `devops-agent-get-asset-content-version-bounds` and `devops-agent-get-asset-file-input-bounds` pass today and are the regression guard for the typed-by-name case, which must keep serving the suffix's published type.

No existing open issue covers this; the one open devops-agent-related issue (20261221T014316Z-cloudformation-devops-agent-a-stack-that-rolls-back.md) is a CloudFormation rollback-event issue and is unrelated.

## Evidence
Replay of corpus `simparity-wire-aws-v1` against the emulator (emulator_up: true, /__admin/health 200):

  fixture_id: devops-agent-agent-space-asset-lifecycle
  step_key:   task#5
  service:    devops-agent
  operation:  GetAssetFile
  verdict:    mismatch
  expected_status: 200   actual_status: 200
  detail: $.file.metadata.mimeType: value_mismatch (expected 'text/markdown', got 'application/json')
  divergence_key: service=devops-agent|GetAssetFile|status=200->200|keys=$.file.metadata.mimeType
  affected: [devops-agent-agent-space-asset-lifecycle#task#5] (affected_count: 1)
  stub_path: (none)   owned_by: (none)

Expected (AWS, recorded): HTTP 200, `$.file.metadata.mimeType` == "text/markdown" for a file of a `skill` asset held as an authored text body.
Actual (emulator):        HTTP 200, `$.file.metadata.mimeType` == "application/json".

Supporting model/source references:
- smithy_query(query="operation", operation="GetAssetFile"): GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+}, success 200, output member `file` (AssetFile) required.
- smithy_query(query="shape", shape="AssetFile"): member `metadata` targets `Document` (open document, no modeled members) — hence "recorded behavior only" for the member's value.
- services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:177-183 (recorded-behaviour note: a skill's file is served as the markdown it was authored as, citing this very fixture), :198-213 (`skill` rule, `files_typed_by_name: false`), :2028-2036 (`maintained_media_type`), :2045-2050 (`stored_form_media_type` -> text/markdown for a Text body), :2072-2087 (`metadata_with_maintained`, caller-described member wins via `or_insert_with`), :1782-1788 (`AssetFileRecord::metadata_to_api`).

## Steps to Reproduce
1. Boot the emulator from this checkout and confirm it serves devops-agent (/__admin/health returns 200).
2. Replay wire fixture `devops-agent-agent-space-asset-lifecycle` from trace set `simparity-wire-aws-v1`.
3. Let the fixture run through its asset-lifecycle phase: create an agent space, create a `skill` asset whose content materialises one authored text file, and (as the fixture does) write/update that file's own metadata document.
4. At step `task#5` the fixture issues GetAssetFile for that file: GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+}.
5. Compare the response body against the recording. The status is 200 as expected, but `$.file.metadata.mimeType` comes back `application/json` where the recording has `text/markdown`.
6. Re-replay `devops-agent-delete-asset-file-path-validation`, `devops-agent-get-asset-content-version-bounds` and `devops-agent-get-asset-file-input-bounds` after any fix: those read files of `artifact` assets, which are typed by name, and must continue to pass.
