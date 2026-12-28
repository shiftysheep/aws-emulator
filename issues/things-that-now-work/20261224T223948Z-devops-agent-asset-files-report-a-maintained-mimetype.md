Issue-Source: trace-sweep-divergence
Issue-Trace: devops-agent-delete-asset-file-path-validation
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: devops-agent-delete-asset-file-path-validation devops-agent-get-asset-content-version-bounds devops-agent-get-asset-file-input-bounds
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent|GetAssetFile|2xx->2xx|$.file.metadata.mimeType
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: fdcfda8ced0a1ce5f9108ea075a96a74ce08eafe

# devops-agent asset files report a maintained mimeType derived from the body union member, not from the file

> _Note: this issue was identified against the code base at commit `fdcfda8ced0a1ce5f9108ea075a96a74ce08eafe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAssetFile

## Description
Cause 1 of 1: GetAssetFile serves the wrong value for the service-maintained `mimeType` member of a stored asset file's metadata document.

AWS: recorded behavior only. The Smithy model types `AssetFile$metadata` as an open `Document` (`com.amazonaws.devopsagent#AssetFile`, member `metadata` -> `Document`, `@document`), and likewise `AssetFileContent$metadata` and `UpdateAssetFileRequest$metadata`; it declares no `mimeType` member and no rule for deriving one, so there is nothing modelled to cite. The recordings show the service does maintain a `mimeType` member in a file's served metadata, and that its value describes the MEDIA TYPE OF THE FILE itself: for the file these steps read, every recording reports `$.file.metadata.mimeType` = `application/json`. The response status is 200 and no error code is involved; the divergence is confined to this one member of the success body.

Emulator: for the same file at the same step it answers 200 with `$.file.metadata.mimeType` = `text/markdown`. The emulator derives the maintained media type SOLELY from which member of the `AssetFileBody` union the content arrived in: `AssetFileBody::Text` -> the fixed constant `text/markdown`, `AssetFileBody::Bytes` -> the generic octet-stream constant. Because that mapping has only two outcomes, `application/json` is unreachable for any stored file whose caller did not literally write `mimeType` into the file's own metadata document, however the file is named and whatever its content is. The same rendering backs GetAssetFile, ListAssetFiles, CreateAssetFile and UpdateAssetFile, so every read of such a file reports the same wrong type (which is why the cluster spans GetAssetFile steps in four separate fixtures).

Why: `metadata.mimeType` is how a client decides how to interpret an asset file's content — whether to parse it, render it, or hand it to a tool. A client that reads a JSON asset file back from this emulator is told the content is `text/markdown`, so it will decline to parse it, or parse it as prose, where against AWS it would see `application/json` and parse it correctly. The value is also round-tripped: a client that reads the metadata and writes it back through UpdateAssetFile would persist `text/markdown` as an explicitly declared type, making the wrong value permanent.

Fix: the service's state rendering of a stored file's metadata, not any one handler — `maintained_media_type` and `AssetFileRecord::metadata_to_api` in the devops-agent state module, which `to_api`/`to_summary` feed into `metadata_with_maintained` under the `mimeType` field. The maintained media type must be derived from the FILE (its stored path's media type, the convention the recordings reflect: a `.json` file is `application/json`) rather than from the `AssetFileBody` union member alone, while keeping the existing precedence that a `mimeType` the caller declared in the file's own metadata document still wins (`metadata_with_maintained` inserts only where the member is absent). Fixing it in that one place keeps GetAssetFile, ListAssetFiles, CreateAssetFile and UpdateAssetFile from disagreeing.

Traces: devops-agent-delete-asset-file-path-validation#task#6 (representative); also devops-agent-get-asset-content-version-bounds#task#6, devops-agent-get-asset-content-version-bounds#task#7, devops-agent-get-asset-file-input-bounds#task#3 — all the same cluster, all GetAssetFile, all `$.file.metadata.mimeType`.

No open issue covers this: the three open devops-agent issues are about `nextToken` refusal wording on listings and a CloudFormation rollback event, none of which touch asset-file metadata.

## Evidence
Replay cluster `service=devops-agent|GetAssetFile|status=200->200|keys=$.file.metadata.mimeType`, verdict `mismatch`, 5 steps.

Expected (recorded AWS): HTTP 200, `$.file.metadata.mimeType` = "application/json".
Actual (emulator):       HTTP 200, `$.file.metadata.mimeType` = "text/markdown".
Detail, verbatim: `$.file.metadata.mimeType: value_mismatch (expected 'application/json', got 'text/markdown')`.

Status and every other member of the `AssetFile` body agree; only this member diverges. The emulator's value comes from `maintained_media_type`, which matches `AssetFileBody::Text` to the constant `MEDIA_TYPE_MARKDOWN` ("text/markdown") and `AssetFileBody::Bytes` to the generic octet-stream constant; it has no third outcome, so the recorded `application/json` cannot be produced for a stored text file. `AssetFileRecord::metadata_to_api` then merges that value in under `METADATA_MIME_TYPE_FIELD` ("mimeType") via `metadata_with_maintained`, which inserts it only where the caller's own document does not already carry the member.

Smithy consulted: `GetAssetFile` (GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+}, success 200, output `file` -> `AssetFile` required); `AssetFile.metadata` -> `Document` (`@document`, "The metadata for this file"); `AssetFileContent.metadata` and `UpdateAssetFileRequest.metadata` -> `Document`. The model states no `mimeType` member or derivation rule, hence "recorded behavior only" above.

## Steps to Reproduce
1. Replay fixture `devops-agent-delete-asset-file-path-validation`, step `task#6` (GetAssetFile) against the emulator.
2. Compare `$.file.metadata.mimeType` in the 200 response body against the recorded response: recorded `application/json`, emulator `text/markdown`.
3. The same comparison fails identically at devops-agent-get-asset-content-version-bounds#task#6, devops-agent-get-asset-content-version-bounds#task#7 and devops-agent-get-asset-file-input-bounds#task#3.
4. Equivalently, without the corpus: create an asset holding a text-bodied file named with a `.json` path and no `mimeType` in its own metadata document, then GetAssetFile it — the emulator reports `text/markdown` for the file whatever it is named, because the value depends only on the `AssetFileBody` union member the content arrived in.
