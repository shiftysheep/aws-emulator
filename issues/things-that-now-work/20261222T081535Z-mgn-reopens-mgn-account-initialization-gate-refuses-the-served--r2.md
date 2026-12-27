Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn.archived-application-refuses-update-until-unarchived-rejected mgn.put-source-server-action-unowned-server-rejected mgn.remote-source-action-unreserved-parameter-name-rejected mgn.remove-source-server-action-unowned-server-rejected mgn.start-test-unowned-servers-rejected mgn.terminate-target-instances-unowned-servers-rejected mgn.update-source-server-replication-type-unowned-server-rejected
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateApplication|UninitializedAccountException
Issue-Key: mgn.put-source-server-action-unowned-server-rejected|run#12|AssertionError|assert (err["Code"], err.get("Message")) == ("ResourceNotFoundException", expected), (
Issue-Key: mgn|ListRemoteSourceActions|UninitializedAccountException
Issue-Key: mgn|DescribeSourceServers|UninitializedAccountException
Issue-Key: mgn|DescribeJobs|UninitializedAccountException
Issue-Key: mgn.update-source-server-replication-type-unowned-server-rejected|run#6|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: ac562901c88b6cfc446184d130a1afd44814b75d

# REOPENS: mgn account-initialization gate refuses the served account again — CreateApplication, PutSourceServerAction, DescribeSourceServers, DescribeJobs, ListRemoteSourceActions and UpdateSourceServerReplicationType all answer 400 UninitializedAccountException (6 causes)

