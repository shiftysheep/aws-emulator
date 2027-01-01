Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-archive-and-delete
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-archive-and-delete mgn-application-unarchive-returns-to-active-listing mgn-archive-wave-id-length mgn-wave-archive-and-delete mgn-associate-source-servers-unknown-server-rejected mgn-disassociate-source-servers-unknown-server-rejected mgn-inventory-export-import-request-validation-rejected mgn-launch-configuration-defaults-get-unknown-source-server-rejected mgn-launch-configuration-defaults-update-unknown-source-server-rejected mgn-remote-source-action-invocation-results-unknown-source-server-rejected
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.__type
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.resourceId
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.resourceType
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
Issue-Key: mgn|AssociateSourceServers|4xx->4xx|$.__type
Issue-Key: mgn|AssociateSourceServers|4xx->4xx|$.message
Issue-Key: mgn|AssociateSourceServers|4xx->4xx|$.resourceId
Issue-Key: mgn|AssociateSourceServers|4xx->4xx|$.resourceType
Issue-Key: mgn|AssociateSourceServers|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|AssociateSourceServers|4xx->4xx|status
Issue-Key: mgn|DisassociateSourceServers|4xx->4xx|$.__type
Issue-Key: mgn|DisassociateSourceServers|4xx->4xx|$.message
Issue-Key: mgn|DisassociateSourceServers|4xx->4xx|$.resourceId
Issue-Key: mgn|DisassociateSourceServers|4xx->4xx|$.resourceType
Issue-Key: mgn|DisassociateSourceServers|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|DisassociateSourceServers|4xx->4xx|status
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
Issue-Related: 20261230T032020Z-mgn-request-validation-rejects-valid-input-and-misreports.md
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: afb21ae2ab6e3568058a7cbaaf5c51f18edc8656

# mgn not-found refusals masked by a 400 UninitializedAccountException gate

> _Note: this issue was identified against the code base at commit `afb21ae2ab6e3568058a7cbaaf5c51f18edc8656`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ArchiveApplication

## Description
Ten net-new root causes in the mgn (ApplicationMigrationService) crate, all of them an operation that AWS refuses with the modeled ResourceNotFoundException (404) but the emulator refuses with UninitializedAccountException (400). Each must be closed separately.

Common shape of the defect: every gated mgn handler opens with `if !store.is_initialized(&account) { return Err(UninitializedAccountException) }` (services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/create_application.rs:191 is the pattern, repeated per op), with `account = crate::state::account_key(input.account_id.as_deref())`, while initialize_service.rs:216 records initialization only for `crate::state::account_key(None)`. An account the corpus exercises is therefore never initialized as far as the gate is concerned, so the gate fires ahead of every per-resource check and the operation's real refusal is never produced. The error MESSAGE the emulator serves for that gate is the fixed text 'Account not initialized' with error code UninitializedAccountException and `__type` com.amazon.mgn#UninitializedAccountException.

Message template shared by all ten causes (AWS): HTTP 404; `__type` com.amazon.mgn#ResourceNotFoundException; header x-amzn-errortype: ResourceNotFoundException; body members `message`, `resourceId`, `resourceType`. `message` fixed text is "<Resource type> with Id: '<id>' was not found" — the resource-type phrase and the words "with Id: '" / "' was not found" are fixed, while `<id>` is the identifier taken VERBATIM from the request and `resourceId` echoes that same request identifier. `resourceType` is the fixed per-resource token listed under each cause. Recorded ids in the fixtures (app-00000000000000000, s-4772bf0aed9c17b54, ...) are fillers for `<id>`, not requirements.

