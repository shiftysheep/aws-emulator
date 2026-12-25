Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: omics.abort-multipart-read-set-upload-removes-from-list omics.list-multipart-read-set-uploads-reflects-created-upload omics.upload-read-set-part-to-completed-upload-rejected omics.upload-read-set-part-source2-on-ubam-upload-rejected omics.delete-workflow-with-version-conflict-rejected omics.start-run-deleted-run-cache-not-found-rejected omics.start-run-batch-duplicate-request-id-returns-original-batch
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics.abort-multipart-read-set-upload-removes-from-list|run#13|KeyError|after_ids = {item["uploadId"] for item in omics.list_multipart_read_set_uploads(sequenceStoreId=store_id)["uploads"]}
Issue-Key: omics.list-multipart-read-set-uploads-reflects-created-upload|run#18|KeyError|after_ids = {i["uploadId"] for i in omics.list_multipart_read_set_uploads(sequenceStoreId=store_id)["uploads"]}
Issue-Key: omics.upload-read-set-part-to-completed-upload-rejected|run#14|KeyError|open_ids.update(u["uploadId"] for u in page["uploads"])
Issue-Key: omics.upload-read-set-part-source2-on-ubam-upload-rejected|_parts#9|KeyError|out.extend((p["partNumber"], p["partSource"], p["checksum"]) for p in page["parts"])
Issue-Key: omics.delete-workflow-with-version-conflict-rejected|_wait_workflow_version_gone#13|KeyError|names = [v["versionName"] for v in omics.list_workflow_versions(workflowId=workflow_id)["items"]]
Issue-Key: omics.start-run-deleted-run-cache-not-found-rejected|_cache_ids#44|KeyError|return {c["id"] for page in omics.get_paginator("list_run_caches").paginate() for c in page["items"]}
Issue-Key: omics.start-run-batch-duplicate-request-id-returns-original-batch|_listed_ids#34|KeyError|return {b["id"] for page in pages for b in page["items"]}
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 264aab65c582d0e3d8f420ce4cad2c075876eb5a

# omics list responses drop the item-list member when the page is empty: ListMultipartReadSetUploads, ListReadSetUploadParts, ListWorkflowVersions, ListRunCaches and ListBatch omit uploads/parts/items (5 causes)