> _Note: this issue was identified against the code base at commit `ac562901c88b6cfc446184d130a1afd44814b75d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
REOPENS 20261215T050221Z-mgn-reopens-mgn-account-initialization-gate-refuses-the-served.md: its fix left the call refused. (It also reopens 20261215T065424Z-mgn-reopens-mgn-account-initialization-gate-still-refuses-the.md for UpdateSourceServerReplicationType.) This is not a new defect: the same account gate that issue claimed to fix again refuses the account the emulator serves, now on six further operations.

Common mechanism (all six causes): every mgn handler evaluates `if !store.is_initialized(&account)` as its first act and returns `UninitializedAccountException` when the account is not in `state.initialized_accounts`. Nothing on the request path these checks exercise ever records the served account as onboarded, so the gate is unpassable and every operation below answers HTTP 400 `UninitializedAccountException` with the message "Account not initialized" before any of its own logic runs. Smithy models `UninitializedAccountException` (errorKind client, httpError 400) on all six operations, but it is the answer ONLY for an account Application Migration Service has never been initialized in; in the recorded behavior the account in use IS initialized (the checks are tagged `requires:mgn-initialized` and never call InitializeService), so none of these calls refuses that way. Open issues 20261219T192130Z-mgn-account-initialization-gate-refuses-every-create-the.md, 20261219T192130Z-mgn-answers-uninitializedaccountexception-where-the-recorded-service-answers.md and 20261219T205745Z-mgn-s3-mgn-every-application-migration-service-operation-is-refused.md describe the same gate on OTHER operations (CreateWave, StartImport, StartExport); none of them carries the six operations below.

Cause 1 of 6 — CreateApplication is refused, so the archived-application lifecycle is unreachable. Checks: mgn.archived-application-refuses-update-until-unarchived-rejected.
AWS: Smithy: CreateApplication POST /CreateApplication, success code 201, output `applicationID` (ApplicationID, len 21, pattern ^app-[0-9a-zA-Z]{17}$); errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400). On an initialized account the create succeeds with 201, and the flow it opens asserts, further on, UpdateApplication on an archived application → 409 ConflictException with the fixed text "Cannot perform actions on an archived application" (no variable part), and a second ArchiveApplication → 404 ResourceNotFoundException whose message is the fixed template "Application with Id: '<applicationID>' was not found" with `<applicationID>` taken from the request.
Emulator: 400 UninitializedAccountException / "Account not initialized" at the very first call (botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the CreateApplication operation: Account not initialized).
Why: a client cannot create an application at all, so nothing in the archive/unarchive lifecycle (conflict on update, not-found on re-archive, state preserved across a refused update) can be exercised.
Fix: the service's state (the account-initialization flag in crate::state) and the gate CreateApplication's handler consults.

Cause 2 of 6 — PutSourceServerAction masks the modeled 404 for a source server the account does not hold. Checks: mgn.put-source-server-action-unowned-server-rejected.
AWS: Smithy: PutSourceServerAction errors ConflictException(409), ResourceNotFoundException(404), UninitializedAccountException(400), ValidationException(400). For a well-formed request naming a `sourceServerID` the account does not hold, the answer is HTTP 404 ResourceNotFoundException; the message is the fixed template "Source server with Id: '<sourceServerID>' was not found" (fixed text; `<sourceServerID>` is the request's value), and the error payload carries resourceId = that id and resourceType = "Source server" (fixed text). ListSourceServerActions for that same id is refused identically.
Emulator: {'Code': 'UninitializedAccountException', 'Message': 'Account not initialized'} at HTTP 400 instead.
Why: a client cannot distinguish "this server id is not yours" from "the service is not set up"; the 404 branch, its resourceId/resourceType fields and the 404 status are all unobservable.
Fix: PutSourceServerAction's / ListSourceServerActions' handlers and the shared account gate they consult.

Cause 3 of 6 — ListRemoteSourceActions is refused, hiding the remote-source-action validation surface. Checks: mgn.remote-source-action-unreserved-parameter-name-rejected.
AWS: Smithy: ListRemoteSourceActions POST /ListRemoteSourceActions, success 200, output `items`/`nextToken`; errors UninitializedAccountException(400), ValidationException(400). On an initialized account it answers 200 with `items` (an empty list when nothing matches the filter). The flow it opens then asserts CreateRemoteSourceAction with an SSM parameter name outside the reserved prefix → 400 ValidationException, message template "Invalid SSM parameter name '<ssmParameterName>'. The SSM parameter of a remote source action must have a name that starts with '<reserved-prefix>'" (fixed text around the request's parameter name and the service's reserved prefix), `reason` = "FIELD_VALIDATION_FAILED" and `fieldList` = [{name: "ssmParameterName", message: "must start with '<reserved-prefix>'"}].
Emulator: 400 UninitializedAccountException / "Account not initialized" when calling ListRemoteSourceActions.
Why: the whole remote-source-action read path is dead, and the validation refusal and its fieldList cannot be reached.
Fix: ListRemoteSourceActions' handler and the shared account gate.

Cause 4 of 6 — DescribeSourceServers is refused instead of answering an empty page. Checks: mgn.remove-source-server-action-unowned-server-rejected.
AWS: Smithy: DescribeSourceServers POST /DescribeSourceServers, readonly, success 200, paginated (items/nextToken); errors UninitializedAccountException(400), ValidationException(400). A filter on `sourceServerIDs` the account does not hold is NOT an error: the operation answers 200 with an empty `items` list and no `nextToken`.
Emulator: 400 UninitializedAccountException / "Account not initialized" (… when calling the DescribeSourceServers operation: Account not initialized).
Why: a read that must report absence instead raises, so no client (and no paginator) can confirm that a server id is absent.
Fix: DescribeSourceServers' handler and the shared account gate.

Cause 5 of 6 — DescribeJobs is refused instead of answering an empty page, blocking the StartTest and TerminateTargetInstances refusal flows. Checks: mgn.start-test-unowned-servers-rejected, mgn.terminate-target-instances-unowned-servers-rejected.
AWS: Smithy: DescribeJobs POST /DescribeJobs, readonly, success 200, paginated (items/nextToken); errors UninitializedAccountException(400), ValidationException(400). On an initialized account it answers 200 with `items` (empty when no job matches), so a client can assert that a refused StartTest/TerminateTargetInstances recorded no job.
Emulator: 400 UninitializedAccountException / "Account not initialized" (… when calling the DescribeJobs operation).
Why: the job-ledger read used to prove that a refused bulk operation left no job behind cannot be performed, so those negative flows are unverifiable (the refusal wording itself is tracked separately by open issue 20261218T164122Z-mgn-starttest-and-terminatetargetinstances-refuse-unowned-source-servers.md).
Fix: DescribeJobs' handler and the shared account gate.

Cause 6 of 6 — UpdateSourceServerReplicationType masks both its 404 and its 409. Checks: mgn.update-source-server-replication-type-unowned-server-rejected.
AWS: Smithy: UpdateSourceServerReplicationType errors ConflictException(409), ResourceNotFoundException(404), UninitializedAccountException(400), ValidationException(400). For a `sourceServerID` the account does not hold with replicationType SNAPSHOT_SHIPPING, the answer is HTTP 404 ResourceNotFoundException, message template "Source server with Id: '<sourceServerID>' was not found" (fixed text; id from the request). With replicationType AGENT_BASED the type refusal wins over the not-found: HTTP 409 ConflictException with the fixed text "API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details" (no variable part).
Emulator: ('UninitializedAccountException', 'Account not initialized') at HTTP 400 for both.
Why: neither the 404 branch nor the precedence of the 409 conflict over it is observable; a client sees a service-level refusal where AWS reports a per-resource one.
Fix: UpdateSourceServerReplicationType's handler and the shared account gate.

## Evidence
Shared evidence: services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs:564 `pub fn is_initialized(&self, account_id: &str) -> bool { self.initialized_accounts.contains(account_id) }`, fed only by InitializeService (services/.../src/ops/initialize_service.rs:215 `state.lock().initialize_account(&account)`), and read as the first act of each gated handler — e.g. services/.../src/ops/create_application.rs:191-203 returns `UninitializedAccountErrorModeled::UninitializedAccountException(crate::state::uninitialized_account())` whenever the flag is unset. The replayed checks never call InitializeService (they are tagged `requires:mgn-initialized`), so on the emulator the flag is never set and the gate is unpassable.

Cause 1 — Expected: CreateApplication → 201 with applicationID matching ^app-[0-9a-zA-Z]{17}$. Actual: botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the CreateApplication operation: Account not initialized.
Cause 2 — Expected: ('ResourceNotFoundException', "Source server with Id: '<sourceServerID>' was not found") at HTTP 404, with resourceId=<sourceServerID>, resourceType='Source server'. Actual: AssertionError: PutSourceServerAction on an id the account does not hold gave {'Message': 'Account not initialized', 'Code': 'UninitializedAccountException'}.
Cause 3 — Expected: ListRemoteSourceActions → 200 with items. Actual: botocore.errorfactory.UninitializedAccountException: ... when calling the ListRemoteSourceActions operation: Account not initialized.
Cause 4 — Expected: DescribeSourceServers(filters={sourceServerIDs:[<unowned id>]}) → 200 with items == []. Actual: botocore.errorfactory.UninitializedAccountException: ... when calling the DescribeSourceServers operation: Account not initialized.
Cause 5 — Expected: DescribeJobs → 200 with items. Actual (both checks): botocore.errorfactory.UninitializedAccountException: ... when calling the DescribeJobs operation: Account not initialized.
Cause 6 — Expected: ('ResourceNotFoundException', "Source server with Id: '<sourceServerID>' was not found") at HTTP 404 for SNAPSHOT_SHIPPING, then ('ConflictException', 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details') at HTTP 409 for AGENT_BASED. Actual: AssertionError: UpdateSourceServerReplicationType to SNAPSHOT_SHIPPING answered ('UninitializedAccountException', 'Account not initialized').

## Steps to Reproduce
Against the emulator, with no prior InitializeService call (matching the recorded, already-initialized account):
1. mgn CreateApplication(name="any-name") → 400 UninitializedAccountException "Account not initialized" (expected 201 with an applicationID). [cause 1]
2. mgn PutSourceServerAction(sourceServerID="s-<17 alnum>" not held by the account, actionName/documentIdentifier/order/actionID set) → same 400 (expected 404 ResourceNotFoundException "Source server with Id: '<id>' was not found" with resourceId/resourceType). Same for ListSourceServerActions(sourceServerID=<that id>). [cause 2]
3. mgn ListRemoteSourceActions() → same 400 (expected 200 with items). [cause 3]
4. mgn DescribeSourceServers(filters={"sourceServerIDs":["s-<17 alnum>"]}) → same 400 (expected 200, items == []). [cause 4]
5. mgn DescribeJobs() → same 400 (expected 200 with items). [cause 5]
6. mgn UpdateSourceServerReplicationType(sourceServerID="s-<17 alnum>" not held, replicationType="SNAPSHOT_SHIPPING") → same 400 (expected 404 ResourceNotFoundException); repeat with replicationType="AGENT_BASED" → same 400 (expected 409 ConflictException "API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details"). [cause 6]
