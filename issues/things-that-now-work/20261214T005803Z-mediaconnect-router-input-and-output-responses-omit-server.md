Issue-Source: trace-sweep-divergence
Issue-Trace: mediaconnect-endpoint-registry-connect-disconnect
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediaconnect-endpoint-registry-connect-disconnect mediaconnect-router-output-batch-get mediaconnect-router-input-name-filtered-listing mediaconnect-router-output-stop-while-standby
Issue-Shape-Id: com.amazonaws.mediaconnect#MediaConnect
Issue-Key: mediaconnect|CreateRouterOutput|2xx->2xx|$.routerOutput.configuration.sourceEndpoint.destinationTransitEncryptionType
Issue-Key: mediaconnect|CreateRouterOutput|2xx->2xx|$.routerOutput.createdAt
Issue-Key: mediaconnect|CreateRouterOutput|2xx->2xx|$.routerOutput.updatedAt
Issue-Key: mediaconnect|CreateRouterInput|2xx->2xx|$.routerInput.configuration.destinationEndpoint.sourceTransitDecryptionType
Issue-Key: mediaconnect|CreateRouterInput|2xx->2xx|$.routerInput.contentQualityAnalysisConfiguration.contentLevel.blackFrames
Issue-Key: mediaconnect|CreateRouterInput|2xx->2xx|$.routerInput.contentQualityAnalysisConfiguration.contentLevel.frozenFrames
Issue-Key: mediaconnect|CreateRouterInput|2xx->2xx|$.routerInput.contentQualityAnalysisConfiguration.contentLevel.silentAudio
Issue-Key: mediaconnect|CreateRouterInput|2xx->2xx|$.routerInput.createdAt
Issue-Key: mediaconnect|CreateRouterInput|2xx->2xx|$.routerInput.ipAddress
Issue-Key: mediaconnect|CreateRouterInput|2xx->2xx|$.routerInput.maximumRoutedOutputs
Issue-Key: mediaconnect|CreateRouterInput|2xx->2xx|$.routerInput.updatedAt
Issue-Key: mediaconnect|GetRouterOutput|2xx->2xx|$.routerOutput.configuration.sourceEndpoint.destinationTransitEncryptionType
Issue-Key: mediaconnect|GetRouterOutput|2xx->2xx|$.routerOutput.createdAt
Issue-Key: mediaconnect|GetRouterOutput|2xx->2xx|$.routerOutput.updatedAt
Issue-Key: mediaconnect|CreateRouterInput|2xx->2xx|$.routerInput.configuration.standard.protocolConfiguration.rtp.forwardErrorCorrection
Issue-Key: mediaconnect|GetRouterInput|2xx->2xx|$.routerInput.configuration.standard.protocolConfiguration.rtp.forwardErrorCorrection
Issue-Key: mediaconnect|GetRouterInput|2xx->2xx|$.routerInput.contentQualityAnalysisConfiguration.contentLevel.blackFrames
Issue-Key: mediaconnect|GetRouterInput|2xx->2xx|$.routerInput.contentQualityAnalysisConfiguration.contentLevel.frozenFrames
Issue-Key: mediaconnect|GetRouterInput|2xx->2xx|$.routerInput.contentQualityAnalysisConfiguration.contentLevel.silentAudio
Issue-Key: mediaconnect|GetRouterInput|2xx->2xx|$.routerInput.createdAt
Issue-Key: mediaconnect|GetRouterInput|2xx->2xx|$.routerInput.maximumRoutedOutputs
Issue-Key: mediaconnect|GetRouterInput|2xx->2xx|$.routerInput.updatedAt
Issue-Key: mediaconnect|BatchGetRouterOutput|2xx->2xx|$.routerOutputs[*].configuration.sourceEndpoint.destinationTransitEncryptionType
Issue-Key: mediaconnect|BatchGetRouterOutput|2xx->2xx|$.routerOutputs[*].createdAt
Issue-Key: mediaconnect|BatchGetRouterOutput|2xx->2xx|$.routerOutputs[*].updatedAt
Issue-Key: mediaconnect|GetRouterOutput|2xx->2xx|$.routerOutput.configuration.standard.protocolConfiguration.rtp.forwardErrorCorrection
Issue-Finder-Service: com.amazonaws.mediaconnect#MediaConnect
Issue-Trace-Services: com.amazonaws.mediaconnect#MediaConnect
Issue-Commit: c4902906fab6c184bef3dcc28153e11bd2a8533d

# mediaconnect: router input and output responses omit server-applied configuration defaults

