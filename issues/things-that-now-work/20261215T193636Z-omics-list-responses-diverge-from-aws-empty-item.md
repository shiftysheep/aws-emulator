Issue-Source: trace-sweep-divergence
Issue-Trace: omics-get-and-list-read-set-export-job-not-found
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-get-and-list-read-set-export-job-not-found omics-reference-reads-after-reference-store-deleted-not-found omics-reference-import-from-s3-serves-metadata
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|ListReadSetExportJobs|2xx->2xx|$.exportJobs
Issue-Key: omics|ListReferences|2xx->2xx|$.references
Issue-Key: omics|ListReferences|2xx->2xx|$.references[*]
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 039105b4aaf000a1d6659cb0844d8b364e208159

# omics list responses diverge from AWS: empty item lists emitted and an extra reference listed

> _Note: this issue was identified against the code base at commit `039105b4aaf000a1d6659cb0844d8b364e208159`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReadSetExportJobs

## Description
Three 200-response body divergences in the omics storage list operations: two paginated listings materialize their item list as an empty JSON array where the recorded AWS body omits the member entirely, and ListReferences on a reference store lists a reference AWS never created. A fixer must close ALL THREE causes below (3 in total) before submitting; each names its own fixture and step.

Cause 1 of 3: ListReadSetExportJobs serializes exportJobs as [] when the sequence store has no export jobs.
AWS: Smithy: ListReadSetExportJobs (POST /sequencestore/{sequenceStoreId}/exportjobs, code 200 (defaulted), @readonly, endpoint hostPrefix control-storage-); output shape ListReadSetExportJobsResponse models exactly two members, nextToken (NextToken, optional) and exportJobs (ExportReadSetJobDetailList, type list, NOT @required); @paginated{inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: exportJobs}. Because exportJobs is an optional collection, AWS's restJson1 serializer omits it rather than emitting an empty array: the recorded 200 body for a sequence store with no matching export jobs carries no exportJobs key at all. Status 200, no error code and no error message are involved — presence-or-absence of the member is the whole requirement.
Emulator: the 200 body carries "exportJobs": [] — the member is present and set to an empty array where the recording has no such key.
Why: a client that distinguishes an absent optional collection from a positively-empty one reads the two bodies differently. Raw-JSON consumers (`if 'exportJobs' in body`), JSON-schema/strict-presence checks and diffs against a recorded AWS body all see a member AWS never sent, so "nothing is known about export jobs" is reported as "there are definitively zero export jobs".
Fix: the ListReadSetExportJobs output serializer (restJson1 serialization of ListReadSetExportJobsResponse) — skip the optional exportJobs member when the filtered result set is empty, the way nextToken is already skipped when there is no further page, instead of defaulting it to an empty list.
Traces: omics-get-and-list-read-set-export-job-not-found#task#3.

Cause 2 of 3: ListReferences serializes references as [] when the reference store has no references to list.
AWS: Smithy: ListReferences (POST /referencestore/{referenceStoreId}/references, code 200 (defaulted), @readonly, hostPrefix control-storage-); output shape ListReferencesResponse members = nextToken (NextToken, optional) and references (ReferenceList, type list, marked @required in the model); @paginated items = references. The model marks references required, but recorded behavior governs the wire here: the recorded AWS 200 body for this request carries NO references key at all, so AWS omits the empty collection despite the @required annotation. Status 200, no error code, no message.
Emulator: the 200 body carries "references": [] where the recording has no references member.
Why: same client-visible consequence as cause 1 — an unset collection is reported as an empty one, so presence-sensitive consumers and recorded-body diffs disagree with AWS. The direction matters for a required member in particular: SDK users see a defaulted empty list either way, but raw-wire consumers see an extra key.
Fix: the ListReferences output serializer (restJson1 serialization of ListReferencesResponse) — omit references when the result set is empty rather than emitting []. Causes 1 and 2 are the same empty-collection convention and should be fixed together with the storage list serialization path.
Traces: omics-reference-reads-after-reference-store-deleted-not-found#task#3.

