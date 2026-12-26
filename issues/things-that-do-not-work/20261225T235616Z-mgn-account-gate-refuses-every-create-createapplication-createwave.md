Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-archive-and-delete
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-archive-and-delete mgn-application-create-update-archive-delete mgn-associate-source-servers-unknown-server-rejected mgn-disassociate-source-servers-unknown-server-rejected mgn-inventory-import-of-own-application-succeeds mgn-application-unarchive-returns-to-active-listing mgn-application-wave-associate-disassociate mgn-list-applications-archive-filter-and-paging mgn-source-servers-of-new-application-none mgn-connector-lifecycle mgn-connector-list-by-id-filter mgn-connector-name-and-settings-refusals mgn-wave-archive-and-delete mgn-wave-archive-unarchive-lifecycle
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
Issue-Key: mgn|CreateConnector|2xx->4xx|$.arn
Issue-Key: mgn|CreateConnector|2xx->4xx|$.connectorID
Issue-Key: mgn|CreateConnector|2xx->4xx|$.name
Issue-Key: mgn|CreateConnector|2xx->4xx|$.ssmCommandConfig
Issue-Key: mgn|CreateConnector|2xx->4xx|$.ssmInstanceID
Issue-Key: mgn|CreateConnector|2xx->4xx|$.tags
Issue-Key: mgn|CreateConnector|2xx->4xx|status
Issue-Key: mgn|CreateConnector|4xx->4xx|$.__type
Issue-Key: mgn|CreateConnector|4xx->4xx|$.code
Issue-Key: mgn|CreateConnector|4xx->4xx|$.message
Issue-Key: mgn|CreateConnector|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|CreateConnector|4xx->4xx|status
Issue-Key: mgn|CreateWave|2xx->4xx|$.arn
Issue-Key: mgn|CreateWave|2xx->4xx|$.creationDateTime
Issue-Key: mgn|CreateWave|2xx->4xx|$.description
Issue-Key: mgn|CreateWave|2xx->4xx|$.lastModifiedDateTime
Issue-Key: mgn|CreateWave|2xx->4xx|$.name
Issue-Key: mgn|CreateWave|2xx->4xx|$.tags
Issue-Key: mgn|CreateWave|2xx->4xx|$.waveAggregatedStatus
Issue-Key: mgn|CreateWave|2xx->4xx|$.waveID
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: d1e4956fb903b21e31c4afc405d73ca9bf04196f

# mgn account gate refuses every create: CreateApplication, CreateWave, CreateConnector

