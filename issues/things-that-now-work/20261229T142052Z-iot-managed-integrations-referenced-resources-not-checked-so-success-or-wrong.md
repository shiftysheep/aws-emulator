Issue-Source: trace-sweep-divergence
Issue-Trace: iot-managed-integrations-device-discovery-connector-device-id-list-limit
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-managed-integrations-device-discovery-connector-device-id-list-limit iot-managed-integrations-device-discovery-custom-protocol-detail-charset iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern iot-managed-integrations-managed-thing-capability-report-version-bounds iot-managed-integrations-ota-task-configuration-id-length iot-managed-integrations-provisioning-profile-delete-identifier-charset
Issue-Shape-Id: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Key: iot-managed-integrations|CreateManagedThing|4xx->2xx|$.Message
Issue-Key: iot-managed-integrations|CreateManagedThing|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot-managed-integrations|CreateManagedThing|4xx->2xx|status
Issue-Key: iot-managed-integrations|CreateOtaTask|4xx->4xx|$.Message
Issue-Key: iot-managed-integrations|CreateOtaTask|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot-managed-integrations|CreateOtaTask|4xx->4xx|status
Issue-Key: iot-managed-integrations|DeleteProvisioningProfile|4xx->4xx|$.Message
Issue-Related: 20261229T142052Z-iot-managed-integrations-startdevicediscovery-customprotocoldetail-map-key-and-value-constraints-misreported.md
Issue-Finder-Service: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Commit: 6f4e9afb957c8f1c207157f482517be2c43373b7

# Referenced resources not checked, so success or wrong not-found is returned

