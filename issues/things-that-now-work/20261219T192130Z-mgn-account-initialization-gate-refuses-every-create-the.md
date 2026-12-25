Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-archive-and-delete
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-archive-and-delete mgn-application-create-update-archive-delete mgn-associate-source-servers-unknown-server-rejected mgn-disassociate-source-servers-unknown-server-rejected mgn-inventory-import-of-own-application-succeeds mgn-application-unarchive-returns-to-active-listing mgn-application-wave-associate-disassociate mgn-list-applications-archive-filter-and-paging mgn-source-servers-of-new-application-none mgn-wave-archive-and-delete mgn-wave-archive-unarchive-lifecycle mgn-connector-name-and-settings-refusals mgn-inventory-export-to-own-bucket mgn-remote-source-action-job-unknown-connector-rejected mgn-remote-source-action-lifecycle mgn-remote-source-action-reserved-parameter-and-job-filter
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
Issue-Key: mgn|CreateConnector|4xx->4xx|$.__type
Issue-Key: mgn|CreateConnector|4xx->4xx|$.code
Issue-Key: mgn|CreateConnector|4xx->4xx|$.message
Issue-Key: mgn|CreateConnector|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|CreateConnector|4xx->4xx|status
Issue-Key: mgn|StartExport|2xx->4xx|$.exportTask
Issue-Key: mgn|StartExport|2xx->4xx|status
Issue-Key: mgn|StartImport|2xx->4xx|$.importTask
Issue-Key: mgn|StartImport|2xx->4xx|status
Issue-Key: mgn|CreateRemoteSourceAction|4xx->4xx|$.__type
Issue-Key: mgn|CreateRemoteSourceAction|4xx->4xx|$.fieldList
Issue-Key: mgn|CreateRemoteSourceAction|4xx->4xx|$.message
Issue-Key: mgn|CreateRemoteSourceAction|4xx->4xx|$.reason
Issue-Key: mgn|CreateRemoteSourceAction|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 4cffea2a6c250934251e949fbd074d5e4bee2737

# mgn account-initialization gate refuses every create the recorded account serves (9 causes)

> _Note: this issue was identified against the code base at commit `4cffea2a6c250934251e949fbd074d5e4bee2737`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Nine net-new causes in the mgn (ApplicationMigrationService) crate, all creating/writing operations. Each must be closed separately; all nine share ONE mechanism, so read the shared note first.

SHARED MECHANISM (applies to every cause below): every mgn handler consults an account-initialization gate before doing anything else - crate::state::is_initialized (services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs:557) over a set that ONLY a concluded InitializeService populates (state.rs:638 initialize_account, keyed by account_key, state.rs:1883). The account the emulator serves starts OUTSIDE that set, so an operation issued against a freshly booted emulator - which is how the recorded account behaves, because the account a recording was made in was onboarded long before the recorded call - is refused with HTTP 400 UninitializedAccountException, x-amzn-errortype 'UninitializedAccountException', __type 'com.amazon.mgn#UninitializedAccountException' and the fixed message 'Account not initialized' (state.rs:2020/2029). The requirement is NOT that the gate disappear: UninitializedAccountException is modeled on these operations and must still be answerable. The requirement is that the account this emulator serves BE initialized for the operations the corpus exercises - i.e. the gate must not be the answer for a caller acting on the emulator's own canonical account - so the operations below reach their own business logic. Related open issues (neither owns these clusters): 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md (its cause 3 records that the gate is not modeled from the behavioral side) and 20261217T104942Z-mgn-initializeservice-answers-204-instead-of-the-recorded.md / 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md (InitializeService answering 204).