Cause 1 of 10: ArchiveApplication on an applicationID the account does not hold.
AWS: Smithy (com.amazonaws.mgn#ArchiveApplication) POST /ArchiveApplication, success 200, errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), UninitializedAccountException(400); input applicationID (@length 21..21, pattern ^app-[0-9a-zA-Z]{17}$, required). Recorded response: 404 with resourceType 'Application' and message "Application with Id: '<applicationID>' was not found".
Emulator: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, x-amzn-errortype UninitializedAccountException, message 'Account not initialized'; `resourceId` and `resourceType` absent.
Why: a client that catches ResourceNotFoundException to treat an already-deleted application as absent instead sees an account-level 400 it cannot classify, and retry logic keyed on the gate (initialize, then retry) loops forever because initialization never changes the answer.
Fix: the ArchiveApplication handler — the account-initialization gate must not shadow the per-resource lookup; the handler must report the modeled 404 for an unknown applicationID.
Traces: mgn-application-archive-and-delete#task#6.

Cause 2 of 10: UnarchiveApplication on an unknown applicationID. resourceType 'Application'.
AWS: Smithy com.amazonaws.mgn#UnarchiveApplication models ResourceNotFoundException(404) alongside UninitializedAccountException(400); recorded response is the 404 template above.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: same as cause 1 — the unarchive path cannot distinguish 'no such application' from 'account not set up'.
Fix: the UnarchiveApplication handler's gate/lookup ordering.
Traces: mgn-application-unarchive-returns-to-active-listing#task#9.

Cause 3 of 10: ArchiveWave on an unknown waveID. resourceType 'Wave', message "Wave with Id: '<waveID>' was not found".
AWS: Smithy com.amazonaws.mgn#ArchiveWave models ResourceNotFoundException(404); recorded response is the 404 template with the Wave resource type.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: wave cleanup cannot be made idempotent by catching the not-found error.
Fix: the ArchiveWave handler.
Traces: mgn-archive-wave-id-length#task#4 (also mgn-wave-archive-and-delete#task#6 in the same cluster).

Cause 4 of 10: AssociateSourceServers naming an application the account does not hold. resourceType 'Application'.
AWS: Smithy com.amazonaws.mgn#AssociateSourceServers models ConflictException(409), ResourceNotFoundException(404), UninitializedAccountException(400); recorded response is the 404 template.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: a caller wiring source servers into an application cannot tell a bad application id from an unusable account.
Fix: the AssociateSourceServers handler.
Traces: mgn-associate-source-servers-unknown-server-rejected#task#3.

Cause 5 of 10: DisassociateSourceServers naming an unknown application. resourceType 'Application'.
AWS: same modeled error set as cause 4; recorded response is the 404 template.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: as cause 4, on the teardown path.
Fix: the DisassociateSourceServers handler.
Traces: mgn-disassociate-source-servers-unknown-server-rejected#task#3.

Cause 6 of 10: ListExportErrors for an exportID that was never created. resourceType 'Export', message "Export with Id: '<exportID>' was not found".
AWS: Smithy com.amazonaws.mgn#ListExportErrors models ResourceNotFoundException(404) and UninitializedAccountException(400); recorded response is the 404 template with the Export resource type.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: inventory tooling that polls an export for errors cannot detect a stale export id.
Fix: the ListExportErrors handler.
Traces: mgn-inventory-export-import-request-validation-rejected#task#3.

Cause 7 of 10: ListImportErrors for an importID that was never created. resourceType 'Import', message "Import with Id: '<importID>' was not found".
AWS: Smithy com.amazonaws.mgn#ListImportErrors models ResourceNotFoundException(404); recorded response is the 404 template with the Import resource type.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: as cause 6, on the import side.
Fix: the ListImportErrors handler.
Traces: mgn-inventory-export-import-request-validation-rejected#task#4.

Cause 8 of 10: GetLaunchConfigurationDefaults for a sourceServerID the account does not hold. resourceType 'Source server', message "Source server with Id: '<sourceServerID>' was not found".
AWS: Smithy com.amazonaws.mgn#GetLaunchConfigurationDefaults models ResourceNotFoundException(404) and UninitializedAccountException(400); recorded response is the 404 template with the 'Source server' resource type (note the lower-case 'server').
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: launch-configuration reads cannot distinguish an unregistered agent from an unusable account.
Fix: the GetLaunchConfigurationDefaults handler.
Traces: mgn-launch-configuration-defaults-get-unknown-source-server-rejected#task#1 (cluster also covers mgn-launch-configuration-defaults-update-unknown-source-server-rejected#task#2).

Cause 9 of 10: UpdateLaunchConfigurationDefaults for an unknown sourceServerID. resourceType 'Source server'.
AWS: Smithy com.amazonaws.mgn#UpdateLaunchConfigurationDefaults models ResourceNotFoundException(404); recorded response is the 404 template.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: writes to launch defaults report an account fault instead of the bad target.
Fix: the UpdateLaunchConfigurationDefaults handler.
Traces: mgn-launch-configuration-defaults-update-unknown-source-server-rejected#task#1.

Cause 10 of 10: ListRemoteSourceActionInvocationResults for an unknown sourceServerID. resourceType 'Source server'.
AWS: Smithy com.amazonaws.mgn#ListRemoteSourceActionInvocationResults models ResourceNotFoundException(404) and UninitializedAccountException(400); recorded response is the 404 template.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: remote-action result polling cannot report a bad source server.
Fix: the ListRemoteSourceActionInvocationResults handler.
Traces: mgn-remote-source-action-invocation-results-unknown-source-server-rejected#task#1.

Related open issues (neither covers these clusters; the replay marks them unowned): 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md (its cause 3 reports that the account gate is not modeled from the behavioral suite) and 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md / 20261227T023253Z-mgn-initializeservice-answers-204-empty-success-instead-of.md (InitializeService's own 204-vs-400 divergence).

## Evidence
Wire corpus simparity-wire-aws-v1, service mgn. All ten clusters report the same substitution: the modeled 404 ResourceNotFoundException replaced by a 400 UninitializedAccountException.

[mismatch] mgn-application-archive-and-delete#task#6 ArchiveApplication
  status: expected 404, got 400
  $.message: expected "Application with Id: 'app-00000000000000000' was not found", got 'Account not initialized'
  $.resourceId: expected 'app-00000000000000000', got None
  $.resourceType: expected 'Application', got None
  $.__type: expected 'com.amazon.mgn#ResourceNotFoundException', got 'com.amazon.mgn#UninitializedAccountException'
  $headers.x-amzn-errortype: got 'UninitializedAccountException'

[mismatch] mgn-application-unarchive-returns-to-active-listing#task#9 UnarchiveApplication
  status: expected 404, got 400; expected message "Application with Id: 'app-ebc9ae592ce801e13' was not found", got 'Account not initialized'; resourceType 'Application' missing.

[mismatch] mgn-archive-wave-id-length#task#4 ArchiveWave (affects mgn-wave-archive-and-delete#task#6 too)
  status: expected 404, got 400; expected message "Wave with Id: 'wave-00000000000000000' was not found"; resourceType 'Wave' missing.

[mismatch] mgn-associate-source-servers-unknown-server-rejected#task#3 AssociateSourceServers
  status: expected 404, got 400; expected "Application with Id: 'app-0e4165ccdc4b32ed9' was not found".

[mismatch] mgn-disassociate-source-servers-unknown-server-rejected#task#3 DisassociateSourceServers
  status: expected 404, got 400; expected "Application with Id: 'app-e94fe13d8fba86838' was not found".

[mismatch] mgn-inventory-export-import-request-validation-rejected#task#3 ListExportErrors
  status: expected 404, got 400; expected "Export with Id: 'export-00000000000000000' was not found"; resourceType 'Export'.

[mismatch] mgn-inventory-export-import-request-validation-rejected#task#4 ListImportErrors
  status: expected 404, got 400; expected "Import with Id: 'import-00000000000000000' was not found"; resourceType 'Import'.

[mismatch] mgn-launch-configuration-defaults-get-unknown-source-server-rejected#task#1 GetLaunchConfigurationDefaults (affects mgn-launch-configuration-defaults-update-unknown-source-server-rejected#task#2)
  status: expected 404, got 400; expected "Source server with Id: 's-4772bf0aed9c17b54' was not found"; resourceType 'Source server'.

[mismatch] mgn-launch-configuration-defaults-update-unknown-source-server-rejected#task#1 UpdateLaunchConfigurationDefaults
  status: expected 404, got 400; expected "Source server with Id: 's-3663b4a8e7b4ccc15' was not found".

[mismatch] mgn-remote-source-action-invocation-results-unknown-source-server-rejected#task#1 ListRemoteSourceActionInvocationResults
  status: expected 404, got 400; expected "Source server with Id: 's-00a894653baa42c03' was not found".

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): ArchiveApplication errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), UninitializedAccountException(400).
Code: create_application.rs:191 shows the gate pattern (`store.is_initialized(&account)` keyed by `account_key(input.account_id.as_deref())`); initialize_service.rs:216 initializes only `account_key(None)`.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay wire fixture mgn-application-archive-and-delete and inspect step task#6: ArchiveApplication with applicationID 'app-00000000000000000'. The emulator answers 400 UninitializedAccountException / 'Account not initialized'; AWS answers 404 ResourceNotFoundException with message "Application with Id: 'app-00000000000000000' was not found", resourceId and resourceType 'Application'.
3. Repeat for each bundled cause: mgn-application-unarchive-returns-to-active-listing#task#9, mgn-archive-wave-id-length#task#4, mgn-associate-source-servers-unknown-server-rejected#task#3, mgn-disassociate-source-servers-unknown-server-rejected#task#3, mgn-inventory-export-import-request-validation-rejected#task#3 and #task#4, mgn-launch-configuration-defaults-get-unknown-source-server-rejected#task#1, mgn-launch-configuration-defaults-update-unknown-source-server-rejected#task#1, mgn-remote-source-action-invocation-results-unknown-source-server-rejected#task#1.
4. Re-replay all ten steps after the fix; ALL must pass before closing.
