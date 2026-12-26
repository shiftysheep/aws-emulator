Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-remote-source-action-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-remote-source-action-bounds mgn-remote-source-action-job-unknown-connector-rejected mgn-remote-source-action-paging mgn-remote-source-action-lifecycle mgn-remote-source-action-reserved-parameter-and-job-filter mgn-inventory-export-to-own-bucket mgn-inventory-import-of-own-application-succeeds
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.arn
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.name
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.operatingSystem
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.remoteSourceActionID
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.ssmParameterName
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.timeoutSeconds
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|status
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.description
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.tags
Issue-Key: mgn|ListRemoteSourceActionJobs|2xx->4xx|$.items
Issue-Key: mgn|ListRemoteSourceActionJobs|2xx->4xx|status
Issue-Key: mgn|StartExport|2xx->4xx|$.exportTask
Issue-Key: mgn|StartExport|2xx->4xx|status
Issue-Key: mgn|StartImport|2xx->4xx|$.importTask
Issue-Key: mgn|StartImport|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: d1e4956fb903b21e31c4afc405d73ca9bf04196f

# mgn account gate refuses remote-source-action and inventory export/import operations

> _Note: this issue was identified against the code base at commit `d1e4956fb903b21e31c4afc405d73ca9bf04196f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRemoteSourceAction

## Description
This bundle carries SEVEN causes on the mgn remote-source-action and inventory surfaces. All seven share one mechanism: the handler consults the account-initialization flag as its first act and answers HTTP 400 `UninitializedAccountException` with the message "Account not initialized" before executing, and nothing on the replayed request path ever records the served account as onboarded, so the gate is unpassable. `UninitializedAccountException` is modelled (errorKind client, httpError 400) on each of these operations, but only for an account the service was never initialized in; the recordings use an initialized account and get the success responses below. Open issue 20261222T081535Z-mgn-reopens-mgn-account-initialization-gate-refuses-the-served--r2.md describes the same gate on a different operation set (CreateApplication, PutSourceServerAction, ListRemoteSourceActions, DescribeSourceServers, DescribeJobs, UpdateSourceServerReplicationType) and does not carry any of the clusters below; the replay reports all of them unowned.

Cause 1 of 7: CreateRemoteSourceAction at the upper timeout bound is refused.
AWS: Smithy: CreateRemoteSourceAction POST /CreateRemoteSourceAction, success code 201, output `remoteSourceActionID` (length 21, pattern ^rsa-[0-9a-zA-Z]{17}$), `arn`, `name`, `description`, `ssmParameterName` (pattern ^([A-Za-z0-9_\.-])+$, length 1..1011), `timeoutSeconds` (range min 60, max 5400), `operatingSystem` (pattern ^(linux|windows)$), `tags`; errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400). A request at the bound timeoutSeconds=5400 with operatingSystem "windows" is accepted and answered 201, echoing `name`, `ssmParameterName`, `timeoutSeconds` and `operatingSystem` and reporting a generated `remoteSourceActionID` and an `arn` of the form arn:aws:mgn:<region>:<accountId>:remote-source-action/<remoteSourceActionID> (the region and account id come from the serving endpoint and the caller, not from any recording).
Emulator: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, `message` "Account not initialized"; `remoteSourceActionID`, `arn`, `name`, `ssmParameterName`, `timeoutSeconds` and `operatingSystem` are all absent.
Why: the documented range bound cannot be confirmed accepted, and no remote source action can be created, so the whole feature is unusable.
Fix: CreateRemoteSourceAction's handler and the shared account gate it consults first.
Traces: mgn-remote-source-action-bounds#task#2; services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs and src/ops/create_remote_source_action.rs.

Cause 2 of 7: CreateRemoteSourceAction with a description is refused, blocking the unknown-connector job refusal and the paging setup.
AWS: Smithy as in cause 1 — success 201 with `description` (RemoteSourceActionDescription, length 0..600) echoed alongside the generated id and arn, `timeoutSeconds` 60 accepted at the range minimum, `operatingSystem` "linux".
Emulator: HTTP 400 UninitializedAccountException "Account not initialized".
Why: the flows that depend on an existing action — refusing a job for an unknown connector, and paging a list of actions — can never be set up.
Fix: CreateRemoteSourceAction's handler, behind the same gate.
Traces: mgn-remote-source-action-job-unknown-connector-rejected#task#3 (cluster also covers mgn-remote-source-action-paging#task#2).

Cause 3 of 7: CreateRemoteSourceAction with tags is refused in the lifecycle and reserved-parameter flows.
AWS: Smithy as in cause 1, plus `tags` (TagsMap, length 0..50, sensitive) echoed in the 201 body and `timeoutSeconds` 300 accepted.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized"; `remoteSourceActionID`, `arn`, `name`, `description`, `ssmParameterName`, `timeoutSeconds`, `operatingSystem` and `tags` all absent.
Why: the create/describe/update/delete lifecycle of a remote source action and the reserved-SSM-parameter validation behind it are unreachable.
Fix: CreateRemoteSourceAction's handler and serializer, behind the same gate.
Traces: mgn-remote-source-action-lifecycle#task#4 (cluster also covers mgn-remote-source-action-reserved-parameter-and-job-filter#task#3).

Cause 4 of 7: a second CreateRemoteSourceAction (the paging seed) is refused.
AWS: Smithy as in cause 1 — 201 with a distinct generated `remoteSourceActionID`/`arn`, the request's `name` and `ssmParameterName`, and `timeoutSeconds` 1800.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized".
Why: with fewer than two actions the pagination behavior of ListRemoteSourceActions (maxResults/nextToken) cannot be observed at all.
Fix: CreateRemoteSourceAction's handler, behind the same gate.
Traces: mgn-remote-source-action-paging#task#3.

Cause 5 of 7: ListRemoteSourceActionJobs raises instead of reporting an empty page.
AWS: Smithy: ListRemoteSourceActionJobs POST /ListRemoteSourceActionJobs, readonly, success code 200, paginated (inputToken/outputToken nextToken, pageSize maxResults, items `items`); errors UninitializedAccountException(400), ValidationException(400). A filter that matches no job is NOT an error: the operation answers HTTP 200 with `items` as an empty list and no `nextToken`.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized"; `items` is absent entirely.
Why: a read whose job is to report absence raises instead, so no client and no paginator can confirm that a filter matched no remote-source-action job.
Fix: ListRemoteSourceActionJobs' handler (its empty-page response) and the shared account gate.
Traces: mgn-remote-source-action-reserved-parameter-and-job-filter#task#5.

Cause 6 of 7: StartExport never starts an export task.
AWS: Smithy: StartExport POST /StartExport, success code 202, output `exportTask` (ExportTask); input requires `s3Bucket` (pattern ^[a-zA-Z0-9.\-_]{1,255}$) and `s3Key` (pattern ^[^\x00]{1,1020}\.csv$), optional `s3BucketOwner` and `tags`; errors ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400). A well-formed request against a bucket the caller owns is answered 202 with `exportTask` carrying a generated `exportID` and `arn`, the request's `s3Bucket`, `s3Key`, `s3BucketOwner` and `tags` echoed, plus `status` and `progressPercentage`.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized"; `exportTask` is absent.
Why: inventory export cannot be started, so neither the export task ledger nor its progress/status reporting is observable.
Fix: StartExport's handler and the shared account gate.
Traces: mgn-inventory-export-to-own-bucket#task#2.

Cause 7 of 7: StartImport never starts an import task.
AWS: Smithy: StartImport POST /StartImport, success code 202, output `importTask` (ImportTask); input requires `s3BucketSource`, with an idempotency-token `clientToken` and optional `tags`; errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400). A well-formed request is answered 202 with `importTask` carrying a generated `importID`/`arn`, `s3BucketSource` echoed (s3Bucket/s3Key/s3BucketOwner), `creationDateTime`, a null `endDateTime` while running, `status`, `progressPercentage`, a null `summary` and `tags`.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized"; `importTask` is absent.
Why: inventory import of an application cannot be started, so the import ledger, its summary and its error listing are all unreachable.
Fix: StartImport's handler and the shared account gate.
Traces: mgn-inventory-import-of-own-application-succeeds#task#4.

## Evidence
All seven causes share one observed response: HTTP 400 with body {"message": "Account not initialized", "__type": "com.amazon.mgn#UninitializedAccountException"} and header x-amzn-errortype: UninitializedAccountException.

Cause 1 — Expected: HTTP 201 with remoteSourceActionID (^rsa-[0-9a-zA-Z]{17}$), arn arn:aws:mgn:<region>:<accountId>:remote-source-action/<id>, name and ssmParameterName echoed, timeoutSeconds 5400, operatingSystem "windows". Actual: HTTP 400 UninitializedAccountException, all members missing. (mgn-remote-source-action-bounds#task#2)
Cause 2 — Expected: HTTP 201 with remoteSourceActionID, arn, name, description, ssmParameterName, timeoutSeconds 60, operatingSystem "linux". Actual: HTTP 400, all missing. (mgn-remote-source-action-job-unknown-connector-rejected#task#3, mgn-remote-source-action-paging#task#2)
Cause 3 — Expected: HTTP 201 with remoteSourceActionID, arn, name, description, ssmParameterName, timeoutSeconds 300, operatingSystem "linux", tags echoed. Actual: HTTP 400, all missing. (mgn-remote-source-action-lifecycle#task#4, mgn-remote-source-action-reserved-parameter-and-job-filter#task#3)
Cause 4 — Expected: HTTP 201 with remoteSourceActionID, arn, name, ssmParameterName, timeoutSeconds 1800. Actual: HTTP 400, all missing. (mgn-remote-source-action-paging#task#3)
Cause 5 — Expected: HTTP 200 with items == []. Actual: HTTP 400 UninitializedAccountException, items missing. (mgn-remote-source-action-reserved-parameter-and-job-filter#task#5)
Cause 6 — Expected: HTTP 202 with exportTask {exportID, arn, s3Bucket and s3Key and s3BucketOwner echoed from the request, status, progressPercentage, tags}. Actual: HTTP 400, exportTask missing. (mgn-inventory-export-to-own-bucket#task#2)
Cause 7 — Expected: HTTP 202 with importTask {importID, arn, s3BucketSource echoed, creationDateTime, endDateTime null, status, progressPercentage, summary null, tags}. Actual: HTTP 400, importTask missing. (mgn-inventory-import-of-own-application-succeeds#task#4)

Mechanism: the account-initialization flag in services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs is set only by InitializeService, and each handler under services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/ reads it before its own logic; the replayed fixtures use an already-initialized account and never call InitializeService.

## Steps to Reproduce
Against the emulator, without calling InitializeService first (the recorded account is already initialized):
1. mgn CreateRemoteSourceAction(name="<valid name>", ssmParameterName="ManagedByAWSApplicationMigrationService-<suffix>", timeoutSeconds=5400, operatingSystem="windows") -> HTTP 400 UninitializedAccountException "Account not initialized" instead of HTTP 201 with remoteSourceActionID/arn/timeoutSeconds. [cause 1; mgn-remote-source-action-bounds#task#2]
2. Same call with a description and timeoutSeconds=60, operatingSystem="linux" -> same 400 instead of 201. [cause 2; mgn-remote-source-action-job-unknown-connector-rejected#task#3]
3. Same call with tags and timeoutSeconds=300 -> same 400 instead of 201. [cause 3; mgn-remote-source-action-lifecycle#task#4]
4. A second CreateRemoteSourceAction with timeoutSeconds=1800 -> same 400 instead of 201. [cause 4; mgn-remote-source-action-paging#task#3]
5. mgn ListRemoteSourceActionJobs(filters matching nothing) -> same 400 instead of HTTP 200 with items == []. [cause 5; mgn-remote-source-action-reserved-parameter-and-job-filter#task#5]
6. mgn StartExport(s3Bucket="<owned bucket>", s3Key="inventory/plan.csv", s3BucketOwner="<caller account>", tags={...}) -> same 400 instead of HTTP 202 with exportTask. [cause 6; mgn-inventory-export-to-own-bucket#task#2]
7. mgn StartImport(s3BucketSource={s3Bucket:"<owned bucket>", s3Key:"inventory/apps.csv", s3BucketOwner:"<caller account>"}) -> same 400 instead of HTTP 202 with importTask. [cause 7; mgn-inventory-import-of-own-application-succeeds#task#4]
