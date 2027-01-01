Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-archive-and-delete
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-archive-and-delete mgn-application-create-update-archive-delete mgn-associate-source-servers-unknown-server-rejected mgn-disassociate-source-servers-unknown-server-rejected mgn-inventory-import-of-own-application-succeeds mgn-application-unarchive-returns-to-active-listing mgn-application-wave-associate-disassociate mgn-archive-application-id-pattern mgn-archive-application-non-numeric-account-id-denied mgn-list-applications-archive-filter-and-paging mgn-source-servers-of-new-application-none mgn-archive-wave-id-length mgn-wave-archive-and-delete mgn-wave-archive-unarchive-lifecycle mgn-connector-lifecycle mgn-connector-list-by-id-filter mgn-connector-name-and-settings-refusals mgn-remote-source-action-bounds mgn-remote-source-action-job-unknown-connector-rejected mgn-remote-source-action-paging mgn-remote-source-action-lifecycle mgn-remote-source-action-reserved-parameter-and-job-filter
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateApplication|2xx->4xx|$.applicationAggregatedStatus
Issue-Key: mgn|CreateApplication|2xx->4xx|$.applicationID
Issue-Key: mgn|CreateApplication|2xx->4xx|$.arn
Issue-Key: mgn|CreateApplication|2xx->4xx|$.creationDateTime
Issue-Key: mgn|CreateApplication|2xx->4xx|$.description
Issue-Key: mgn|CreateApplication|2xx->4xx|$.lastModifiedDateTime
Issue-Key: mgn|CreateApplication|2xx->4xx|$.name
Issue-Key: mgn|CreateApplication|2xx->4xx|$.tags
Issue-Key: mgn|CreateApplication|2xx->4xx|status
Issue-Key: mgn|CreateApplication|4xx->4xx|$.__type
Issue-Key: mgn|CreateApplication|4xx->4xx|$.message
Issue-Key: mgn|CreateApplication|4xx->4xx|$.resourceId
Issue-Key: mgn|CreateApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|CreateApplication|4xx->4xx|status
Issue-Key: mgn|CreateWave|2xx->4xx|status
Issue-Key: mgn|CreateWave|2xx->4xx|$.arn
Issue-Key: mgn|CreateWave|2xx->4xx|$.creationDateTime
Issue-Key: mgn|CreateWave|2xx->4xx|$.description
Issue-Key: mgn|CreateWave|2xx->4xx|$.lastModifiedDateTime
Issue-Key: mgn|CreateWave|2xx->4xx|$.name
Issue-Key: mgn|CreateWave|2xx->4xx|$.tags
Issue-Key: mgn|CreateWave|2xx->4xx|$.waveAggregatedStatus
Issue-Key: mgn|CreateWave|2xx->4xx|$.waveID
Issue-Key: mgn|CreateConnector|2xx->4xx|$.arn
Issue-Key: mgn|CreateConnector|2xx->4xx|$.connectorID
Issue-Key: mgn|CreateConnector|2xx->4xx|$.name
Issue-Key: mgn|CreateConnector|2xx->4xx|$.ssmCommandConfig
Issue-Key: mgn|CreateConnector|2xx->4xx|$.ssmInstanceID
Issue-Key: mgn|CreateConnector|2xx->4xx|$.tags
Issue-Key: mgn|CreateConnector|2xx->4xx|status
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.arn
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.name
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.operatingSystem
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.remoteSourceActionID
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.ssmParameterName
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.timeoutSeconds
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|status
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.description
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.tags
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: afb21ae2ab6e3568058a7cbaaf5c51f18edc8656

# mgn create operations are refused with 400 Account not initialized

> _Note: this issue was identified against the code base at commit `afb21ae2ab6e3568058a7cbaaf5c51f18edc8656`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Ten net-new root causes in the mgn (ApplicationMigrationService) crate: every resource-creating operation the corpus exercises is refused with the account-initialization gate instead of creating the resource (or instead of its own modeled conflict). Each must be closed separately.

Common shape: the gated handler returns the modeled UninitializedAccountException before doing any work — HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, header x-amzn-errortype UninitializedAccountException, message fixed text 'Account not initialized'. The gate is `if !store.is_initialized(&account)` keyed by `crate::state::account_key(input.account_id.as_deref())` (services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/create_application.rs:191 is the pattern), while initialize_service.rs:216 records initialization only under `crate::state::account_key(None)`, so the account a request addresses never counts as initialized and NOTHING can be created. Because every create fails, the fixtures' later reads and lifecycle steps are blocked as well.

