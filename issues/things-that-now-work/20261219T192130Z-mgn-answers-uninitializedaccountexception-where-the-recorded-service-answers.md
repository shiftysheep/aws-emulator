Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-archive-and-delete
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-archive-and-delete mgn-application-unarchive-returns-to-active-listing mgn-wave-archive-and-delete mgn-inventory-export-import-request-validation-rejected mgn-launch-configuration-defaults-get-unknown-source-server-rejected mgn-launch-configuration-defaults-update-unknown-source-server-rejected mgn-remote-source-action-invocation-results-unknown-source-server-rejected mgn-remote-source-action-invocations-unknown-job-rejected mgn-source-server-config-error-paths
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.__type
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.message
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.resourceId
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.resourceType
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ArchiveApplication|4xx->4xx|status
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$.__type
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$.message
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$.resourceId
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$.resourceType
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|UnarchiveApplication|4xx->4xx|status
Issue-Key: mgn|ArchiveWave|4xx->4xx|$.__type
Issue-Key: mgn|ArchiveWave|4xx->4xx|$.message
Issue-Key: mgn|ArchiveWave|4xx->4xx|$.resourceId
Issue-Key: mgn|ArchiveWave|4xx->4xx|$.resourceType
Issue-Key: mgn|ArchiveWave|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ArchiveWave|4xx->4xx|status
Issue-Key: mgn|ListExportErrors|4xx->4xx|$.__type
Issue-Key: mgn|ListExportErrors|4xx->4xx|$.message
Issue-Key: mgn|ListExportErrors|4xx->4xx|$.resourceId
Issue-Key: mgn|ListExportErrors|4xx->4xx|$.resourceType
Issue-Key: mgn|ListExportErrors|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListExportErrors|4xx->4xx|status
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.__type
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.message
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.resourceId
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.resourceType
Issue-Key: mgn|ListImportErrors|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListImportErrors|4xx->4xx|status
Issue-Key: mgn|GetLaunchConfigurationDefaults|4xx->4xx|$.__type
Issue-Key: mgn|GetLaunchConfigurationDefaults|4xx->4xx|$.message
Issue-Key: mgn|GetLaunchConfigurationDefaults|4xx->4xx|$.resourceId
Issue-Key: mgn|GetLaunchConfigurationDefaults|4xx->4xx|$.resourceType
Issue-Key: mgn|GetLaunchConfigurationDefaults|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|GetLaunchConfigurationDefaults|4xx->4xx|status
Issue-Key: mgn|UpdateLaunchConfigurationDefaults|4xx->4xx|$.__type
Issue-Key: mgn|UpdateLaunchConfigurationDefaults|4xx->4xx|$.message
Issue-Key: mgn|UpdateLaunchConfigurationDefaults|4xx->4xx|$.resourceId
Issue-Key: mgn|UpdateLaunchConfigurationDefaults|4xx->4xx|$.resourceType
Issue-Key: mgn|UpdateLaunchConfigurationDefaults|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|UpdateLaunchConfigurationDefaults|4xx->4xx|status
Issue-Key: mgn|ListRemoteSourceActionInvocationResults|4xx->4xx|$.__type
Issue-Key: mgn|ListRemoteSourceActionInvocationResults|4xx->4xx|$.message
Issue-Key: mgn|ListRemoteSourceActionInvocationResults|4xx->4xx|$.resourceId
Issue-Key: mgn|ListRemoteSourceActionInvocationResults|4xx->4xx|$.resourceType
Issue-Key: mgn|ListRemoteSourceActionInvocationResults|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListRemoteSourceActionInvocationResults|4xx->4xx|status
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.__type
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.message
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.resourceId
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.resourceType
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|status
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.__type
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.message
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.resourceId
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.resourceType
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 4cffea2a6c250934251e949fbd074d5e4bee2737

# mgn answers UninitializedAccountException where the recorded service answers a modeled 404 ResourceNotFoundException (10 causes)

> _Note: this issue was identified against the code base at commit `4cffea2a6c250934251e949fbd074d5e4bee2737`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ArchiveApplication

## Description
Ten net-new causes in the mgn (ApplicationMigrationService) crate: operations that must refuse an id the account holds no record of with the modeled 404 ResourceNotFoundException instead refuse with a 400 account error. Each must be closed separately; all ten share ONE mechanism.