> _Note: this issue was identified against the code base at commit `264aab65c582d0e3d8f420ce4cad2c075876eb5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMultipartReadSetUploads

## Description
Five omics paginated listings answer 200 with the item-list member MISSING from the body whenever the page has nothing in it; the same operation does carry the member when the page is non-empty. Every failing check below indexes the documented item key on a listing it has just emptied (an upload aborted/completed, a workflow version deleted, a run cache deleted, a batch name that matches nothing, a part source with no parts) and dies with a botocore KeyError on that key. The emulator's handlers DO build the list (list_multipart_read_set_uploads.rs returns `uploads` as a populated Vec; list_run_caches.rs returns `items: Some(items)`), so the member is being skipped in the restJson1 output-serialization path for these response shapes, not in the handler bodies. A fixer must close ALL FIVE causes below (5 in total) before submitting; each names its own failing checks.

IMPORTANT for the fix: several ALREADY-FILED omics issues demand the OPPOSITE convention on OTHER operations (20261218T203005Z-omics-sequence-store-response-bodies-disagree-with-aws.md for ListReadSets/ListSequenceStores, 20261215T193636Z-omics-list-responses-diverge-from-aws-empty-item.md for ListReadSetExportJobs/ListReferences, 20261213T221935Z-omics-sequence-store-job-listings-emit-an-empty.md, 20261212T104607Z-omics-listreferenceimportjobs-emits-an-empty-importjobs-list-where.md, 20261217T193158Z-omics-listreferencestores-emits-an-empty-referencestores-array-where.md). Those name operations where the recorded AWS body omits the empty collection. The convention is therefore PER OPERATION, not service-wide: a blanket "skip every empty collection" rule in the shared serializer is what makes the five operations named here diverge, and a blanket "always emit []" rule would re-break the operations those issues name. None of those issues names any of the five operations below, so none covers these causes.

Cause 1 of 5: ListMultipartReadSetUploads omits `uploads` when the sequence store holds no in-progress upload.
AWS: Smithy: ListMultipartReadSetUploads (POST /sequencestore/{sequenceStoreId}/uploads, code 200 [defaulted], @readonly, endpoint hostPrefix control-storage-); output shape ListMultipartReadSetUploadsResponse models exactly nextToken (NextToken, optional, @length 1..6144) and uploads (MultipartReadSetUploadList, type list); @paginated{inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: uploads}. Recorded behavior: the 200 body carries the `uploads` member on every page, including the page returned after the store's only upload was aborted or completed, where it is the empty array []. Status 200; no error code and no error message are involved — presence of the member is the whole requirement.
Emulator: the 200 body for a store with no in-progress upload carries NO `uploads` key at all (the very same call made while one upload exists does carry it, and that read succeeds). The SDK raises `KeyError: 'uploads'`.
Why: a client enumerating in-progress uploads — the documented way to observe that an abort or a complete took effect — cannot read the empty page at all. Every SDK/paginator consumer that does `resp["uploads"]` or `page["uploads"]` (the natural form for a @paginated items member) raises instead of seeing zero uploads, so "the upload is gone" is indistinguishable from a crash, and absence is reported where AWS reports a definitively empty set.
Fix: the restJson1 output serialization of ListMultipartReadSetUploadsResponse (reached from services/service-com-amazonaws-omics-omics/src/ops/list_multipart_read_set_uploads.rs, whose handler already returns the member) — emit `uploads` as [] for an empty page, the way a non-empty page already emits it, instead of skipping the member.
Traces: omics.abort-multipart-read-set-upload-removes-from-list, omics.list-multipart-read-set-uploads-reflects-created-upload, omics.upload-read-set-part-to-completed-upload-rejected.

Cause 2 of 5: ListReadSetUploadParts omits `parts` when the requested partSource has no parts.
AWS: Smithy: ListReadSetUploadParts (POST /sequencestore/{sequenceStoreId}/upload/{uploadId}/parts, code 200 [defaulted], @readonly, hostPrefix control-storage-); input requires sequenceStoreId, uploadId and partSource (ReadSetPartSource, @required); output shape ListReadSetUploadPartsResponse models nextToken (NextToken, optional) and parts (ReadSetUploadPartList, type list); @paginated items = parts. Recorded behavior: the 200 body carries `parts` for a partSource to which nothing has been uploaded (here SOURCE2 of a uBAM upload, whose SOURCE2 part was refused), as the empty array []. Status 200, no error code, no message.
Emulator: the 200 body carries no `parts` key, and the SDK raises `KeyError: 'parts'`.
Why: the listing is how a caller verifies that a refused UploadReadSetPart stored nothing. With the member absent, that verification cannot be made at all: the client crashes rather than observing zero parts, and presence-sensitive consumers read "no information about parts" where AWS states "no parts".
Fix: the restJson1 output serialization of ListReadSetUploadPartsResponse (reached from services/service-com-amazonaws-omics-omics/src/ops/list_read_set_upload_parts.rs) — emit `parts` as [] for an empty page.
Traces: omics.upload-read-set-part-source2-on-ubam-upload-rejected.

Cause 3 of 5: ListWorkflowVersions omits `items` when the workflow has no versions left.
AWS: Smithy: ListWorkflowVersions (GET /workflow/{workflowId}/version, code 200, @readonly, endpoint hostPrefix workflows-); output shape ListWorkflowVersionsResponse models items (WorkflowVersionList, type list) and nextToken (WorkflowVersionListToken, optional); @paginated{inputToken: startingToken, outputToken: nextToken, pageSize: maxResults, items: items}. Recorded behavior: the 200 body carries `items` after the workflow's last version is deleted, as the empty array []. Status 200, no error code, no message.
Emulator: the 200 body carries no `items` key once the workflow has no versions; the SDK raises `KeyError: 'items'`.
Why: a caller polling ListWorkflowVersions to learn that the version it deleted is gone — the precondition AWS requires before DeleteWorkflow is accepted — cannot read that answer, so the documented delete-the-versions-then-delete-the-workflow sequence cannot be driven through the emulator.
Fix: the restJson1 output serialization of ListWorkflowVersionsResponse (reached from services/service-com-amazonaws-omics-omics/src/ops/list_workflow_versions.rs) — emit `items` as [] for an empty page.
Traces: omics.delete-workflow-with-version-conflict-rejected.

Cause 4 of 5: ListRunCaches omits `items` when no run cache exists.
AWS: Smithy: ListRunCaches (GET /runCache, code 200, @readonly, hostPrefix workflows-); output shape ListRunCachesResponse models items (RunCacheList, type list) and nextToken (ListToken, optional); @paginated items = items. Recorded behavior: the 200 body carries `items` after the account's only run cache is deleted, as the empty array []. Status 200, no error code, no message.
Emulator: the 200 body carries no `items` key; the SDK raises `KeyError: 'items'`. Note the handler itself sets `items: Some(items)` even for an empty vector (services/service-com-amazonaws-omics-omics/src/ops/list_run_caches.rs:254-257), which confirms the member is dropped during serialization.
Why: ListRunCaches is the account-level enumeration a client polls to confirm a DeleteRunCache took effect; with the member absent that confirmation raises instead of returning zero caches.
Fix: the restJson1 output serialization of ListRunCachesResponse — emit `items` as [] for an empty page rather than skipping an empty collection.
Traces: omics.start-run-deleted-run-cache-not-found-rejected.

Cause 5 of 5: ListBatch omits `items` when the filter matches no run batch.
AWS: Smithy: ListBatch (GET /runBatch, code 200, @readonly, hostPrefix workflows-); input filters maxItems/startingToken/status/name/runGroupId (all @httpQuery); output shape ListBatchResponse models items (BatchList, type list) and nextToken (ListToken, optional); @paginated{inputToken: startingToken, outputToken: nextToken, pageSize: maxItems, items: items}. Recorded behavior: the 200 body carries `items` for a name= filter that matches no batch, as the empty array []. Status 200, no error code, no message.
Emulator: the 200 body carries no `items` key for a non-matching filter; the SDK raises `KeyError: 'items'`.
Why: a filtered listing that matches nothing is the normal negative answer here — it is how a client proves a replayed StartRunBatch did NOT create a second batch under the replay's name. Raising instead of returning an empty page makes the "no such batch" answer unobservable and breaks every paginator loop over a filtered ListBatch.
Fix: the restJson1 output serialization of ListBatchResponse (reached from services/service-com-amazonaws-omics-omics/src/ops/list_batch.rs) — emit `items` as [] for an empty/filtered-out page.
Traces: omics.start-run-batch-duplicate-request-id-returns-original-batch.

## Evidence
All five causes were produced by replaying suite simparity-behavioral-aws-v1 against the emulator built from this checkout (60/74 checks passed; omics 56/66).

Cause 1 — ListMultipartReadSetUploads, `uploads`:
  omics.list-multipart-read-set-uploads-reflects-created-upload: the FIRST read, taken while the created upload is in progress, succeeds and its item's sourceFileType/subjectId/sampleId/name all match. The SECOND read, taken after AbortMultipartReadSetUpload, fails:
    `after_ids = {i["uploadId"] for i in omics.list_multipart_read_set_uploads(sequenceStoreId=store_id)["uploads"]}` -> `KeyError: 'uploads'`
  omics.abort-multipart-read-set-upload-removes-from-list: same pair — the pre-abort read succeeds, the post-abort read raises `KeyError: 'uploads'`.
  omics.upload-read-set-part-to-completed-upload-rejected: `open_ids.update(u["uploadId"] for u in page["uploads"])` over the ListMultipartReadSetUploads paginator -> `KeyError: 'uploads'` once the upload has been completed.
  Expected: 200 with `"uploads": []`. Got: 200 with no `uploads` member.

Cause 2 — ListReadSetUploadParts, `parts`:
  omics.upload-read-set-part-source2-on-ubam-upload-rejected: `out.extend((p["partNumber"], p["partSource"], p["checksum"]) for p in page["parts"])` over the ListReadSetUploadParts paginator with partSource="SOURCE2" -> `KeyError: 'parts'`.
  Expected: 200 with `"parts": []`. Got: 200 with no `parts` member.

Cause 3 — ListWorkflowVersions, `items`:
  omics.delete-workflow-with-version-conflict-rejected: `names = [v["versionName"] for v in omics.list_workflow_versions(workflowId=workflow_id)["items"]]` -> `KeyError: 'items'` after the workflow's only version was deleted.
  Expected: 200 with `"items": []`. Got: 200 with no `items` member.

Cause 4 — ListRunCaches, `items`:
  omics.start-run-deleted-run-cache-not-found-rejected: `return {c["id"] for page in omics.get_paginator("list_run_caches").paginate() for c in page["items"]}` -> `KeyError: 'items'` after DeleteRunCache.
  Expected: 200 with `"items": []`. Got: 200 with no `items` member. The handler sets `items: Some(items)` (list_run_caches.rs:254-257), so the drop is in serialization.

Cause 5 — ListBatch, `items`:
  omics.start-run-batch-duplicate-request-id-returns-original-batch: `return {b["id"] for page in pages for b in page["items"]}` over `get_paginator("list_batch").paginate(name=replay_name)` -> `KeyError: 'items'` for a name that matches no batch. The same helper with the batch's real name succeeds and returns the batch, so only the empty/filtered-out page diverges.
  Expected: 200 with `"items": []`. Got: 200 with no `items` member.

In every case the status is 200 and no error code or error message is involved; the divergence is purely the presence of the modeled @paginated items member. The ids, store ids, upload ids and names in any one replay are per-run values, not requirements.

## Steps to Reproduce
1. ListMultipartReadSetUploads: CreateSequenceStore, then CreateMultipartReadSetUpload; call ListMultipartReadSetUploads(sequenceStoreId=...) and observe the 200 body contains "uploads" with one entry. AbortMultipartReadSetUpload (or CompleteMultipartReadSetUpload) that upload, then call ListMultipartReadSetUploads again on the same store: the 200 body has no "uploads" key and an SDK read of resp["uploads"] raises KeyError. Expected: "uploads": [].
2. ListReadSetUploadParts: create a uBAM multipart read-set upload, upload nothing to SOURCE2 (or let a SOURCE2 part be refused), then call ListReadSetUploadParts(sequenceStoreId=..., uploadId=..., partSource="SOURCE2"): the 200 body has no "parts" key. Expected: "parts": [].
3. ListWorkflowVersions: CreateWorkflow, CreateWorkflowVersion, then DeleteWorkflowVersion; call ListWorkflowVersions(workflowId=...): the 200 body has no "items" key. Expected: "items": [].
4. ListRunCaches: CreateRunCache, then DeleteRunCache; call ListRunCaches (or paginate it): the 200 body has no "items" key. Expected: "items": [].
5. ListBatch: StartRunBatch under one name, then call ListBatch(name=<a name no batch carries>) (or paginate it): the 200 body has no "items" key, while ListBatch(name=<the batch's name>) does carry "items". Expected: "items": [] for the non-matching filter.
6. Replay the checks listed in trace_ids to confirm; each one dies today on the KeyError quoted under Evidence.