Cause 1 of 10: CreateApplication does not create an application.
AWS: Smithy (com.amazonaws.mgn#CreateApplication) POST /CreateApplication, success 201; input name (@length 1..256, pattern ^[^\s\x00]( *[^\s\x00])*$, required), description (@length 0..600), tags (@length 0..50); output applicationID (^app-[0-9a-zA-Z]{17}$), arn, name, description, applicationAggregatedStatus, creationDateTime, lastModifiedDateTime, tags; errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400). Recorded response: 201 with the echoed name/description/tags, a freshly minted applicationID and ARN, and applicationAggregatedStatus {healthStatus 'HEALTHY', progressStatus 'NOT_STARTED', totalSourceServers 0, lastUpdateDateTime <generated>}.
Emulator: HTTP 400, message 'Account not initialized'; no response body members at all.
Why: applications are the root object of MGN; no client can model a migration against the emulator.
Fix: the CreateApplication handler — its initialization gate must be satisfiable for the account a request addresses.
Traces: mgn-application-archive-and-delete#setup#1 (cluster also covers mgn-application-create-update-archive-delete#task#1, mgn-associate-source-servers-unknown-server-rejected#task#1, mgn-disassociate-source-servers-unknown-server-rejected#task#1, mgn-inventory-import-of-own-application-succeeds#task#2).

Cause 2 of 10: CreateApplication refused on the status line alone across seven further fixture steps (expected 201, got 400) — the same gate reached from setup paths that assert only the status.
AWS: as cause 1, 201 Created.
Emulator: HTTP 400 from the initialization gate.
Why: the whole application-listing, paging and archive-filter surface is unreachable.
Fix: as cause 1 (verify with these setup steps, which exercise it with different inputs).
Traces: mgn-application-unarchive-returns-to-active-listing#setup#1 (cluster also covers mgn-application-wave-associate-disassociate#setup#3, mgn-archive-application-id-pattern#setup#1, mgn-archive-application-non-numeric-account-id-denied#setup#2, mgn-list-applications-archive-filter-and-paging#setup#1 and #setup#2, mgn-source-servers-of-new-application-none#setup#1).

Cause 3 of 10: CreateApplication under a name the account already holds does not report the modeled conflict.
AWS: Smithy models ConflictException(409) for CreateApplication. Recorded response: HTTP 409, `__type` com.amazon.mgn#ConflictException, `message` 'Application with name <name> already exists' — fixed text 'Application with name ' + the name FROM THE REQUEST + ' already exists' — and `resourceId` the applicationID of the application already holding that name.
Emulator: HTTP 400 UninitializedAccountException, message 'Account not initialized', `resourceId` absent.
Why: a client that catches the conflict to adopt the existing application cannot, and name uniqueness is unobservable.
Fix: the CreateApplication handler's duplicate-name check (it exists at create_application.rs:218 but is unreachable behind the gate).
Traces: mgn-application-create-update-archive-delete#task#5.

Cause 4 of 10: CreateWave refused (status-only clusters).
AWS: Smithy com.amazonaws.mgn#CreateWave POST /CreateWave, success 201, errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400). Recorded response: 201.
Emulator: HTTP 400 'Account not initialized'.
Why: waves group applications for cutover; no wave can exist.
Fix: the CreateWave handler.
Traces: mgn-application-wave-associate-disassociate#setup#1 (cluster also covers #setup#2 and mgn-archive-wave-id-length#setup#1).

Cause 5 of 10: CreateWave refused with the full response body asserted.
AWS: 201 with waveID (^wave-[0-9a-zA-Z]{17}$), arn, echoed name/description/tags and waveAggregatedStatus {healthStatus 'HEALTHY', progressStatus 'NOT_STARTED', totalApplications 0, lastUpdateDateTime <generated>}, creationDateTime and lastModifiedDateTime.
Emulator: HTTP 400 'Account not initialized'; no body members.
Why: as cause 4, and the aggregated-status shape is never produced.
Fix: the CreateWave handler.
Traces: mgn-wave-archive-and-delete#setup#1 (cluster also covers mgn-wave-archive-unarchive-lifecycle#task#1).

Cause 6 of 10: CreateConnector refused.
AWS: Smithy com.amazonaws.mgn#CreateConnector POST /CreateConnector, success 201; recorded response carries connectorID, arn, the echoed name, ssmInstanceID, tags and ssmCommandConfig {s3OutputEnabled false, cloudWatchOutputEnabled false}.
Emulator: HTTP 400 'Account not initialized'; no body members.
Why: connectors are the SSM bridge for remote source actions; the whole connector surface is unreachable.
Fix: the CreateConnector handler.
Traces: mgn-connector-lifecycle#task#1 (cluster also covers mgn-connector-list-by-id-filter#setup#1 and mgn-connector-name-and-settings-refusals#task#1, #task#3, #task#9).

Cause 7 of 10: CreateRemoteSourceAction refused when the fixture asserts the minted identifiers.
AWS: Smithy com.amazonaws.mgn#CreateRemoteSourceAction, success 201; recorded response carries remoteSourceActionID (rsa-<17>), arn arn:aws:mgn:<region>:<account>:remote-source-action/<remoteSourceActionID>, the echoed name, ssmParameterName, timeoutSeconds and operatingSystem.
Emulator: HTTP 400 'Account not initialized'.
Why: remote source actions cannot be defined, so the invocation surface is dead.
Fix: the CreateRemoteSourceAction handler.
Traces: mgn-remote-source-action-bounds#task#2.

Cause 8 of 10: CreateRemoteSourceAction refused on the connector-job setup path (expected 201 with remoteSourceActionID, arn, name, description, ssmParameterName, timeoutSeconds, operatingSystem 'linux').
Emulator: HTTP 400 'Account not initialized'.
Why: as cause 7.
Fix: the CreateRemoteSourceAction handler.
Traces: mgn-remote-source-action-job-unknown-connector-rejected#task#3 (cluster also covers mgn-remote-source-action-paging#task#2).

Cause 9 of 10: CreateRemoteSourceAction refused on the lifecycle path (expected 201 including the tags echo).
Emulator: HTTP 400 'Account not initialized'.
Why: as cause 7.
Fix: the CreateRemoteSourceAction handler.
Traces: mgn-remote-source-action-lifecycle#task#4 (cluster also covers mgn-remote-source-action-reserved-parameter-and-job-filter#task#3).

Cause 10 of 10: CreateRemoteSourceAction refused on the paging setup path (expected 201 with a second action and timeoutSeconds 1800).
Emulator: HTTP 400 'Account not initialized'.
Why: as cause 7; paging over actions is unobservable.
Fix: the CreateRemoteSourceAction handler.
Traces: mgn-remote-source-action-paging#task#3.

Related open issues (neither covers these clusters; the replay marks them unowned): 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md and 20261230T032020Z-mgn-request-validation-rejects-valid-input-and-misreports.md.

## Evidence
Wire corpus simparity-wire-aws-v1, service mgn. Every create answers the initialization gate.

[mismatch] mgn-application-archive-and-delete#setup#1 CreateApplication
  status: expected 201, got 400
  $.applicationID / $.arn / $.name / $.description / $.applicationAggregatedStatus / $.creationDateTime / $.lastModifiedDateTime / $.tags: all missing (got None)
  expected applicationAggregatedStatus {'healthStatus': 'HEALTHY', 'progressStatus': 'NOT_STARTED', 'totalSourceServers': 0, 'lastUpdateDateTime': <generated>}
  affects mgn-application-create-update-archive-delete#task#1, mgn-associate-source-servers-unknown-server-rejected#task#1, mgn-disassociate-source-servers-unknown-server-rejected#task#1, mgn-inventory-import-of-own-application-succeeds#task#2

[mismatch] mgn-application-unarchive-returns-to-active-listing#setup#1 CreateApplication — status: expected 201, got 400 (7 steps in cluster).

[mismatch] mgn-application-create-update-archive-delete#task#5 CreateApplication
  status: expected 409, got 400
  $.message: expected 'Application with name SIM2REAL-PROBE-MGN-APP-ra2a4e29baa-RENAMED already exists', got 'Account not initialized'
  $.resourceId: expected the existing applicationID, got None
  $.__type: expected 'com.amazon.mgn#ConflictException', got 'com.amazon.mgn#UninitializedAccountException'

[mismatch] mgn-application-wave-associate-disassociate#setup#1 CreateWave — status: expected 201, got 400 (3 steps).
[mismatch] mgn-wave-archive-and-delete#setup#1 CreateWave — status: expected 201, got 400; waveID, arn, name, description, waveAggregatedStatus, creationDateTime, lastModifiedDateTime, tags all missing.
[mismatch] mgn-connector-lifecycle#task#1 CreateConnector — status: expected 201, got 400; connectorID, name, ssmInstanceID, arn, tags, ssmCommandConfig missing (5 steps).
[mismatch] mgn-remote-source-action-bounds#task#2 CreateRemoteSourceAction — status: expected 201, got 400; remoteSourceActionID, arn, name, ssmParameterName, timeoutSeconds, operatingSystem missing.
[mismatch] mgn-remote-source-action-job-unknown-connector-rejected#task#3 CreateRemoteSourceAction — status: expected 201, got 400 (2 steps).
[mismatch] mgn-remote-source-action-lifecycle#task#4 CreateRemoteSourceAction — status: expected 201, got 400 (2 steps).
[mismatch] mgn-remote-source-action-paging#task#3 CreateRemoteSourceAction — status: expected 201, got 400.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): CreateApplication POST /CreateApplication success 201, errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400).
Code: src/ops/create_application.rs:191 (gate, keyed by account_key(input.account_id)); the duplicate-name conflict at create_application.rs:218 is unreachable behind it; src/ops/initialize_service.rs:216 initializes account_key(None).

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay mgn-application-archive-and-delete and inspect setup#1: CreateApplication with a valid name/description/tags. The emulator answers 400 UninitializedAccountException / 'Account not initialized'; AWS answers 201 with applicationID, arn, echoed fields and applicationAggregatedStatus.
3. Repeat for the bundled causes: mgn-application-unarchive-returns-to-active-listing#setup#1, mgn-application-create-update-archive-delete#task#5 (expects 409 ConflictException), mgn-application-wave-associate-disassociate#setup#1, mgn-wave-archive-and-delete#setup#1, mgn-connector-lifecycle#task#1, mgn-remote-source-action-bounds#task#2, mgn-remote-source-action-job-unknown-connector-rejected#task#3, mgn-remote-source-action-lifecycle#task#4, mgn-remote-source-action-paging#task#3.
4. Re-replay all ten steps after the fix; ALL must pass before closing.