Cause 1 of 9: CreateApplication cannot create an application at all (fixture mgn-application-archive-and-delete, step setup#1).
AWS: Smithy com.amazonaws.mgn#CreateApplication binds POST /CreateApplication with success code 201 and output shape Application (applicationID ^app-[0-9a-zA-Z]{17}$, arn, name, description, applicationAggregatedStatus, creationDateTime, lastModifiedDateTime, tags); errors ConflictException (409), ServiceQuotaExceededException (402), UninitializedAccountException (400). Recorded behavior: a well-formed create answers 201 with the stored record, applicationAggregatedStatus healthStatus HEALTHY / progressStatus NOT_STARTED / totalSourceServers 0, and the request's name, description and tags echoed back.
Emulator: HTTP 400 UninitializedAccountException, message 'Account not initialized'; no application is created, so the whole fixture's state is never established.
Why: CreateApplication is the entry point of the MGN application model. A client gets a modeled 400 for a request AWS accepts, so no application, wave association, import or archival flow can be exercised at all.
Fix: the account-initialization state (state.rs) that gates create_application.rs:191 - the emulator's own account must be initialized for a caller acting on it.
Traces: mgn-application-archive-and-delete#setup#1 (cluster also covers mgn-application-create-update-archive-delete#task#1, mgn-associate-source-servers-unknown-server-rejected#task#1, mgn-disassociate-source-servers-unknown-server-rejected#task#1, mgn-inventory-import-of-own-application-succeeds#task#2).

Cause 2 of 9: the same CreateApplication refusal on the second application-create cluster (fixture mgn-application-unarchive-returns-to-active-listing, step setup#1).
AWS: as cause 1 - 201 with the created application record.
Emulator: HTTP 400 instead of 201.
Why: as cause 1; this cluster is reported separately because it is a distinct set of fixture steps (also mgn-application-wave-associate-disassociate#setup#3, mgn-list-applications-archive-filter-and-paging#setup#1 and #setup#2, mgn-source-servers-of-new-application-none#setup#1) that must all be re-replayed.
Fix: as cause 1.
Traces: mgn-application-unarchive-returns-to-active-listing#setup#1.

Cause 3 of 9: a duplicate-name CreateApplication answers the gate instead of the modeled ConflictException (fixture mgn-application-create-update-archive-delete, step task#5).
AWS: Smithy CreateApplication models ConflictException (httpError 409) and carries no idempotency token, so a create under a name the account already holds is refused 409 with __type 'com.amazon.mgn#ConflictException', resourceId = the applicationID of the application already holding the name, and message 'Application with name <name> already exists' - fixed text 'Application with name ' + the request's name member + ' already exists'. (The recorded name SIM2REAL-PROBE-MGN-APP-...-RENAMED and the recorded resourceId are that run's values filling the template, not requirements.)
Emulator: HTTP 400, __type 'com.amazon.mgn#UninitializedAccountException', x-amzn-errortype 'UninitializedAccountException', message 'Account not initialized', no resourceId.
Why: a client that keys on 409/ConflictException to detect a name collision sees a 400 account error, so name-uniqueness handling is untestable and the id of the colliding application is never reported.
Fix: as cause 1, plus the name-collision branch in create_application.rs (already present at create_application.rs:218) must be reachable.
Traces: mgn-application-create-update-archive-delete#task#5.

Cause 4 of 9: CreateWave cannot create a wave (fixture mgn-application-wave-associate-disassociate, step setup#1).
AWS: Smithy com.amazonaws.mgn#CreateWave binds POST /CreateWave with success code 201 and models UninitializedAccountException (400) among its errors; a well-formed create answers 201 with waveID ^wave-[0-9a-zA-Z]{17}$, arn, name, description, waveAggregatedStatus (healthStatus HEALTHY, progressStatus NOT_STARTED, totalApplications 0), creationDateTime, lastModifiedDateTime and the request's tags.
Emulator: HTTP 400 UninitializedAccountException.
Why: no wave exists, so application/wave association and wave listing cannot run.
Fix: as cause 1, in the CreateWave handler's gate.
Traces: mgn-application-wave-associate-disassociate#setup#1 (cluster also covers #setup#2).

Cause 5 of 9: the same CreateWave refusal on the wave-archival cluster (fixture mgn-wave-archive-and-delete, step setup#1).
AWS: as cause 4 - 201 with the created wave record.
Emulator: HTTP 400; none of waveID/arn/name/description/waveAggregatedStatus/creationDateTime/lastModifiedDateTime/tags is returned.
Why: as cause 4; reported separately because it is a distinct set of steps (also mgn-wave-archive-unarchive-lifecycle#task#1) to re-replay.
Fix: as cause 4.
Traces: mgn-wave-archive-and-delete#setup#1.

Cause 6 of 9: a duplicate-name CreateConnector answers the gate instead of the modeled ConflictException (fixture mgn-connector-name-and-settings-refusals, step task#2).
AWS: Smithy com.amazonaws.mgn#CreateConnector binds POST /CreateConnector (success 201) and models ConflictException; recorded behavior for the exact wording: a create under a connector name the account already holds is refused HTTP 409 with __type 'com.amazon.mgn#ConflictException' and the FIXED message 'Connector with the same name already exists.' plus code 'ConnectorNameAlreadyExists' - the message carries no request-derived value.
Emulator: HTTP 400, __type UninitializedAccountException, message 'Account not initialized', no code member.
Why: connector name uniqueness cannot be observed; a client retrying on 409 instead sees a 400 account error.
Fix: as cause 1 in the CreateConnector handler's gate; the ConflictException branch and its code member must then answer. NOTE: 20261213T142403Z-mgn-createconnector-refuses-a-valid-create-with-409.md owns the SUCCESSFUL-create cluster for CreateConnector, not this duplicate-name refusal.
Traces: mgn-connector-name-and-settings-refusals#task#2 (cluster also covers #task#8).

Cause 7 of 9: StartExport cannot start an inventory export (fixture mgn-inventory-export-to-own-bucket, step task#2).
AWS: Smithy com.amazonaws.mgn#StartExport binds POST /StartExport with success code 202 and output exportTask (ExportTask: exportID, arn, s3Bucket, s3Key, s3BucketOwner, status, progressPercentage, tags); errors ServiceQuotaExceededException (402), UninitializedAccountException (400), ValidationException (400). Recorded behavior: a request naming a bucket the account owns answers 202 with the export task echoing the request's s3Bucket/s3Key/s3BucketOwner and the request's tags.
Emulator: HTTP 400 UninitializedAccountException; no exportTask member at all.
Why: inventory export is unusable - the caller never receives an exportID to poll.
Fix: as cause 1 in the StartExport handler's gate.
Traces: mgn-inventory-export-to-own-bucket#task#2.

Cause 8 of 9: StartImport cannot start an inventory import (fixture mgn-inventory-import-of-own-application-succeeds, step task#4).
AWS: Smithy com.amazonaws.mgn#StartImport binds POST /StartImport with success code 202 and output importTask (importID, arn, s3BucketSource {s3Bucket, s3Key, s3BucketOwner}, creationDateTime, endDateTime, status, progressPercentage, summary, tags); errors ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402), UninitializedAccountException (400), ValidationException (400). Recorded behavior: 202 with the import task echoing the request's s3BucketSource and an empty tags map.
Emulator: HTTP 400 UninitializedAccountException; no importTask.
Why: inventory import is unusable - no importID is minted, so neither the import's progress nor its errors can be read.
Fix: as cause 1 in the StartImport handler's gate.
Traces: mgn-inventory-import-of-own-application-succeeds#task#4.

Cause 9 of 9: CreateRemoteSourceAction answers the gate instead of the modeled SSM-parameter-name ValidationException (fixture mgn-remote-source-action-job-unknown-connector-rejected, step task#2) - same status (400), wrong error.
AWS: Smithy com.amazonaws.mgn#CreateRemoteSourceAction models ValidationException (httpError 400) with members message, reason (ValidationExceptionReason) and fieldList. Recorded behavior: an ssmParameterName not starting with the reserved prefix is refused with __type 'com.amazon.mgn#ValidationException', reason 'FIELD_VALIDATION_FAILED', fieldList [{name: 'ssmParameterName', message: "must start with 'ManagedByAWSApplicationMigrationService-'"}] and message "Invalid SSM parameter name '<ssmParameterName>'. The SSM parameter of a remote source action must have a name that starts with 'ManagedByAWSApplicationMigrationService-'" - everything outside the quoted parameter name is fixed text, the quoted name is the request's ssmParameterName member.
Emulator: HTTP 400 but __type 'com.amazon.mgn#UninitializedAccountException', x-amzn-errortype 'UninitializedAccountException', message 'Account not initialized', no reason and no fieldList.
Why: the status matches by accident, so a client that reads the error code/reason/fieldList to tell the caller WHICH field is wrong gets an account-initialization error instead of field-level validation - the very thing fieldList exists for.
Fix: as cause 1 in the CreateRemoteSourceAction handler's gate, so its reserved-prefix validation (which must run ahead of connector resolution) is reached. NOTE: 20261217T044818Z-mgn-createremotesourceaction-skips-ssm-parameter-validation-then-refuses.md and 20261217T084252Z-mgn-listnetworkmigrationinsights-accepts-an-execution-id-it-does.md describe related CreateRemoteSourceAction faults but own different clusters; this one is net-new.
Traces: mgn-remote-source-action-job-unknown-connector-rejected#task#2 (cluster also covers mgn-remote-source-action-lifecycle#task#8, mgn-remote-source-action-reserved-parameter-and-job-filter#task#2).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator up; 182/428 steps passed, score 42.5%).

1. CreateApplication, mgn-application-archive-and-delete#setup#1: expected 201, got 400. All of $.applicationID, $.arn, $.name, $.description, $.applicationAggregatedStatus ({lastUpdateDateTime, healthStatus HEALTHY, progressStatus NOT_STARTED, totalSourceServers 0}), $.creationDateTime, $.lastModifiedDateTime, $.tags missing. 4 further steps in the cluster.
2. CreateApplication, mgn-application-unarchive-returns-to-active-listing#setup#1: expected 201, got 400. 4 further steps in the cluster.
3. CreateApplication, mgn-application-create-update-archive-delete#task#5: expected 409, got 400. $.message expected 'Application with name <name> already exists', got 'Account not initialized'. $.__type expected 'com.amazon.mgn#ConflictException', got 'com.amazon.mgn#UninitializedAccountException'. $.resourceId (the colliding applicationID) missing. $headers.x-amzn-errortype = 'UninitializedAccountException'.
4. CreateWave, mgn-application-wave-associate-disassociate#setup#1: expected 201, got 400 (2 steps).
5. CreateWave, mgn-wave-archive-and-delete#setup#1: expected 201, got 400; $.waveID, $.arn, $.name, $.description, $.waveAggregatedStatus, $.creationDateTime, $.lastModifiedDateTime, $.tags all missing (2 steps).
6. CreateConnector, mgn-connector-name-and-settings-refusals#task#2: expected 409, got 400. $.message expected 'Connector with the same name already exists.', got 'Account not initialized'. $.code expected 'ConnectorNameAlreadyExists', missing. $.__type expected ConflictException, got UninitializedAccountException (2 steps).
7. StartExport, mgn-inventory-export-to-own-bucket#task#2: expected 202, got 400; $.exportTask missing.
8. StartImport, mgn-inventory-import-of-own-application-succeeds#task#4: expected 202, got 400; $.importTask missing.
9. CreateRemoteSourceAction, mgn-remote-source-action-job-unknown-connector-rejected#task#2: status 400 both sides, but $.message expected "Invalid SSM parameter name '<name>'. The SSM parameter of a remote source action must have a name that starts with 'ManagedByAWSApplicationMigrationService-'", got 'Account not initialized'; $.reason expected 'FIELD_VALIDATION_FAILED', missing; $.fieldList expected [{'name': 'ssmParameterName', 'message': "must start with 'ManagedByAWSApplicationMigrationService-'"}], missing; $.__type expected ValidationException, got UninitializedAccountException (3 steps).

Code: services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/create_application.rs:191 returns crate::state::uninitialized_account() when !store.is_initialized(&account); state.rs:557 (is_initialized), state.rs:638 (initialize_account), state.rs:1883 (account_key), state.rs:2029 (UNINITIALIZED_ACCOUNT_MESSAGE = "Account not initialized"). Every other handler in this bundle carries the same gate.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (or just the fixtures named under Traces).
3. Without calling InitializeService first, POST /CreateApplication with a well-formed name: the emulator answers 400 UninitializedAccountException 'Account not initialized'; the recording answers 201 with the created application.
4. Same for POST /CreateWave, /StartExport, /StartImport and /CreateConnector.
5. Create an application (or connector) and repeat the create under the same name: the recording answers 409 ConflictException naming the colliding resource; the emulator still answers 400 'Account not initialized'.
6. POST /CreateRemoteSourceAction with an ssmParameterName lacking the 'ManagedByAWSApplicationMigrationService-' prefix: the recording answers 400 ValidationException with reason FIELD_VALIDATION_FAILED and a fieldList naming ssmParameterName; the emulator answers 400 UninitializedAccountException.
7. Re-replay all nine fixture#step bindings listed under Traces; all must pass before closing.