> _Note: this issue was identified against the code base at commit `6f4e9afb957c8f1c207157f482517be2c43373b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeviceDiscovery

## Description
This issue bundles FOUR causes sharing one fault: the emulator does not check the resources a request REFERENCES the way AWS does - two references are never checked at all (the request succeeds where AWS returns 404), one lookup runs before the input validation that AWS performs first, and one not-found message names the wrong record. All four must be fixed and re-replayed before closing.

Cause 1 of 4 - StartDeviceDiscovery does not verify ControllerIdentifier refers to an existing managed thing.
AWS: Smithy: StartDeviceDiscovery.ControllerIdentifier -> ManagedThingId; errors include ResourceNotFoundException (httpError 404). When the referenced controller managed thing does not exist, AWS fails the request with HTTP 404, x-amzn-errortype = ResourceNotFoundException and the message "Controller for Managed Thing not found." - that text is entirely fixed (no request or state values interpolated).
Emulator: creates the discovery anyway and answers HTTP 201 with a StartDeviceDiscovery response body; no Message and no x-amzn-errortype.
Why: a client that depends on AWS refusing a discovery against an unknown controller instead receives a discovery id for a resource that references nothing, and its 404 error path is never exercised.
Fix: StartDeviceDiscovery's handler - add the controller-existence precondition against the managed-thing state before creating the discovery, raising ResourceNotFoundException.
Traces: iot-managed-integrations-device-discovery-connector-device-id-list-limit#task#1 (cluster also covers iot-managed-integrations-device-discovery-custom-protocol-detail-charset#task#1 and iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern#task#1).

Cause 2 of 4 - CreateManagedThing does not verify CredentialLockerId refers to an existing credential locker.
AWS: Smithy: CreateManagedThing.CredentialLockerId -> CredentialLockerId (@length 1..64, @pattern ^[a-zA-Z0-9]*$); errors include ResourceNotFoundException (404). When the id names no existing credential locker, AWS returns HTTP 404 with x-amzn-errortype = ResourceNotFoundException and the fixed message "CredentialLockerId in request not found."
Emulator: returns HTTP 201 and creates the managed thing, with no Message and no error type header.
Why: the managed thing is created bound to a non-existent credential locker, so emulator state diverges from anything AWS would allow and the client's 404 handling is untested.
Fix: CreateManagedThing's handler - look up CredentialLockerId in the credential-locker state and raise ResourceNotFoundException before inserting the managed thing.
Traces: iot-managed-integrations-managed-thing-capability-report-version-bounds#task#1.

Cause 3 of 4 - CreateOtaTask resolves TaskConfigurationId before applying the target/query-string requirement.
AWS: Smithy: CreateOtaTask input has optional Target (list) and OtaTargetQueryString plus TaskConfigurationId; errors include ValidationException (400) and ResourceNotFoundException (404). A CreateOtaTask request that supplies neither a target list nor a target query string is rejected with HTTP 400 and the fixed message "Provide at least target list or query string for OTA task" - this input check runs BEFORE any lookup of TaskConfigurationId, so it is the error returned even when the configuration id also does not exist.
Emulator: skips that check, looks the configuration up first, and returns HTTP 404 with x-amzn-errortype = ResourceNotFoundException and "OTA task configuration not found for id: <id>" (the id echoed from the request).
Why: the client sees a retriable/not-found class error for what AWS reports as a malformed request, so it may create the missing configuration and retry instead of fixing its input; status, error type and message all diverge.
Fix: CreateOtaTask's input validation - enforce the "at least Target or OtaTargetQueryString" requirement in the validation phase, ahead of the handler's configuration lookup.
Traces: iot-managed-integrations-ota-task-configuration-id-length#task#3.

Cause 4 of 4 - DeleteProvisioningProfile reports the wrong missing record on 404.
AWS: Smithy: DeleteProvisioningProfile.Identifier -> ProvisioningProfileId (@httpLabel, required, @length 1..64, @pattern ^[A-Za-z0-9-_]+$); errors include ResourceNotFoundException (404). For this request AWS returns HTTP 404 with the fixed message "Account configuration record not found" - i.e. it resolves the account configuration record before the profile, and that record's absence, not the profile's, is what it reports. Recorded behavior for the precedence; the message text is fixed with no interpolated values.
Emulator: same 404 but with the message "Provisioning Profile resource not found".
Why: the message tells the client the wrong thing is missing, sending it to create or inspect a provisioning profile when AWS is reporting a missing account configuration record.
Fix: DeleteProvisioningProfile's handler - check the account configuration record first and emit AWS's message for that case, keeping the profile-not-found message for the case where the record exists.
Traces: iot-managed-integrations-provisioning-profile-delete-identifier-charset#task#3.

## Evidence
Replay of simparity-wire-aws-v1, 4 mismatch clusters:

1) StartDeviceDiscovery / iot-managed-integrations-device-discovery-connector-device-id-list-limit#task#1 (cluster: ...-custom-protocol-detail-charset#task#1, ...-custom-protocol-detail-key-pattern#task#1):
   status: expected 404, got 201
   $.Message: expected "Controller for Managed Thing not found.", got None
   $headers.x-amzn-errortype: expected present, got None

2) CreateManagedThing / iot-managed-integrations-managed-thing-capability-report-version-bounds#task#1:
   status: expected 404, got 201
   $.Message: expected "CredentialLockerId in request not found.", got None
   $headers.x-amzn-errortype: expected present, got None

3) CreateOtaTask / iot-managed-integrations-ota-task-configuration-id-length#task#3:
   status: expected 400, got 404
   $.Message: expected "Provide at least target list or query string for OTA task", got "OTA task configuration not found for id: <64-char id echoed from the request>"
   $headers.x-amzn-errortype: expected ValidationException-class (shaped), got "ResourceNotFoundException"

4) DeleteProvisioningProfile / iot-managed-integrations-provisioning-profile-delete-identifier-charset#task#3:
   status 404 vs 404
   $.Message: expected "Account configuration record not found", got "Provisioning Profile resource not found"

Model cross-check (smithy_query operation): all four operations model ResourceNotFoundException httpError 404 and ValidationException httpError 400.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the booted emulator.
2. Cause 1: POST /device-discoveries with ControllerIdentifier set to an id no managed thing has; expect 404 ResourceNotFoundException "Controller for Managed Thing not found." as recorded at iot-managed-integrations-device-discovery-connector-device-id-list-limit#task#1, observe 201.
3. Cause 2: POST /managed-things with CredentialLockerId naming no existing credential locker; expect 404 "CredentialLockerId in request not found." as recorded at iot-managed-integrations-managed-thing-capability-report-version-bounds#task#1, observe 201.
4. Cause 3: POST /ota-tasks with S3Url and OtaType set, TaskConfigurationId naming a non-existent configuration, and NEITHER Target nor OtaTargetQueryString; expect 400 "Provide at least target list or query string for OTA task" as recorded at iot-managed-integrations-ota-task-configuration-id-length#task#3, observe 404 ResourceNotFoundException.
5. Cause 4: DELETE /provisioning-profiles/{Identifier} for the identifier used at iot-managed-integrations-provisioning-profile-delete-identifier-charset#task#3; expect 404 "Account configuration record not found", observe "Provisioning Profile resource not found".
