Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-network-migration-definition-partial-update-preserves-other-fields
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-network-migration-definition-partial-update-preserves-other-fields mgn-remote-source-action-paging
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|UpdateNetworkMigrationDefinition|2xx->2xx|$.targetDeployment
Issue-Key: mgn|GetNetworkMigrationDefinition|2xx->2xx|$.targetDeployment
Issue-Key: mgn|ListRemoteSourceActions|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-de96089ee356c7880"].timeoutSeconds
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 8821d1e55df33edfcd3687875b0d60031b7ba5f2

# mgn drops persisted optional fields from responses (targetDeployment, timeoutSeconds)

> _Note: this issue was identified against the code base at commit `8821d1e55df33edfcd3687875b0d60031b7ba5f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateNetworkMigrationDefinition

## Description
Three net-new causes, all the same class of defect: an optional member that the resource holds is not carried back out of mgn's state into the response, so a field a client set earlier reads back as absent. No open mgn issue owns these clusters; 20261217T044818Z-mgn-createremotesourceaction-skips-ssm-parameter-validation-then-refuses.md describes the same timeoutSeconds loss but keys its ListRemoteSourceActions evidence to a different listed action (a different arn), so cause 3 below is NOT covered by it and must be closed here as well.

Cause 1 of 3 - UpdateNetworkMigrationDefinition loses targetDeployment on a partial update (fixture mgn-network-migration-definition-partial-update-preserves-other-fields, step task#4).
AWS: Smithy: UpdateNetworkMigrationDefinition takes UpdateNetworkMigrationDefinitionRequest whose members other than networkMigrationDefinitionID are all OPTIONAL, and returns the NetworkMigrationDefinition shape, whose member targetDeployment targets TargetDeployment (enum SINGLE_ACCOUNT | MULTI_ACCOUNT); http code 200. A member omitted from the update request is therefore left as it is, and the 200 response is the full definition including targetDeployment. Recorded behavior: an update that does not mention targetDeployment answers 200 with targetDeployment still set to the value the definition was created with.
Emulator: answers 200 but omits targetDeployment from the body entirely.
Why: a client that round-trips the update response (reads the definition back to confirm its settings, or feeds the response into a later update) sees the deployment mode as unset and can silently change or re-send a definition without it; the partial-update contract (untouched members are preserved) appears violated.
Fix: UpdateNetworkMigrationDefinition's handler/state merge must preserve members absent from the request and its serializer must emit targetDeployment whenever the stored definition has one.

Cause 2 of 3 - GetNetworkMigrationDefinition does not return targetDeployment either (same fixture, step task#5).
AWS: Smithy: GetNetworkMigrationDefinition is @readonly, http code 200, output shape NetworkMigrationDefinition with member targetDeployment (TargetDeployment). Recorded behavior: the read-back of the definition reports the same targetDeployment the definition carries.
Emulator: answers 200 with targetDeployment missing.
Why: the authoritative read of the resource does not report its deployment mode, so a client cannot discover whether a definition is single- or multi-account. Whether the field was lost on write (cause 1) or only on read, both paths are wrong as observed.
Fix: whichever of the network-migration-definition state record or the GetNetworkMigrationDefinition serializer loses the member - the field must survive create/update and be serialized on read.

Cause 3 of 3 - ListRemoteSourceActions omits timeoutSeconds for a listed action (fixture mgn-remote-source-action-paging, step task#5).
AWS: Smithy: ListRemoteSourceActions is @readonly, http code 200, and its items are RemoteSourceActionsList entries carrying timeoutSeconds (RemoteSourceActionTimeoutSeconds, @range 60..5400). Recorded behavior: the listed entry for an action created with a timeout reports exactly that timeout.
Emulator: status 200 matches, but the item selected by its arn carries no timeoutSeconds member.
Why: the listing cannot be used to read remote-source-action configuration - every action looks as though it has no timeout, so a client paging actions to audit or re-apply timeouts loses the setting.
Fix: whichever of the remote-source-action state write or the ListRemoteSourceActions serializer loses the field; both the create response and the listing must carry it.

Traces: mgn-network-migration-definition-partial-update-preserves-other-fields#task#4 and #task#5; mgn-remote-source-action-paging#task#5.

## Evidence
Cause 1 - UpdateNetworkMigrationDefinition, mgn-network-migration-definition-partial-update-preserves-other-fields#task#4: status 200 matches; $.targetDeployment missing (expected 'SINGLE_ACCOUNT', got absent).
Cause 2 - GetNetworkMigrationDefinition, mgn-network-migration-definition-partial-update-preserves-other-fields#task#5: status 200 matches; $.targetDeployment missing (expected 'SINGLE_ACCOUNT', got absent).
Cause 3 - ListRemoteSourceActions, mgn-remote-source-action-paging#task#5: status 200 matches; $.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-de96089ee356c7880"].timeoutSeconds missing (expected 1800, got absent).
(The enum value SINGLE_ACCOUNT, the arn and the number 1800 are this recording's request/state values; the requirement is that whatever value the request set is the value the response reports, not these literals.)

## Steps to Reproduce
1. Create a network migration definition with targetDeployment set, then POST /network-migration/UpdateNetworkMigrationDefinition with only networkMigrationDefinitionID plus one other field (fixture mgn-network-migration-definition-partial-update-preserves-other-fields, step task#4) - the 200 body has no targetDeployment.
2. POST /network-migration/GetNetworkMigrationDefinition for that definition (same fixture, step task#5) - the 200 body again has no targetDeployment.
3. Create a remote source action with timeoutSeconds set (e.g. 1800) and POST /ListRemoteSourceActions (fixture mgn-remote-source-action-paging, step task#5) - the item for that action has no timeoutSeconds.