SHARED MECHANISM: each handler checks crate::state::is_initialized (services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs:557) BEFORE resolving the requested id, and the emulator's own account is not in the initialized set unless an InitializeService concluded in the same session (state.rs:638, account_key state.rs:1883). So the not-found branch is never reached and every one of these answers HTTP 400 with __type 'com.amazon.mgn#UninitializedAccountException', x-amzn-errortype 'UninitializedAccountException' and the fixed message 'Account not initialized' (state.rs:2020/2029). The recorded account is an onboarded account, so AWS evaluates the id and answers the 404. Two things must change: the emulator's own account must be initialized for a caller acting on it (so the gate stops being the answer), and the not-found refusal must then be produced with its modeled shape. Related open issues, neither of which owns these clusters: 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md (cause 3: the gate is not modeled; it also records that the Tag* family must NOT fall back to the gate for a resource that was never created - the same precedence these ten causes violate) and 20261217T104942Z-mgn-initializeservice-answers-204-instead-of-the-recorded.md.

SHARED MESSAGE RULE for the required refusal: HTTP 404, header x-amzn-errortype 'ResourceNotFoundException', body __type 'com.amazon.mgn#ResourceNotFoundException', resourceType = the resource's type name, resourceId = the id taken verbatim from the request, and message "<ResourceType> with Id: '<id>' was not found" - the text outside the quotes is fixed, the quoted id is the request's id member. The ids quoted in the traces below (app-00000000000000000, s-0123456789abcdef0, ...) are that run's values filling the template, not requirements.

