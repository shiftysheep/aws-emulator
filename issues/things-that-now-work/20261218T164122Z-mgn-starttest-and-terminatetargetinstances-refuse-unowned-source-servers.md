Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn.start-test-unowned-servers-rejected mgn.terminate-target-instances-unowned-servers-rejected
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn.start-test-unowned-servers-rejected|run#7|AssertionError|assert top == (
Issue-Key: mgn.terminate-target-instances-unowned-servers-rejected|run#7|AssertionError|assert head == (
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: ca738c464b22092b321cd81a1dd16df0bb97a574

# mgn StartTest and TerminateTargetInstances refuse unowned source servers with 400 ValidationException instead of the modeled 409 ConflictException carrying per-server errors[] (2 causes)

> _Note: this issue was identified against the code base at commit `ca738c464b22092b321cd81a1dd16df0bb97a574`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTest

## Description
Two net-new root causes in the mgn (ApplicationMigrationService) crate, both on the batch-refusal path of the bulk source-server job operations. Each operation takes a required `sourceServerIDs` list; when the ids in that list name no source server the account holds, AWS refuses the WHOLE request with HTTP 409 ConflictException whose top-level `message` is the fixed per-operation batch sentence and whose `errors` list carries ONE ErrorDetails entry per offending id. The emulator instead answers HTTP 400 ValidationException whose top-level message is a single per-id not-found sentence, and carries no `errors` list at all (ValidationException has no `errors` member, so it structurally cannot). The two handlers are separate code paths and each must be closed on its own.

Shared AWS contract (Smithy com.amazonaws.mgn, services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): both operations bind POST /<OperationName> with success code 202, input {sourceServerIDs (required, list, @length 1..200), tags, accountID} and model exactly three errors - ConflictException (httpError 409), UninitializedAccountException (400), ValidationException (400). ConflictException is the structure {message, code, resourceId, resourceType, errors}, where `errors` -> ConflictExceptionErrors, a list of ErrorDetails {message, code, resourceId, resourceType}, documented as 'Conflict Exception specific errors.'. ValidationException is {message, code, reason, fieldList} - no `errors` member. Per-entry shape AWS uses for an unresolvable batch member (recorded behavior): code = 'ResourceNotFoundException'; resourceType = the fixed type word 'Source server'; resourceId = the offending id copied verbatim from the request's sourceServerIDs; message = the fixed template "Source server with Id: '" + that request id + "' was not found" (fixed text is everything but the id; the id is a value from the request). The ids quoted in the replay output ('s-6f24747c3a47ee663', 's-501e7fa7021914146') are one run's probe values filling that template and are not part of the requirement. The top-level `message` is fixed text per operation, with no variable part, and the refusal must be emitted for EVERY id in the batch - the response carries one entry per requested id, not just the first.

Cause 1 of 2: StartTest over source server ids the account does not hold answers 400 ValidationException with a single-id message instead of 409 ConflictException with the batch message and one errors[] entry per id.
AWS: Smithy StartTest - POST /StartTest, success 202, errors ConflictException(409)/UninitializedAccountException(400)/ValidationException(400). The refusal is HTTP 409, Error.Code 'ConflictException', Error.Message the fixed sentence "Could not launch any test instance - some or all of the specified source servers do not exist, or have the wrong lifecycle state, or other issue encountered." (entirely fixed text - no request or state values in it), and errors = one ErrorDetails per element of sourceServerIDs: {code 'ResourceNotFoundException', resourceType 'Source server', resourceId = that element, message "Source server with Id: '<that element>' was not found"}. No job is created, so the account's unfiltered DescribeJobs listing is unchanged.
Emulator: answers Error.Code 'ValidationException' with Error.Message "Source server with Id: 's-6f24747c3a47ee663' was not found" - i.e. a per-id not-found sentence promoted to the top level, under the wrong exception identity and (per Smithy) HTTP 400 rather than 409, and with no `errors` list at all. Only one of the two requested ids is named.
Why: a client launching a test over a batch of up to 200 servers relies on the 409 plus errors[] to learn WHICH ids were rejected and retry the remainder. Against the emulator it gets a flat 400 that reads as a malformed request, naming only one id, with no per-server detail - so it can neither report nor repair the stale ids and SDK error-type dispatch takes the ValidationException branch instead of the ConflictException branch.
Fix: the StartTest handler's source-server resolution and error path - resolve every element of sourceServerIDs against source-server state before starting a job, and when one or more do not resolve refuse with the modeled ConflictException (409), the fixed batch message, and one ErrorDetails entry per unresolved id.
Traces: mgn.start-test-unowned-servers-rejected.

Cause 2 of 2: TerminateTargetInstances over source server ids the account does not hold answers 400 ValidationException with a single-id message instead of 409 ConflictException with the batch message and one errors[] entry per id.
AWS: Smithy TerminateTargetInstances - POST /TerminateTargetInstances, success 202, same three modeled errors. The refusal is HTTP 409, Error.Code 'ConflictException', Error.Message the fixed sentence "Could not terminate any launched instance - some or all of the specified source servers do not exist, or have the wrong lifecycle state, or other issue encountered." (entirely fixed text), and errors = one ErrorDetails per requested id with the same per-entry shape as cause 1. No job is created.
Emulator: Error.Code 'ValidationException' with Error.Message "Source server with Id: 's-501e7fa7021914146' was not found", no `errors` list, and only one of the three requested ids named.
Why: cleanup tooling that terminates target instances for a list of servers cannot tell which server id was rejected, so it cannot complete the termination of the valid remainder and may leave target instances running; the 400/ValidationException identity also makes the refusal look like a client-side request defect rather than a state conflict.
Fix: the TerminateTargetInstances handler's source-server resolution and error path, as in cause 1.
Traces: mgn.terminate-target-instances-unowned-servers-rejected.