> _Note: this issue was identified against the code base at commit `d1e4956fb903b21e31c4afc405d73ca9bf04196f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
This bundle carries SEVEN causes, all of them the same mechanism on the mgn resource-creation surface: every handler evaluates the account-initialization flag as its first act and answers HTTP 400 `UninitializedAccountException` with the message "Account not initialized" before running any of its own logic, so no application, wave, connector or their conflict branches are ever reachable. Nothing on the replayed request path records the served account as onboarded, so the gate is unpassable. `UninitializedAccountException` IS modelled (errorKind client, httpError 400) on all three creates, but it is the answer ONLY for an account Application Migration Service has never been initialized in; in the recorded traces the account in use is initialized and the creates succeed. Open issue 20261222T081535Z-mgn-reopens-mgn-account-initialization-gate-refuses-the-served--r2.md describes the same gate on a DIFFERENT set of operations (its causes are CreateApplication-via-behavioral-check, PutSourceServerAction, ListRemoteSourceActions, DescribeSourceServers, DescribeJobs, UpdateSourceServerReplicationType) and open issue 20261219T192130Z-mgn-answers-uninitializedaccountexception-where-the-recorded-service-answers.md covers the 404-ResourceNotFoundException clusters; neither carries the wire clusters below, which the replay reports as unowned.

Cause 1 of 7: CreateApplication does not create an application.
AWS: Smithy: CreateApplication POST /CreateApplication, success code 201, output shape Application — `applicationID` (ApplicationID, length 21, pattern ^app-[0-9a-zA-Z]{17}$), `arn` (ARN, length 20..2048), `name`, `description`, `applicationAggregatedStatus` (healthStatus/progressStatus/totalSourceServers/lastUpdateDateTime), `creationDateTime` and `lastModifiedDateTime` (ISO8601DatetimeString) and `tags`; errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400). The recording shows a well-formed create answered 201 with that whole body, echoing the request's `name`, `description` and `tags` and reporting a freshly created application with healthStatus HEALTHY, progressStatus NOT_STARTED and totalSourceServers 0.
Emulator: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, header x-amzn-errortype UninitializedAccountException, `message` "Account not initialized"; the entire 201 body is absent.
Why: a client cannot create an application at all, so every downstream flow that needs one (archive, unarchive, update, wave association, inventory import of an owned application, source-server listing) is dead on the first call.
Fix: the service's state (the account-initialization flag) and the gate CreateApplication's handler consults before its own logic.
Traces: mgn-application-archive-and-delete#setup#1 (cluster also covers mgn-application-create-update-archive-delete#task#1, mgn-associate-source-servers-unknown-server-rejected#task#1, mgn-disassociate-source-servers-unknown-server-rejected#task#1, mgn-inventory-import-of-own-application-succeeds#task#2); services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs and src/ops/create_application.rs.

Cause 2 of 7: CreateApplication's duplicate-name conflict is masked.
AWS: Smithy: CreateApplication error ConflictException, errorKind client, httpError 409. Recorded behavior: creating a second application whose `name` equals an existing application's name answers HTTP 409 ConflictException with `__type` com.amazon.mgn#ConflictException and the message template "Application with name <name> already exists" — "Application with name " and " already exists" are the fixed text and <name> is the `name` member taken verbatim from the request; the payload also carries `resourceId` set to the colliding application's id from the emulator's own state (the recording's SIM2REAL-PROBE-MGN-APP-...-RENAMED and its app id are that run's values, not part of the template).
Emulator: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, x-amzn-errortype UninitializedAccountException, `message` "Account not initialized", and no `resourceId`.
Why: a client that relies on the 409 to detect a name collision (and on `resourceId` to find the existing application) sees a service-level refusal instead and cannot tell a name clash from an un-onboarded account.
Fix: CreateApplication's handler — the name-uniqueness check against the application store, and the ConflictException serializer that must emit `resourceId` — plus the shared account gate ahead of it.
Traces: mgn-application-create-update-archive-delete#task#5.

Cause 3 of 7: the same CreateApplication refusal blocks the unarchive/listing and source-server flows (status-only cluster).
AWS: Smithy: CreateApplication success code 201 as above; the recording expects 201 for each setup create that seeds an archive-filter listing, a wave association or an empty source-server listing.
Emulator: HTTP 400 UninitializedAccountException on each of them.
Why: the archive filter, the paging over applications, and the "new application has no source servers" read can never be set up, so those behaviors are entirely unobservable.
Fix: same gate; CreateApplication's handler.
Traces: mgn-application-unarchive-returns-to-active-listing#setup#1 (cluster also covers mgn-application-wave-associate-disassociate#setup#3, mgn-list-applications-archive-filter-and-paging#setup#1 and #setup#2, mgn-source-servers-of-new-application-none#setup#1).

Cause 4 of 7: CreateWave does not create a wave (status-only cluster).
AWS: Smithy: CreateWave POST /CreateWave, success code 201, output shape Wave (`waveID` length 22 pattern ^wave-[0-9a-zA-Z]{17}$, `arn`, `name`, `description`, `waveAggregatedStatus`, `creationDateTime`, `lastModifiedDateTime`, `tags`); errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400). The recording answers 201 for a well-formed create.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized".
Why: no wave exists, so application↔wave association and disassociation cannot be exercised at all.
Fix: CreateWave's handler and the shared account gate.
Traces: mgn-application-wave-associate-disassociate#setup#1 (cluster also covers #setup#2).

Cause 5 of 7: CreateWave's full 201 body is never produced.
AWS: Smithy as in cause 4. Recorded 201 body echoes the request `name`, `description` and `tags` and reports `waveAggregatedStatus` with healthStatus HEALTHY, progressStatus NOT_STARTED and totalApplications 0, plus a generated `waveID`/`arn` and both ISO-8601 timestamps.
Emulator: HTTP 400 UninitializedAccountException; `waveID`, `arn`, `name`, `description`, `waveAggregatedStatus`, `creationDateTime`, `lastModifiedDateTime` and `tags` are all absent.
Why: the wave archive/delete lifecycle has nothing to operate on and a client cannot learn the id of the wave it just asked for.
Fix: CreateWave's handler and serializer, behind the same gate.
Traces: mgn-wave-archive-and-delete#setup#1 (cluster also covers mgn-wave-archive-unarchive-lifecycle#task#1).

Cause 6 of 7: CreateConnector does not create a connector.
AWS: Smithy: CreateConnector POST /CreateConnector, success code 201, output shape Connector — `connectorID` (length 27, pattern ^connector-[0-9a-zA-Z]{17}$), `name`, `ssmInstanceID` (pattern (^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)), `arn`, `tags`, `ssmCommandConfig`; errors UninitializedAccountException(400), ValidationException(400). The recorded 201 echoes the request's `name`, `ssmInstanceID` and `tags` and reports `ssmCommandConfig` with s3OutputEnabled and cloudWatchOutputEnabled defaulted to false when the request omits them.
Emulator: HTTP 400 UninitializedAccountException "Account not initialized"; none of those members is emitted.
Why: the connector lifecycle, the list-by-id filter and every connector-scoped remote-source-action job are unreachable.
Fix: CreateConnector's handler (including the ssmCommandConfig defaulting) and the shared account gate.
Traces: mgn-connector-lifecycle#task#1 (cluster also covers mgn-connector-list-by-id-filter#setup#1, mgn-connector-name-and-settings-refusals#task#1, #task#3, #task#9).

Cause 7 of 7: CreateConnector's duplicate-name conflict is masked.
AWS: Smithy: CreateConnector models UninitializedAccountException(400) and ValidationException(400); the recorded name collision is answered as HTTP 409 with `__type` com.amazon.mgn#ConflictException, `code` "ConnectorNameAlreadyExists" and the message "Connector with the same name already exists." — that text is entirely fixed, with no variable part.
Emulator: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, x-amzn-errortype UninitializedAccountException, `message` "Account not initialized", and no `code` member at all.
Why: a client cannot detect that a connector name is taken; both the 409 status and the `code` discriminator AWS uses to name the conflict are unobservable.
Fix: CreateConnector's handler (name-uniqueness check) and its ConflictException serializer, which must emit `code`, behind the shared gate.
Traces: mgn-connector-name-and-settings-refusals#task#2 (cluster also covers #task#8).

## Evidence
All seven causes share one observed response: HTTP 400 with body {"message": "Account not initialized", "__type": "com.amazon.mgn#UninitializedAccountException"} and header x-amzn-errortype: UninitializedAccountException.

Cause 1 — Expected: HTTP 201 with applicationID (^app-[0-9a-zA-Z]{17}$), arn, name and description echoed from the request, applicationAggregatedStatus {healthStatus: HEALTHY, progressStatus: NOT_STARTED, totalSourceServers: 0}, creationDateTime, lastModifiedDateTime, tags echoed. Actual: HTTP 400 UninitializedAccountException, empty of all those members. (mgn-application-archive-and-delete#setup#1)
Cause 2 — Expected: HTTP 409, __type com.amazon.mgn#ConflictException, message "Application with name <name> already exists", resourceId = the existing application's id. Actual: HTTP 400, __type com.amazon.mgn#UninitializedAccountException, message "Account not initialized", resourceId missing. (mgn-application-create-update-archive-delete#task#5)
Cause 3 — Expected: HTTP 201. Actual: HTTP 400. (mgn-application-unarchive-returns-to-active-listing#setup#1 and 4 further steps)
Cause 4 — Expected: HTTP 201. Actual: HTTP 400. (mgn-application-wave-associate-disassociate#setup#1, #setup#2)
Cause 5 — Expected: HTTP 201 with waveID (^wave-[0-9a-zA-Z]{17}$), arn, name, description, waveAggregatedStatus {healthStatus: HEALTHY, progressStatus: NOT_STARTED, totalApplications: 0}, creationDateTime, lastModifiedDateTime, tags. Actual: HTTP 400, all missing. (mgn-wave-archive-and-delete#setup#1)
Cause 6 — Expected: HTTP 201 with connectorID (^connector-[0-9a-zA-Z]{17}$), name, ssmInstanceID echoed, arn, tags, ssmCommandConfig {s3OutputEnabled: false, cloudWatchOutputEnabled: false}. Actual: HTTP 400, all missing. (mgn-connector-lifecycle#task#1)
Cause 7 — Expected: HTTP 409, __type com.amazon.mgn#ConflictException, code "ConnectorNameAlreadyExists", message "Connector with the same name already exists.". Actual: HTTP 400, __type com.amazon.mgn#UninitializedAccountException, message "Account not initialized", code missing. (mgn-connector-name-and-settings-refusals#task#2, #task#8)

Mechanism: the account-initialization flag in services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs is set only by InitializeService, and each create handler under services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/ consults it first; the replayed fixtures use an already-initialized account and never call InitializeService, so the flag is never set.

## Steps to Reproduce
Against the emulator, without calling InitializeService first (the recorded account is already initialized):
1. mgn CreateApplication(name="<any valid name>", description="archive candidate", tags={"sim2real":"probe"}) -> observe HTTP 400 UninitializedAccountException "Account not initialized" instead of HTTP 201 with applicationID/arn/applicationAggregatedStatus. [cause 1; fixture mgn-application-archive-and-delete step setup#1]
2. Create an application, then CreateApplication again with the SAME name -> observe the same 400 instead of HTTP 409 ConflictException "Application with name <name> already exists" carrying resourceId. [cause 2; mgn-application-create-update-archive-delete#task#5]
3. Repeat step 1 for the unarchive/listing and source-server setups -> same 400 instead of 201. [cause 3; mgn-application-unarchive-returns-to-active-listing#setup#1]
4. mgn CreateWave(name="<any valid name>") -> HTTP 400 instead of HTTP 201. [cause 4; mgn-application-wave-associate-disassociate#setup#1]
5. Same CreateWave, inspecting the body -> waveID/arn/waveAggregatedStatus/timestamps/tags all absent. [cause 5; mgn-wave-archive-and-delete#setup#1]
6. mgn CreateConnector(name="<[A-Za-z0-9_-]+>", ssmInstanceID="mi-<17 alnum>", tags={...}) -> HTTP 400 instead of HTTP 201 with connectorID/arn/ssmCommandConfig. [cause 6; mgn-connector-lifecycle#task#1]
7. Create a connector, then CreateConnector again with the SAME name -> HTTP 400 instead of HTTP 409 ConflictException with code "ConnectorNameAlreadyExists" and message "Connector with the same name already exists.". [cause 7; mgn-connector-name-and-settings-refusals#task#2]