Cause 1 of 10: ArchiveApplication on an unknown applicationID (fixture mgn-application-archive-and-delete, step task#6).
AWS: Smithy com.amazonaws.mgn#ArchiveApplication binds POST /ArchiveApplication (success 200) and models ResourceNotFoundException (httpError 404) alongside ConflictException (409), ServiceQuotaExceededException (402) and UninitializedAccountException (400). Recorded: 404 with resourceType 'Application', resourceId = the requested applicationID and message "Application with Id: '<applicationID>' was not found".
Emulator: HTTP 400, message 'Account not initialized', __type UninitializedAccountException, no resourceId/resourceType.
Why: a client that distinguishes 'this application does not exist' (404) from 'this account is not onboarded' (400) is told the wrong thing, and never learns which resource was missing.
Fix: the account-initialization state plus the not-found branch of the ArchiveApplication handler (crate::state::application_not_found, state.rs:2032).
Traces: mgn-application-archive-and-delete#task#6.

Cause 2 of 10: UnarchiveApplication on an unknown applicationID (fixture mgn-application-unarchive-returns-to-active-listing, step task#9).
AWS: Smithy UnarchiveApplication models ResourceNotFoundException (404), ServiceQuotaExceededException (402), UninitializedAccountException (400); recorded 404 with resourceType 'Application', resourceId = the requested id, message "Application with Id: '<applicationID>' was not found".
Emulator: HTTP 400 'Account not initialized'.
Why/Fix: as cause 1, in the UnarchiveApplication handler.
Traces: mgn-application-unarchive-returns-to-active-listing#task#9.

Cause 3 of 10: ArchiveWave on an unknown waveID (fixture mgn-wave-archive-and-delete, step task#6).
AWS: Smithy com.amazonaws.mgn#ArchiveWave binds POST /ArchiveWave (success 200) and models ResourceNotFoundException (404); recorded 404 with resourceType 'Wave', resourceId = the requested waveID, message "Wave with Id: '<waveID>' was not found".
Emulator: HTTP 400 'Account not initialized'.
Why/Fix: as cause 1, in the ArchiveWave handler.
Traces: mgn-wave-archive-and-delete#task#6.

Cause 4 of 10: ListExportErrors on an unknown exportID (fixture mgn-inventory-export-import-request-validation-rejected, step task#3).
AWS: Smithy ListExportErrors binds POST /ListExportErrors (success 200) with required exportID (^export-[0-9a-zA-Z]{17}$) and models UninitializedAccountException (400) and ValidationException (400) only - the 404 is recorded behavior only: HTTP 404, __type 'com.amazon.mgn#ResourceNotFoundException', resourceType 'Export', resourceId = the requested exportID, message "Export with Id: '<exportID>' was not found".
Emulator: HTTP 400 'Account not initialized'.
Why: a caller polling an export's errors cannot tell a mistyped/expired exportID from an un-onboarded account.
Fix: as cause 1, in the ListExportErrors handler; the resource-not-found refusal must be emitted for an unknown export even though the model does not list it.
Traces: mgn-inventory-export-import-request-validation-rejected#task#3.

Cause 5 of 10: ListImportErrors on an unknown importID (same fixture, step task#4).
AWS: as cause 4 for the import side - recorded 404, resourceType 'Import', resourceId = the requested importID, message "Import with Id: '<importID>' was not found" (model lists only UninitializedAccountException and ValidationException, so the 404 is recorded behavior only).
Emulator: HTTP 400 'Account not initialized'.
Why/Fix: as cause 4, in the ListImportErrors handler.
Traces: mgn-inventory-export-import-request-validation-rejected#task#4.

Cause 6 of 10: GetLaunchConfigurationDefaults on an unknown sourceServerID (fixture mgn-launch-configuration-defaults-get-unknown-source-server-rejected, step task#1).
AWS: Smithy GetLaunchConfigurationDefaults binds POST /GetLaunchConfigurationDefaults (success 200, required sourceServerID ^s-[0-9a-zA-Z]{17}$) and models ResourceNotFoundException (404), UninitializedAccountException (400), ValidationException (400); recorded 404 with resourceType 'Source server', resourceId = the requested sourceServerID, message "Source server with Id: '<sourceServerID>' was not found".
Emulator: HTTP 400 'Account not initialized'.
Why/Fix: as cause 1, in the GetLaunchConfigurationDefaults handler.
Traces: mgn-launch-configuration-defaults-get-unknown-source-server-rejected#task#1 (cluster also covers mgn-launch-configuration-defaults-update-unknown-source-server-rejected#task#2).

Cause 7 of 10: UpdateLaunchConfigurationDefaults on an unknown sourceServerID (fixture mgn-launch-configuration-defaults-update-unknown-source-server-rejected, step task#1).
AWS: the write counterpart of cause 6; recorded 404 with resourceType 'Source server', resourceId = the requested sourceServerID, message "Source server with Id: '<sourceServerID>' was not found".
Emulator: HTTP 400 'Account not initialized'.
Why/Fix: as cause 6, in the UpdateLaunchConfigurationDefaults handler.
Traces: mgn-launch-configuration-defaults-update-unknown-source-server-rejected#task#1.

Cause 8 of 10: ListRemoteSourceActionInvocationResults on an unknown sourceServerID (fixture mgn-remote-source-action-invocation-results-unknown-source-server-rejected, step task#1).
AWS: Smithy ListRemoteSourceActionInvocationResults binds POST /ListRemoteSourceActionInvocationResults (success 200, required sourceServerID) and models ResourceNotFoundException (404), UninitializedAccountException (400), ValidationException (400); recorded 404 with resourceType 'Source server', resourceId = the requested sourceServerID, message "Source server with Id: '<sourceServerID>' was not found".
Emulator: HTTP 400 'Account not initialized'.
Why/Fix: as cause 1, in that handler.
Traces: mgn-remote-source-action-invocation-results-unknown-source-server-rejected#task#1.

Cause 9 of 10: ListRemoteSourceActionInvocations on an unknown remoteSourceActionJobID (fixture mgn-remote-source-action-invocations-unknown-job-rejected, step task#1).
AWS: Smithy ListRemoteSourceActionInvocations binds POST /ListRemoteSourceActionInvocations (success 200, required remoteSourceActionJobID ^rsajob-[0-9a-zA-Z]{17}$) and models ResourceNotFoundException (404); recorded 404 with resourceType 'Remote source action job', resourceId = the requested job id, message "Remote source action job with Id: '<remoteSourceActionJobID>' was not found".
Emulator: HTTP 400 'Account not initialized'.
Why/Fix: as cause 1, in that handler.
Traces: mgn-remote-source-action-invocations-unknown-job-rejected#task#1.

Cause 10 of 10: PutSourceServerAction on an unknown sourceServerID (fixture mgn-source-server-config-error-paths, step task#16).
AWS: Smithy PutSourceServerAction binds POST /PutSourceServerAction (success 200) and models ConflictException (409), ResourceNotFoundException (404), UninitializedAccountException (400), ValidationException (400); recorded 404 with x-amzn-errortype 'ResourceNotFoundException', resourceType 'Source server', resourceId = the requested sourceServerID, message "Source server with Id: '<sourceServerID>' was not found".
Emulator: HTTP 400, x-amzn-errortype 'UninitializedAccountException', message 'Account not initialized'.
Why/Fix: as cause 1, in the PutSourceServerAction handler - the source-server lookup must precede the action write and produce the modeled 404.
Traces: mgn-source-server-config-error-paths#task#16.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Each row: expected (recording) vs actual (emulator).

1. ArchiveApplication, mgn-application-archive-and-delete#task#6: expected 404, got 400. $.message expected "Application with Id: 'app-00000000000000000' was not found", got 'Account not initialized'. $.resourceId ('app-00000000000000000') and $.resourceType ('Application') missing. $.__type expected 'com.amazon.mgn#ResourceNotFoundException', got 'com.amazon.mgn#UninitializedAccountException'. $headers.x-amzn-errortype = 'UninitializedAccountException'.
2. UnarchiveApplication, mgn-application-unarchive-returns-to-active-listing#task#9: expected 404, got 400; same substitution, resourceId 'app-8a662156df8ee4945', resourceType 'Application'.
3. ArchiveWave, mgn-wave-archive-and-delete#task#6: expected 404, got 400; resourceId 'wave-00000000000000000', resourceType 'Wave'.
4. ListExportErrors, mgn-inventory-export-import-request-validation-rejected#task#3: expected 404, got 400; resourceId 'export-00000000000000000', resourceType 'Export'.
5. ListImportErrors, same fixture #task#4: expected 404, got 400; resourceId 'import-00000000000000000', resourceType 'Import'.
6. GetLaunchConfigurationDefaults, mgn-launch-configuration-defaults-get-unknown-source-server-rejected#task#1: expected 404, got 400; resourceId 's-6c7a808358ddbf7c7', resourceType 'Source server' (2 steps in cluster).
7. UpdateLaunchConfigurationDefaults, mgn-launch-configuration-defaults-update-unknown-source-server-rejected#task#1: expected 404, got 400; resourceId 's-bbce107d05d20f691', resourceType 'Source server'.
8. ListRemoteSourceActionInvocationResults, mgn-remote-source-action-invocation-results-unknown-source-server-rejected#task#1: expected 404, got 400; resourceId 's-000c3e2a37143ec9b', resourceType 'Source server'.
9. ListRemoteSourceActionInvocations, mgn-remote-source-action-invocations-unknown-job-rejected#task#1: expected 404, got 400; resourceId 'rsajob-3d4d53cc164f88d03', resourceType 'Remote source action job'.
10. PutSourceServerAction, mgn-source-server-config-error-paths#task#16: expected 404 with x-amzn-errortype 'ResourceNotFoundException', got 400 with 'UninitializedAccountException'; resourceId 's-0123456789abcdef0', resourceType 'Source server'.

(The ids above are each run's values filling the message template; only the template and the error identity are requirements.)

Code: the gate is read ahead of the id lookup in every one of these handlers - see services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/create_application.rs:191 for the identical pattern; crate::state::is_initialized state.rs:557, crate::state::uninitialized_account state.rs:2020 with UNINITIALIZED_ACCOUNT_MESSAGE state.rs:2029, crate::state::resource_not_found / application_not_found state.rs:2032.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1, or just the nine fixtures named under Traces.
3. Against a freshly booted emulator, POST /ArchiveApplication with applicationID 'app-00000000000000000' (well-formed, nonexistent): the emulator answers 400 UninitializedAccountException 'Account not initialized'; the recording answers 404 ResourceNotFoundException with resourceType 'Application', resourceId 'app-00000000000000000' and message "Application with Id: 'app-00000000000000000' was not found".
4. Repeat with /UnarchiveApplication, /ArchiveWave, /ListExportErrors, /ListImportErrors, /GetLaunchConfigurationDefaults, /UpdateLaunchConfigurationDefaults, /ListRemoteSourceActionInvocationResults, /ListRemoteSourceActionInvocations and /PutSourceServerAction, each with a well-formed but nonexistent id of its own type.
5. Re-replay all ten fixture#step bindings listed under Traces; all must pass before closing.