Cause 3 of 3: ListReferences lists an extra reference that AWS's recorded reference store does not contain.
AWS: recorded behavior only (the Smithy model constrains the shape of ListReferences, not which references exist). The recorded 200 body for ListReferences on the probe's reference store contains exactly one entry in references: the single reference materialized by the one import job AWS accepted into that store. A reference-import request AWS rejected creates no reference, so it contributes no entry to the listing.
Emulator: the 200 body carries a SECOND references entry — references[1] — for the same reference store, with its own generated reference id, the same md5 and name as the accepted import, status ACTIVE, and creationTime/updateTime equal to the first entry's. (The ids, names, md5 and timestamps shown by any one replay are per-run values, not requirements; the requirement is the entry COUNT and which import jobs produced entries.)
Why: a client enumerating a reference store sees a duplicate reference that does not exist in AWS — paginated enumeration returns more items than AWS, counts and filter results are wrong, and callers that resolve a reference by name/md5 to a single id get two candidates and must pick arbitrarily. Downstream GetReference/StartReadSetImportJob calls keyed on "the" reference in the store become nondeterministic.
Hypothesis: this store's extra reference is the residue of the StartReferenceImportJob at step task#7 of the same fixture, which AWS rejects with 404 ResourceNotFoundException "The specified reference store does not exist." but the emulator answers 200 — the wrongly-accepted job then imports a reference into state. That status divergence itself is already filed as 20261209T095419Z-omics-validation-and-not-found-paths-accept-invalid.md; that issue carries only the StartReferenceImportJob step's replay key, so the resulting ListReferences body divergence is left unexercised by it and is filed here.
Fix: omics reference-store state, in the StartReferenceImportJob handler's store resolution and the reference materialization it drives — a reference import must not insert a reference when the target reference store does not resolve, so ListReferences on the surviving store lists only references from accepted imports.
Traces: omics-reference-import-from-s3-serves-metadata#task#10 (and, for the status that precedes it, step task#7 of the same fixture).

Related but NOT covering these causes: 20261213T221935Z-omics-sequence-store-job-listings-emit-an-empty.md is the identical empty-collection fault on ListReadSetActivationJobs and ListReadSetImportJobs and 20261212T104607Z-omics-listreferenceimportjobs-emits-an-empty-importjobs-list-where.md the same on ListReferenceImportJobs; each carries only its own operations' replay keys, so neither exercises ListReadSetExportJobs or ListReferences. 20261213T073203Z-omics-read-responses-omit-members-aws-always-returns.md is the inverse fault (members AWS does send that the emulator omits).

## Evidence
Cause 1: ListReadSetExportJobs, fixture omics-get-and-list-read-set-export-job-not-found step task#3. Status: expected 200, got 200 (status agrees; the divergence is body-only). Body: $.exportJobs — type_mismatch, expected None (member absent from the recorded AWS response), got [] (member present as an empty array). No error code or error message involved. Smithy citation: ListReadSetExportJobsResponse members = {nextToken: NextToken (optional), exportJobs: ExportReadSetJobDetailList (list, optional)}; @paginated items = exportJobs; http POST /sequencestore/{sequenceStoreId}/exportjobs, code 200.

Cause 2: ListReferences, fixture omics-reference-reads-after-reference-store-deleted-not-found step task#3. Status: expected 200, got 200. Body: $.references — type_mismatch, expected None (member absent), got []. Smithy citation: ListReferencesResponse members = {nextToken: NextToken (optional), references: ReferenceList (list, @required)}; @paginated items = references; http POST /referencestore/{referenceStoreId}/references, code 200. Recorded AWS body omits the member notwithstanding @required.

Cause 3: ListReferences, fixture omics-reference-import-from-s3-serves-metadata step task#10. Status: expected 200, got 200. Body: $.references[1] — extra, expected None (the recorded AWS references list has exactly one entry), got a second entry for the same referenceStoreId with its own reference id, status ACTIVE and the accepted import's md5/name (one replay's values: id 5000000001, referenceStoreId 4000000000, md5 38c0ae03092e11b377daff785d0a762e, name sim2real-probe-genome-a4e9f943, creationTime == updateTime — all per-run values, the requirement is that there be exactly one entry). Preceding step in the same fixture, task#7: StartReferenceImportJob expected 404 with message 'The specified reference store does not exist.' and an x-amzn-errortype error header, got 200 with no message — the accepted-but-should-have-been-rejected import that supplies the extra reference.

## Steps to Reproduce
1. Replay fixture omics-get-and-list-read-set-export-job-not-found against the emulator. At step task#3 it issues ListReadSetExportJobs (POST /sequencestore/{sequenceStoreId}/exportjobs) against a sequence store with no matching export jobs. Observe the 200 body {"exportJobs": []}; the recorded AWS response contains no exportJobs member. Expected: the optional item-list member is omitted when the result set is empty.
2. Replay fixture omics-reference-reads-after-reference-store-deleted-not-found. At step task#3 it issues ListReferences (POST /referencestore/{referenceStoreId}/references) with nothing to list. Observe the 200 body {"references": []}; the recorded AWS response contains no references member. Expected: references omitted when empty.
3. Replay fixture omics-reference-import-from-s3-serves-metadata. At step task#7 it issues StartReferenceImportJob against a reference store that does not exist; AWS answers 404 ResourceNotFoundException ("The specified reference store does not exist.") while the emulator answers 200 and admits the import.
4. At step task#10 of that same fixture, ListReferences on the reference store returns TWO entries in references where the recorded AWS body has exactly one. Expected: only the reference created by the single accepted import job is listed; a rejected reference-import job must leave no reference in state.
