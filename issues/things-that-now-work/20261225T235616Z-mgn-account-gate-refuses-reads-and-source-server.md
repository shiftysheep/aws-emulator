Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-delete-job-never-started-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-delete-job-never-started-rejected mgn-describe-job-log-items-never-started-job-rejected mgn-describe-jobs-filters mgn-disconnect-from-service-absent-source-server-rejected mgn-finalize-cutover-absent-source-server-rejected mgn-retry-data-replication-absent-source-server-rejected mgn-source-servers-of-new-application-none mgn-source-server-bulk-job-error-paths mgn-source-server-config-error-paths
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|DescribeJobs|2xx->4xx|$.items
Issue-Key: mgn|DescribeJobs|2xx->4xx|status
Issue-Key: mgn|DescribeSourceServers|2xx->4xx|$.items
Issue-Key: mgn|DescribeSourceServers|2xx->4xx|status
Issue-Key: mgn|StartCutover|4xx->4xx|$.__type
Issue-Key: mgn|StartCutover|4xx->4xx|$.errors
Issue-Key: mgn|StartCutover|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|StartCutover|4xx->4xx|status
Issue-Key: mgn|StartTest|4xx->4xx|$.__type
Issue-Key: mgn|StartTest|4xx->4xx|$.errors
Issue-Key: mgn|StartTest|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|StartTest|4xx->4xx|status
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|$.__type
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|$.errors
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|status
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$.__type
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$.message
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|status
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.__type
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.message
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.resourceId
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.resourceType
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|status
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.__type
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.message
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.resourceId
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.resourceType
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: d1e4956fb903b21e31c4afc405d73ca9bf04196f

# mgn account gate refuses reads and source-server job and config error paths