RELATED OPEN ISSUE (does not close these checks): 20261218T110645Z-mgn-bulk-source-server-job-operations-refuse-an.md reports the same 400-instead-of-409 family from the WIRE corpus for StartCutover/StartTest/TerminateTargetInstances, keyed on fixture mgn-source-server-bulk-job-error-paths steps task#1..3; it carries wire replay keys only and explicitly records that its recordings showed the top-level `message` as NOT diverging. The behavioral checks here additionally require the fixed per-operation BATCH message ("Could not launch any test instance - ..." / "Could not terminate any launched instance - ...") rather than a promoted per-id sentence, and require one errors[] entry for EVERY id in a multi-id batch (2 ids and 3 ids respectively, not 1). A fixer closing that issue should re-replay the two check ids listed here as well.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 35/51 passed, 9 mismatched, 7 errored. Service mgn: 31/42 (74%), 11 failed. Neither check below is marked ALREADY FILED or OWNED by the report.

[cause 1] ### mgn -> [mismatch] mgn.start-test-unowned-servers-rejected
Check body: StartTest(sourceServerIDs=[two sha256-derived 's-<17 hex>' ids the account does not hold], tags={'sim2real': <run tag>}).
Assertion that failed (check_mgn_start_test_unowned_servers_rejected.py line 61):
  AssertionError: StartTest over ids the account does not hold answered ('ValidationException', "Source server with Id: 's-6f24747c3a47ee663' was not found")
Expected (AWS): (Error.Code, Error.Message) == ('ConflictException', 'Could not launch any test instance - some or all of the specified source servers do not exist, or have the wrong lifecycle state, or other issue encountered.'); ResponseMetadata.HTTPStatusCode == 409; response['errors'] sorted == [(sid, 'ResourceNotFoundException', 'Source server', "Source server with Id: '<sid>' was not found") for each of the two requested sids]; DescribeJobs (unfiltered, all pages) gains no job.
Actual (emulator): Error.Code 'ValidationException', Error.Message "Source server with Id: '<one of the requested ids>' was not found" (status 400 per the modeled httpError for ValidationException), no `errors` member, only one id named. The run stopped at the code/message assertion, so the 409 status, errors[] and job-listing assertions were never reached.

[cause 2] ### mgn -> [mismatch] mgn.terminate-target-instances-unowned-servers-rejected
Check body: TerminateTargetInstances(sourceServerIDs=[three sha256-derived 's-<17 hex>' ids the account does not hold], tags={'sim2real': <run tag>}).
Assertion that failed (check_mgn_terminate_target_instances_unowned_servers_rejected.py line 59):
  AssertionError: TerminateTargetInstances answered ('ValidationException', "Source server with Id: 's-501e7fa7021914146' was not found")
Expected (AWS): (Error.Code, Error.Message) == ('ConflictException', 'Could not terminate any launched instance - some or all of the specified source servers do not exist, or have the wrong lifecycle state, or other issue encountered.'); HTTP 409; response['errors'] keyed by resourceId == {sid: ('ResourceNotFoundException', "Source server with Id: '<sid>' was not found") for each of the three requested sids}; DescribeJobs gains no job.
Actual (emulator): Error.Code 'ValidationException', Error.Message "Source server with Id: '<one of the requested ids>' was not found", no `errors` member, 400 rather than 409.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json):
  StartTest: POST /StartTest, success code 202; input sourceServerIDs (required list @length 1..200), tags (TagsMap, sensitive), accountID; errors ConflictException(409), UninitializedAccountException(400), ValidationException(400).
  TerminateTargetInstances: POST /TerminateTargetInstances, success code 202, same input members and the same three errors.
  ConflictException: client error, httpError 409, members {message, code, resourceId, resourceType, errors -> ConflictExceptionErrors}.
  ErrorDetails: structure {message, code, resourceId, resourceType}.
  ValidationException: client error, httpError 400, members {message, code, reason, fieldList} - no `errors` member, so the required per-server detail cannot be carried on the emulator's current refusal at all.
The per-entry field values and the two fixed top-level sentences are recorded behavior (the model documents the shapes, not the strings).

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite), or just the two mgn checks below.
3. Cause 1 - mgn.start-test-unowned-servers-rejected: call StartTest with sourceServerIDs = two ids of the form 's-<17 hex chars>' that name no source server in state, plus tags={'sim2real': <unique tag>}. Emulator raises ClientError ('ValidationException', "Source server with Id: '<first id>' was not found") at HTTP 400 with no `errors` member. AWS refuses with HTTP 409, ('ConflictException', 'Could not launch any test instance - some or all of the specified source servers do not exist, or have the wrong lifecycle state, or other issue encountered.') and errors = one entry per requested id {code 'ResourceNotFoundException', resourceType 'Source server', resourceId <that id>, message "Source server with Id: '<that id>' was not found"}; the unfiltered DescribeJobs listing must gain no job.
4. Cause 2 - mgn.terminate-target-instances-unowned-servers-rejected: call TerminateTargetInstances with sourceServerIDs = three such unknown ids plus tags. Emulator raises ('ValidationException', "Source server with Id: '<first id>' was not found"); AWS refuses with HTTP 409, ('ConflictException', 'Could not terminate any launched instance - some or all of the specified source servers do not exist, or have the wrong lifecycle state, or other issue encountered.') and one errors[] entry per requested id, with no job added to the listing.
5. Re-replay BOTH check ids after the fix; both must pass before closing this issue.
