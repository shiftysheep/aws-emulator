Issue-Source: trace-sweep-divergence
Issue-Trace: omics-get-and-list-read-set-and-activation-job-not-found
Issue-Step: task#4
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-get-and-list-read-set-and-activation-job-not-found omics-get-and-list-read-set-import-job-not-found
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|ListReadSetActivationJobs|2xx->2xx|$.activationJobs
Issue-Key: omics|ListReadSetImportJobs|2xx->2xx|$.importJobs
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: eb7481b74192a146c918ab23be23890e6e0693d4

# omics sequence-store job listings emit an empty job list where AWS omits the member

> _Note: this issue was identified against the code base at commit `eb7481b74192a146c918ab23be23890e6e0693d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReadSetActivationJobs

## Description
Two body-shape divergences with ONE shared root cause in the omics sequence-store job read model: the paginated job listings materialize their optional item list as an empty JSON array instead of omitting the member when there is nothing to list. A fixer must close BOTH causes below (2 in total) before submitting.

Cause 1 of 2: ListReadSetActivationJobs serializes activationJobs as [] when the sequence store has no activation jobs.
AWS: Smithy: ListReadSetActivationJobs (POST /sequencestore/{sequenceStoreId}/activationjobs, code 200, @readonly, hostPrefix control-storage-) output shape ListReadSetActivationJobsResponse models exactly two members, nextToken (NextToken) and activationJobs (ActivateReadSetJobList, type list); neither is @required, and the operation's @paginated items binding is activationJobs. Because activationJobs is optional, AWS's restJson1 serializer omits it entirely rather than emitting an empty array: the recorded 200 body for a sequence store with no matching activation jobs carries no activationJobs key at all. Status 200, no error code, no message — the presence-or-absence of the member is the requirement.
Emulator: the 200 body carries "activationJobs": [] — the member is present and set to an empty array where the recording has no such key.
Why: a client that distinguishes an absent list from an empty one reads the two responses differently; raw-JSON and strict-presence consumers (code doing `if 'activationJobs' in body`, JSON-schema checks, or a diff against a recorded AWS body) see a member AWS never sent, so an empty store is reported as a positively-empty result set rather than an unset one.
Fix: the ListReadSetActivationJobs output serializer (restJson1 serialization of ListReadSetActivationJobsResponse) — skip the optional activationJobs member when the filtered result set is empty, the way nextToken is already skipped when there is no further page, instead of defaulting it to an empty list.
Traces: omics-get-and-list-read-set-and-activation-job-not-found#task#4.

Cause 2 of 2: ListReadSetImportJobs serializes importJobs as [] when the sequence store has no import jobs.
AWS: Smithy: ListReadSetImportJobs (POST /sequencestore/{sequenceStoreId}/importjobs, code 200, @readonly, hostPrefix control-storage-) output shape ListReadSetImportJobsResponse models exactly two members, nextToken (NextToken) and importJobs (ImportReadSetJobList, type list); neither is @required and @paginated items = importJobs. The recorded 200 body for a sequence store with no matching import jobs carries no importJobs key at all. Status 200, no error code, no message.
Emulator: the 200 body carries "importJobs": [] where the recording has no such key.
Why: same client-visible consequence as cause 1 — an absent optional collection is reported as an empty one, so presence-sensitive consumers and recorded-body diffs disagree with AWS.
Fix: the ListReadSetImportJobs output serializer (restJson1 serialization of ListReadSetImportJobsResponse) — omit the optional importJobs member when the result set is empty. Both causes are the same empty-collection convention and should be fixed together in the sequence-store job serialization path.
Traces: omics-get-and-list-read-set-import-job-not-found#task#3.

Related but NOT covering these causes: 20261212T104607Z-omics-listreferenceimportjobs-emits-an-empty-importjobs-list-where.md is the identical fault on the REFERENCE-store operation ListReferenceImportJobs and carries only that operation's replay key, so it leaves these two sequence-store listings unexercised; 20261213T073203Z-omics-read-responses-omit-members-aws-always-returns.md is the inverse fault (members AWS does send that the emulator omits).

## Evidence
Cause 1: ListReadSetActivationJobs, fixture omics-get-and-list-read-set-and-activation-job-not-found step task#4. Status: expected 200, got 200 (status agrees; the divergence is body-only). Body: $.activationJobs — type_mismatch, expected None (member absent from the recorded AWS response), got [] (member present as an empty array). No error code and no error message are involved: both sides answer 200. Smithy citation: ListReadSetActivationJobsResponse members = {nextToken: NextToken (optional), activationJobs: ActivateReadSetJobList (list, optional)}; @paginated{inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: activationJobs}; http POST /sequencestore/{sequenceStoreId}/activationjobs, code 200.

Cause 2: ListReadSetImportJobs, fixture omics-get-and-list-read-set-import-job-not-found step task#3. Status: expected 200, got 200. Body: $.importJobs — type_mismatch, expected None (member absent), got []. Smithy citation: ListReadSetImportJobsResponse members = {nextToken: NextToken (optional), importJobs: ImportReadSetJobList (list, optional)}; @paginated items = importJobs; http POST /sequencestore/{sequenceStoreId}/importjobs, code 200.

## Steps to Reproduce
1. Replay fixture omics-get-and-list-read-set-and-activation-job-not-found against the emulator.
2. At step task#4 the fixture issues ListReadSetActivationJobs (POST /sequencestore/{sequenceStoreId}/activationjobs) against a sequence store that has no activation jobs matching the request.
3. Observe the 200 body: the emulator returns {"activationJobs": []}, while the recorded AWS response contains no activationJobs member at all.
4. Replay fixture omics-get-and-list-read-set-import-job-not-found; at step task#3 it issues ListReadSetImportJobs against a sequence store with no import jobs and the emulator returns {"importJobs": []} where the recorded AWS response has no importJobs member.
5. Expected in both cases: the 200 body omits the optional item-list member when the result set is empty.