> _Note: this issue was identified against the code base at commit `d1e4956fb903b21e31c4afc405d73ca9bf04196f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJobs

## Description
This bundle carries EIGHT causes on the mgn read and source-server error-path surfaces. All eight share one mechanism: the handler evaluates the account-initialization flag before any of its own logic and answers HTTP 400 `UninitializedAccountException` with the message "Account not initialized"; nothing on the replayed request path marks the served account as onboarded, so the gate is unpassable and the operation's real answer — an empty page, a 404 or a 409 — is never produced. `UninitializedAccountException` is modelled (errorKind client, httpError 400) on all eight operations, but only for an account Application Migration Service was never initialized in; the recordings use an initialized account. Open issue 20261222T081535Z-mgn-reopens-mgn-account-initialization-gate-refuses-the-served--r2.md reports the same gate from BEHAVIORAL checks on DescribeJobs, DescribeSourceServers and UpdateSourceServerReplicationType; it carries no wire fixture/step bindings for the clusters below and the replay reports every one of them unowned, so they are filed here with their replay keys.

Cause 1 of 8: DescribeJobs raises instead of reporting an empty job page.
AWS: Smithy: DescribeJobs POST /DescribeJobs, readonly, success code 200, paginated (inputToken/outputToken nextToken, pageSize maxResults, items `items`); errors UninitializedAccountException(400), ValidationException(400). A filter matching no job is not an error — the answer is HTTP 200 with `items` as an empty list and no `nextToken`.
Emulator: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, `message` "Account not initialized"; `items` is absent.
Why: the job-ledger read used to prove that a never-started or refused job left nothing behind raises, so a client cannot distinguish "no such job" from "service not set up" and paginators abort.
Fix: DescribeJobs' handler (its empty-page response) and the shared account gate in the service's state.
Traces: mgn-delete-job-never-started-rejected#task#1 (cluster also covers mgn-describe-job-log-items-never-started-job-rejected#task#1, mgn-describe-jobs-filters#task#1, #task#2); services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs and src/ops/describe_jobs.rs.

Cause 2 of 8: DescribeSourceServers raises instead of reporting an empty source-server page.
AWS: Smithy: DescribeSourceServers POST /DescribeSourceServers, readonly, success code 200, paginated (items/nextToken); errors UninitializedAccountException(400), ValidationException(400). A `sourceServerIDs` filter naming ids the account does not hold is not an error — HTTP 200 with `items` empty and no `nextToken`.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized"; `items` absent.
Why: a read that must report absence raises, so no client can confirm a source server is absent or that a new application holds none.
Fix: DescribeSourceServers' handler and the shared account gate.
Traces: mgn-disconnect-from-service-absent-source-server-rejected#task#1 (cluster also covers mgn-finalize-cutover-absent-source-server-rejected#task#1, mgn-retry-data-replication-absent-source-server-rejected#task#1, mgn-source-servers-of-new-application-none#task#3).

Cause 3 of 8: StartCutover's per-server 409 with its `errors` list is masked.
AWS: Smithy: StartCutover POST /StartCutover, success code 202, input requires `sourceServerIDs` (1..200); errors ConflictException(409), UninitializedAccountException(400), ValidationException(400). When the request names a `sourceServerID` the account does not hold, the answer is HTTP 409 with `__type` com.amazon.mgn#ConflictException, header x-amzn-errortype "ConflictException", and an `errors` list with one entry per offending id: `message` built from the fixed template "Source server with Id: '<sourceServerID>' was not found" with <sourceServerID> taken from the request, `code` "ResourceNotFoundException", `resourceId` set to that same request id, and `resourceType` the fixed text "Source server".
Emulator: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, x-amzn-errortype "UninitializedAccountException", `message` "Account not initialized"; the `errors` list is absent.
Why: a client cannot tell which of the submitted servers was rejected or why — the per-id breakdown, the ResourceNotFoundException code inside it and the 409 status are all unobservable.
Fix: StartCutover's handler (per-id ownership check) and its ConflictException serializer, which must emit the `errors` list, behind the shared gate.
Traces: mgn-source-server-bulk-job-error-paths#task#1.

Cause 4 of 8: StartTest's per-server 409 with its `errors` list is masked.
AWS: Smithy: StartTest POST /StartTest, success code 202, input requires `sourceServerIDs` (1..200); errors ConflictException(409), UninitializedAccountException(400), ValidationException(400). Same refusal shape as cause 3: HTTP 409 ConflictException, x-amzn-errortype "ConflictException", `errors` entries of {message: "Source server with Id: '<sourceServerID>' was not found", code: "ResourceNotFoundException", resourceId: <that id>, resourceType: "Source server"}.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized", x-amzn-errortype "UninitializedAccountException", no `errors`.
Why: the test-launch refusal for unowned servers is indistinguishable from a service-level refusal, so a client cannot retry with the right subset.
Fix: StartTest's handler and its ConflictException serializer, behind the shared gate.
Traces: mgn-source-server-bulk-job-error-paths#task#2.

Cause 5 of 8: TerminateTargetInstances' per-server 409 with its `errors` list is masked.
AWS: Smithy: TerminateTargetInstances POST /TerminateTargetInstances, success code 202, input requires `sourceServerIDs` (1..200); errors ConflictException(409), UninitializedAccountException(400), ValidationException(400). Same refusal shape as cause 3.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized", x-amzn-errortype "UninitializedAccountException", no `errors`.
Why: termination of target instances for unowned servers reports a service-level refusal instead of naming the offending ids, so cleanup tooling cannot act on it.
Fix: TerminateTargetInstances' handler and its ConflictException serializer, behind the shared gate.
Traces: mgn-source-server-bulk-job-error-paths#task#3.

Cause 6 of 8: UpdateSourceServerReplicationType's 409 replication-type conflict is masked.
AWS: Smithy: UpdateSourceServerReplicationType POST /UpdateSourceServerReplicationType, success code 200; errors ConflictException(409), ResourceNotFoundException(404), UninitializedAccountException(400), ValidationException(400). When the requested `replicationType` is not valid for this API, the type refusal wins over any not-found: HTTP 409 with `__type` com.amazon.mgn#ConflictException, x-amzn-errortype "ConflictException" and the wholly fixed message "API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details" (no variable part).
Emulator: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, x-amzn-errortype "UninitializedAccountException", `message` "Account not initialized".
Why: a client sees a service-level refusal where AWS reports a per-request conflict, and the precedence of the type conflict over the not-found branch is unobservable.
Fix: UpdateSourceServerReplicationType's handler (the replication-type validity check and its precedence) behind the shared gate.
Traces: mgn-source-server-config-error-paths#task#7.

Cause 7 of 8: ListSourceServerActions' modelled 404 is masked.
AWS: Smithy: ListSourceServerActions POST /ListSourceServerActions, readonly, success code 200, paginated, input requires `sourceServerID` (length 19, pattern ^s-[0-9a-zA-Z]{17}$); errors ResourceNotFoundException(404), UninitializedAccountException(400). For a well-formed `sourceServerID` the account does not hold, the answer is HTTP 404 with `__type` com.amazon.mgn#ResourceNotFoundException, header x-amzn-errortype "ResourceNotFoundException", `message` from the fixed template "Source server with Id: '<sourceServerID>' was not found" with <sourceServerID> taken from the request, `resourceId` set to that id and `resourceType` the fixed text "Source server".
Emulator: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, x-amzn-errortype "UninitializedAccountException", `message` "Account not initialized"; `resourceId` and `resourceType` absent.
Why: a client cannot distinguish "this source server id is not yours" from "the service is not set up"; the 404 status and the resourceId/resourceType fields that identify the missing resource are unobservable.
Fix: ListSourceServerActions' handler (its ownership lookup and ResourceNotFoundException serializer) behind the shared gate.
Traces: mgn-source-server-config-error-paths#task#17.

Cause 8 of 8: RemoveSourceServerAction's modelled 404 is masked.
AWS: Smithy: RemoveSourceServerAction POST /RemoveSourceServerAction, success code 204 with an empty output, input requires `sourceServerID` (pattern ^s-[0-9a-zA-Z]{17}$) and `actionID`; errors ResourceNotFoundException(404), UninitializedAccountException(400), ValidationException(400). For a `sourceServerID` the account does not hold, the answer is HTTP 404 ResourceNotFoundException with the same message template as cause 7 — "Source server with Id: '<sourceServerID>' was not found" — plus `resourceId` = that request id and `resourceType` = "Source server", and x-amzn-errortype "ResourceNotFoundException".
Emulator: HTTP 400 UninitializedAccountException "Account not initialized", x-amzn-errortype "UninitializedAccountException", no `resourceId`/`resourceType`.
Why: removal of an action on an unowned server reports a service-level refusal, so a client cannot treat the id as absent and move on.
Fix: RemoveSourceServerAction's handler and its ResourceNotFoundException serializer, behind the shared gate.
Traces: mgn-source-server-config-error-paths#task#18.

## Evidence
All eight causes share one observed response: HTTP 400 with body {"message": "Account not initialized", "__type": "com.amazon.mgn#UninitializedAccountException"} and header x-amzn-errortype: UninitializedAccountException.

Cause 1 — Expected: HTTP 200 with items == []. Actual: HTTP 400, items missing. (mgn-delete-job-never-started-rejected#task#1 and 3 further steps)
Cause 2 — Expected: HTTP 200 with items == []. Actual: HTTP 400, items missing. (mgn-disconnect-from-service-absent-source-server-rejected#task#1 and 3 further steps)
Cause 3 — Expected: HTTP 409, __type com.amazon.mgn#ConflictException, x-amzn-errortype "ConflictException", errors == [{message: "Source server with Id: '<sourceServerID>' was not found", code: "ResourceNotFoundException", resourceId: <sourceServerID>, resourceType: "Source server"}]. Actual: HTTP 400, __type com.amazon.mgn#UninitializedAccountException, x-amzn-errortype "UninitializedAccountException", errors missing. (mgn-source-server-bulk-job-error-paths#task#1)
Cause 4 — Same expected/actual as cause 3 for StartTest. (mgn-source-server-bulk-job-error-paths#task#2)
Cause 5 — Same expected/actual as cause 3 for TerminateTargetInstances. (mgn-source-server-bulk-job-error-paths#task#3)
Cause 6 — Expected: HTTP 409, __type com.amazon.mgn#ConflictException, x-amzn-errortype "ConflictException", message "API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details". Actual: HTTP 400, __type com.amazon.mgn#UninitializedAccountException, x-amzn-errortype "UninitializedAccountException", message "Account not initialized". (mgn-source-server-config-error-paths#task#7)
Cause 7 — Expected: HTTP 404, __type com.amazon.mgn#ResourceNotFoundException, x-amzn-errortype "ResourceNotFoundException", message "Source server with Id: '<sourceServerID>' was not found", resourceId = <sourceServerID>, resourceType = "Source server". Actual: HTTP 400, __type com.amazon.mgn#UninitializedAccountException, x-amzn-errortype "UninitializedAccountException", message "Account not initialized", resourceId/resourceType missing. (mgn-source-server-config-error-paths#task#17)
Cause 8 — Same expected/actual as cause 7 for RemoveSourceServerAction. (mgn-source-server-config-error-paths#task#18)

Mechanism: the account-initialization flag in services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs is set only by InitializeService, and every handler under services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/ reads it as its first act; the replayed fixtures use an already-initialized account and never call InitializeService, so the gate can never be satisfied.

## Steps to Reproduce
Against the emulator, without calling InitializeService first (the recorded account is already initialized):
1. mgn DescribeJobs() -> HTTP 400 UninitializedAccountException "Account not initialized" instead of HTTP 200 with items == []. [cause 1; mgn-delete-job-never-started-rejected#task#1]
2. mgn DescribeSourceServers(filters={"sourceServerIDs":["s-<17 alnum>" not held]}) -> same 400 instead of HTTP 200 with items == []. [cause 2; mgn-disconnect-from-service-absent-source-server-rejected#task#1]
3. mgn StartCutover(sourceServerIDs=["s-<17 alnum>" not held]) -> same 400 instead of HTTP 409 ConflictException whose errors list names the id with code ResourceNotFoundException, resourceId and resourceType "Source server". [cause 3; mgn-source-server-bulk-job-error-paths#task#1]
4. mgn StartTest(sourceServerIDs=[same unowned id]) -> same 400 instead of the same 409 errors list. [cause 4; mgn-source-server-bulk-job-error-paths#task#2]
5. mgn TerminateTargetInstances(sourceServerIDs=[same unowned id]) -> same 400 instead of the same 409 errors list. [cause 5; mgn-source-server-bulk-job-error-paths#task#3]
6. mgn UpdateSourceServerReplicationType(sourceServerID="s-<17 alnum>", replicationType=<a type not valid for this API>) -> same 400 instead of HTTP 409 ConflictException "API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details". [cause 6; mgn-source-server-config-error-paths#task#7]
7. mgn ListSourceServerActions(sourceServerID="s-<17 alnum>" not held) -> same 400 instead of HTTP 404 ResourceNotFoundException "Source server with Id: '<id>' was not found" with resourceId/resourceType. [cause 7; mgn-source-server-config-error-paths#task#17]
8. mgn RemoveSourceServerAction(sourceServerID="s-<17 alnum>" not held, actionID="<any>") -> same 400 instead of the same 404. [cause 8; mgn-source-server-config-error-paths#task#18]