> _Note: this issue was identified against the code base at commit `c4902906fab6c184bef3dcc28153e11bd2a8533d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRouterOutput

## Description
7 causes. When a router input or router output is created without explicitly setting certain optional configuration members, AWS fills them in with server-applied defaults and echoes them back; the emulator leaves them null, both on the create response and on every later read of the same resource. Affected members: the transit encryption/decryption type on endpoint-backed router configurations, the RTP forward-error-correction state on standard configurations, the content-quality-analysis feature settings and maximumRoutedOutputs on router inputs, and the router input's ipAddress.

Shared statement of the fault --
AWS: the members are modeled as optional with no @default, so this is recorded behavior only; the recordings show AWS resolving each one at create time and returning it on every projection of the resource:
  * `routerOutput.configuration.sourceEndpoint.destinationTransitEncryptionType` -> AUTOMATIC (Smithy: com.amazonaws.mediaconnect#SourceEndpointRouterOutputConfiguration$DestinationTransitEncryptionType, enum EndpointEncryptionType, documented AUTOMATIC = "MediaConnect determines the encryption key when the endpoint connects").
  * `routerInput.configuration.destinationEndpoint.sourceTransitDecryptionType` -> AUTOMATIC (#DestinationEndpointRouterInputConfiguration$SourceTransitDecryptionType, same enum, same AUTOMATIC semantics).
  * `configuration.standard.protocolConfiguration.rtp.forwardErrorCorrection` -> DISABLED (#RtpRouterInputConfiguration$ForwardErrorCorrection and #RtpRouterOutputConfiguration$ForwardErrorCorrection, enum ForwardErrorCorrectionState).
  * `routerInput.contentQualityAnalysisConfiguration.contentLevel.blackFrames` / `.frozenFrames` / `.silentAudio` -> each `{"state": "DISABLED", "thresholdSeconds": 30}` (#RouterContentQualityAnalysisConfiguration is a union whose `contentLevel` member targets #ContentQualityAnalysisFeatureConfiguration with BlackFrames/FrozenFrames/SilentAudio; RouterInput$ContentQualityAnalysisConfiguration is @required). The off-by-default state and the 30-second threshold are the recorded service defaults, not request values.
  * `routerInput.maximumRoutedOutputs` -> 10 (#RouterInput$MaximumRoutedOutputs, "The maximum number of outputs that can be simultaneously routed to this input") — a service quota default, not an echo of the request.
  * `routerInput.ipAddress` -> present (#RouterInput$IpAddress, "The IP address of the router input"); the specific address is environment-specific, its presence is the requirement.
Emulator: each of those members comes back absent/None. The emulator echoes only what the request set and applies no server-side defaulting, so a created router input or output is returned under-populated and stays that way on Get/BatchGet.
Why: a client reads the create response (or a later Get) to learn the effective configuration it did not specify. Against the emulator it sees null for the encryption type and so cannot tell whether transit encryption is automatic, null for forwardErrorCorrection and so cannot tell whether FEC is on, null for the content-quality thresholds it is supposed to display or diff, and null for maximumRoutedOutputs and so cannot pre-check its own routing fan-out against the limit. Round-tripping such a response back into an update, or diffing it against desired state (CloudFormation/Terraform-style convergence loops), produces spurious drift on every poll.
Fix: the CreateRouterInput / CreateRouterOutput handlers and the router input/output state record — apply the service defaults at create time and persist them, so the create response and all read paths return the same resolved configuration. Defaulting at serialization time only would still leave the stored state wrong.

Cause 1 of 7: CreateRouterOutput — `$.routerOutput.configuration.sourceEndpoint.destinationTransitEncryptionType` absent where AUTOMATIC is recorded. Fixture mediaconnect-endpoint-registry-connect-disconnect, step setup#1.
Cause 2 of 7: CreateRouterInput (endpoint-backed configuration) — `$.routerInput.configuration.destinationEndpoint.sourceTransitDecryptionType` absent (AUTOMATIC recorded), plus `$.routerInput.contentQualityAnalysisConfiguration.contentLevel.blackFrames` / `.frozenFrames` / `.silentAudio` absent ({state: DISABLED, thresholdSeconds: 30} recorded), `$.routerInput.maximumRoutedOutputs` absent (10 recorded) and `$.routerInput.ipAddress` absent. Fixture mediaconnect-endpoint-registry-connect-disconnect, step setup#2.
Cause 3 of 7: GetRouterOutput — the read-back of the cause-1 resource still omits `destinationTransitEncryptionType`, confirming the gap is in stored state, not only in the create serializer. Fixture mediaconnect-endpoint-registry-connect-disconnect, step task#9.
Cause 4 of 7: CreateRouterInput (standard RTP configuration) — `$.routerInput.configuration.standard.protocolConfiguration.rtp.forwardErrorCorrection` absent (DISABLED recorded), plus the same contentLevel/maximumRoutedOutputs omissions. Fixture mediaconnect-router-input-name-filtered-listing, step task#3.
Cause 5 of 7: GetRouterInput — read-back of the cause-4 resource repeats every one of those omissions. Fixture mediaconnect-router-input-name-filtered-listing, step task#4.
Cause 6 of 7: BatchGetRouterOutput — the batch projection omits `$.routerOutputs[0].configuration.sourceEndpoint.destinationTransitEncryptionType`. Fixture mediaconnect-router-output-batch-get, step task#3.
Cause 7 of 7: GetRouterOutput for a standard-RTP output — `$.routerOutput.configuration.standard.protocolConfiguration.rtp.forwardErrorCorrection` absent where DISABLED is recorded. Fixture mediaconnect-router-output-stop-while-standby, step task#6.

Note: these clusters also report createdAt/updatedAt as epoch numbers; that encoding defect is filed separately as the mediaconnect timestamp-serialization issue and is not a cause of this one. The open issue "mediaconnect: 2 causes — union-typed Configuration input is rejected before the handler" concerns rejection of union-typed Configuration INPUT, not the absence of defaults in an accepted resource's output, so it does not cover these causes.

## Evidence
Replay of trace set simparity-wire-aws-v1, 7 clusters, all verdict=mismatch with expected_status == actual_status:

- CreateRouterOutput, mediaconnect-endpoint-registry-connect-disconnect#setup#1, 201->201: `$.routerOutput.configuration.sourceEndpoint.destinationTransitEncryptionType: missing (expected 'AUTOMATIC', got None)`
- CreateRouterInput, mediaconnect-endpoint-registry-connect-disconnect#setup#2, 201->201: `contentQualityAnalysisConfiguration.contentLevel.blackFrames: missing (expected {'state': 'DISABLED', 'thresholdSeconds': 30}, got None)`; same for `.frozenFrames` and `.silentAudio`; `$.routerInput.ipAddress: missing`; `$.routerInput.maximumRoutedOutputs: missing (expected 10, got None)`; `$.routerInput.configuration.destinationEndpoint.sourceTransitDecryptionType: missing (expected 'AUTOMATIC', got None)`
- GetRouterOutput, mediaconnect-endpoint-registry-connect-disconnect#task#9, 200->200: `$.routerOutput.configuration.sourceEndpoint.destinationTransitEncryptionType: missing (expected 'AUTOMATIC', got None)`
- CreateRouterInput, mediaconnect-router-input-name-filtered-listing#task#3, 201->201: the three contentLevel features missing; `maximumRoutedOutputs: missing (expected 10)`; `$.routerInput.configuration.standard.protocolConfiguration.rtp.forwardErrorCorrection: missing (expected 'DISABLED', got None)`
- GetRouterInput, mediaconnect-router-input-name-filtered-listing#task#4, 200->200: identical omission set on the read-back
- BatchGetRouterOutput, mediaconnect-router-output-batch-get#task#3, 200->200: `$.routerOutputs[0].configuration.sourceEndpoint.destinationTransitEncryptionType: missing (expected 'AUTOMATIC', got None)`
- GetRouterOutput, mediaconnect-router-output-stop-while-standby#task#6, 200->200: `$.routerOutput.configuration.standard.protocolConfiguration.rtp.forwardErrorCorrection: missing (expected 'DISABLED', got None)`

Expected: the server-applied defaults above are present on the create response and on every subsequent read (AUTOMATIC transit encryption/decryption type, DISABLED RTP forward error correction, DISABLED/30s content-quality features, maximumRoutedOutputs 10, a populated ipAddress).
Actual: every one of those members is absent from the emulator's response.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture mediaconnect-endpoint-registry-connect-disconnect step setup#1 (CreateRouterOutput) and inspect `$.routerOutput.configuration.sourceEndpoint` in the 201 body: `destinationTransitEncryptionType` is absent.
4. Replay step setup#2 (CreateRouterInput) of the same fixture: `sourceTransitDecryptionType`, the three `contentQualityAnalysisConfiguration.contentLevel` features, `maximumRoutedOutputs` and `ipAddress` are all absent.
5. Replay step task#9 (GetRouterOutput) of that fixture to confirm the read-back is equally under-populated.
6. Replay mediaconnect-router-input-name-filtered-listing steps task#3 / task#4 (CreateRouterInput / GetRouterInput) for the standard-RTP variant, mediaconnect-router-output-batch-get step task#3 (BatchGetRouterOutput) and mediaconnect-router-output-stop-while-standby step task#6 (GetRouterOutput) for the remaining projections.
