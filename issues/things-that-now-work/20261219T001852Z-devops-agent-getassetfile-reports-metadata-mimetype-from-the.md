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
Issue-Commit: 13c6b13b154b7bb758a8888d1c844db07719aa0a

# devops-agent GetAssetFile reports metadata.mimeType from the path suffix instead of the stored content form

> _Note: this issue was identified against the code base at commit `13c6b13b154b7bb758a8888d1c844db07719aa0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAssetFile

## Description
Cause 1 of 1: `GetAssetFile` answers 200 but the `mimeType` member of the returned `file.metadata` document is wrong for a stored asset file whose path suffix and whose stored content form disagree.

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-devopsagent-devopsagent/smithy-model/com-amazonaws-devopsagent-devopsagent.json) types `AssetFile$metadata` as an open `Document` ("The metadata for this file") and `AssetFile$content` as `AssetFileBody`, a union of a TEXT body and an opaque BYTES body; it names no `mimeType` member and states no rule for deriving one, so the only statement of the rule is the recording. The recorded `GetAssetFile` response for this step is HTTP 200 with `$.file.metadata.mimeType` = `text/markdown` for the file read back. That is the media type of the form the content was stored in (a TEXT body is the markdown this service's assets are authored in), NOT the media type the file's path suffix names — the recorded file's path identifies a different published type. Hypothesis: AWS maintains `mimeType` from the transport form of the content it holds (TEXT -> `text/markdown`, BYTES -> the generic byte-stream type) and from any media type the caller declared in the file's own metadata document, and never from the file name.

Emulator: the same read answers HTTP 200 but with `$.file.metadata.mimeType` = `application/json` — the media type the file's path SUFFIX names. `crate::state::maintained_media_type` (services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs, the `maintained_media_type` fn) consults `mime_guess::from_path(path).first_raw()` FIRST and returns that published suffix type whenever the suffix resolves, falling back to the content form only for a path with no recognised suffix. `AssetFileRecord::metadata_to_api` then completes the served metadata document with that value through `metadata_with_maintained`, so every projection of the file — `GetAssetFile`, and `ListAssetFiles` via `to_summary` — reports the suffix-derived type.

Why: `mimeType` is how a client decides how to interpret an asset file's bytes. A client that reads a markdown-bodied file whose path happens to carry another suffix is told the content is `application/json` and will hand it to a JSON parser (or reject it as the wrong type) where against AWS it would correctly treat it as markdown. The emulator's own documented intent — "the syntax the content happens to parse as never types it" — is inverted here: the NAME types it, and that is the member that diverges. Because the same helper backs the listing projection, the wrong value is also what a client sees before it ever fetches the file.

Fix: the file-metadata projection in `crate::state` — `maintained_media_type` and its caller `AssetFileRecord::metadata_to_api` in services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs. The maintained media type must be taken from the stored `AssetFileBody` variant (TEXT -> `MEDIA_TYPE_MARKDOWN`, BYTES -> `MEDIA_TYPE_OCTET_STREAM`), with a caller-declared `mimeType` in the file's own metadata document still winning via the existing `or_insert_with` in `metadata_with_maintained`; the `mime_guess` path-suffix lookup should not participate in typing a stored file. No existing open issue covers this: the only open devops-agent issue, "devops-agent ListAgentSpaces: forged nextToken refused with wrong ValidationException message", is about pagination-token validation on a different operation.

Traces: devops-agent-agent-space-asset-lifecycle#task#5.

## Evidence
Replay of fixture `devops-agent-agent-space-asset-lifecycle`, step `task#5`, operation `GetAssetFile`, verdict `mismatch`.

Expected (recorded AWS): HTTP 200, `$.file.metadata.mimeType` = `text/markdown`.
Actual (emulator):       HTTP 200, `$.file.metadata.mimeType` = `application/json`.

Replay detail, verbatim: `$.file.metadata.mimeType: value_mismatch (expected 'text/markdown', got 'application/json')`
divergence_key: `service=devops-agent|GetAssetFile|status=200->200|keys=$.file.metadata.mimeType`
affected: devops-agent-agent-space-asset-lifecycle#task#5 (1 step)

The status is correct on both sides; the divergence is confined to the value of the `mimeType` member of the served metadata document. Source of the emulator's value: `maintained_media_type` in services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs returns `mime_guess::from_path(path).first_raw()` when the path suffix resolves to a published IANA type, reaching the content-form fallback (`MEDIA_TYPE_MARKDOWN` for a TEXT body) only when it does not; `AssetFileRecord::metadata_to_api` injects that value under `METADATA_MIME_TYPE_FIELD` ("mimeType").

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `devops-agent-agent-space-asset-lifecycle`.
2. The fixture creates an agent space and an asset, then writes an asset file whose content is sent through the TEXT member of `AssetFileBody` while its path carries a suffix that names a different published media type.
3. At step `task#5` it calls `GetAssetFile` (GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+}) for that file.
4. Inspect `$.file.metadata.mimeType` in the 200 response: the emulator returns `application/json` (the type of the path suffix) where the recording has `text/markdown` (the type of the stored content form).
5. Equivalently, `ListAssetFiles` for the same asset reports the same suffix-derived `mimeType`, since both projections share `AssetFileRecord::metadata_to_api`.
