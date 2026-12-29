Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-microvm-error-paths
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-microvm-error-paths
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda|GetMicrovm|4xx->4xx|$.message
Issue-Key: lambda|SuspendMicrovm|4xx->4xx|$.message
Issue-Key: lambda|ResumeMicrovm|4xx->4xx|$.message
Issue-Key: lambda|CreateMicrovmAuthToken|4xx->4xx|$.message
Issue-Key: lambda|CreateMicrovmShellAuthToken|4xx->4xx|$.message
Issue-Key: lambda|TerminateMicrovm|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 828ec297093f83c93e4c484249a94c6234ea0655

# lambda MicroVM 404 ResourceNotFoundException message substitutes a placeholder id for the requested microvmIdentifier

> _Note: this issue was identified against the code base at commit `828ec297093f83c93e4c484249a94c6234ea0655`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovm

## Description
Every MicroVM operation that takes the `microvmIdentifier` HTTP label and resolves it against state returns the correct 404 / ResourceNotFoundException when the MicroVM does not exist, but the error message's variable part is emitted as the literal placeholder text `<invalid-microvm-id>` instead of the identifier that was sent in the request URI. The fixed text of the message (`MicroVM not found: `) is correct; only the interpolated value is wrong, and it is wrong identically on all six operations, so this is ONE defect in how the shared not-found error is constructed — the identifier from the path label is never threaded into the message, and a hardcoded sentinel is formatted in its place.

Message requirement (applies to all six causes): the response body's `message` is `MicroVM not found: <microvmIdentifier>`, where `MicroVM not found: ` is fixed text and `<microvmIdentifier>` is the value of the `{microvmIdentifier}` path label taken verbatim from the request. The id that appears in the recordings (a `sim2real-probe-lambda-microvms-no-such-microvm-...` string) is the probe's generated name filling that slot; it is not part of the requirement. Status 404 and the `ResourceNotFoundException` code are already correct in all six cases and are not what diverges.

Cause 1 of 6: GetMicrovm.
AWS: Smithy (com.amazonaws.lambdamicrovms) GetMicrovm GET /2025-09-09/microvms/{microvmIdentifier}, errors include ResourceNotFoundException @httpError 404 with required member `message`; input member microvmIdentifier is @httpLabel @required, target MicrovmIdentifier @length min 1 max 256 ("The ARN or ID of the MicroVm"). Recorded response: 404 with `message` = `MicroVM not found: ` + the microVM id that was requested.
Emulator: 404 with `message` = `MicroVM not found: <invalid-microvm-id>` — the requested id is replaced by a literal placeholder.
Why: a client that parses or logs the message to report which MicroVM is missing (or that correlates the error back to one of several concurrent lookups) sees a constant sentinel for every id, so the error cannot be attributed to the resource it is about.
Fix: the not-found error construction in the lambdamicrovms MicroVM operation handlers — pass the path label's value into the message template instead of a hardcoded placeholder.
Traces: lambda-microvms-microvm-error-paths#task#2.

Cause 2 of 6: SuspendMicrovm.
AWS: Smithy SuspendMicrovm POST /2025-09-09/microvms/{microvmIdentifier}/suspend, ResourceNotFoundException @httpError 404. Recorded response: 404, `message` = `MicroVM not found: ` + the requested id.
Emulator: 404, `message` = `MicroVM not found: <invalid-microvm-id>`.
Why: same as cause 1 — the error names no resource.
Fix: SuspendMicrovm's handler / shared MicroVM lookup error path.
Traces: lambda-microvms-microvm-error-paths#task#3.

Cause 3 of 6: ResumeMicrovm.
AWS: Smithy ResumeMicrovm POST /2025-09-09/microvms/{microvmIdentifier}/resume, ResourceNotFoundException @httpError 404. Recorded response: 404, `message` = `MicroVM not found: ` + the requested id.
Emulator: 404, `message` = `MicroVM not found: <invalid-microvm-id>`.
Why: same as cause 1.
Fix: ResumeMicrovm's handler / shared MicroVM lookup error path.
Traces: lambda-microvms-microvm-error-paths#task#4.

Cause 4 of 6: CreateMicrovmAuthToken.
AWS: Smithy CreateMicrovmAuthToken POST /2025-09-09/microvms/{microvmIdentifier}/auth-token, ResourceNotFoundException @httpError 404. Recorded response: 404, `message` = `MicroVM not found: ` + the requested id.
Emulator: 404, `message` = `MicroVM not found: <invalid-microvm-id>`.
Why: same as cause 1.
Fix: CreateMicrovmAuthToken's handler / shared MicroVM lookup error path.
Traces: lambda-microvms-microvm-error-paths#task#5.

Cause 5 of 6: CreateMicrovmShellAuthToken.
AWS: Smithy CreateMicrovmShellAuthToken POST /2025-09-09/microvms/{microvmIdentifier}/shell-auth-token, ResourceNotFoundException @httpError 404. Recorded response: 404, `message` = `MicroVM not found: ` + the requested id.
Emulator: 404, `message` = `MicroVM not found: <invalid-microvm-id>`.
Why: same as cause 1.
Fix: CreateMicrovmShellAuthToken's handler / shared MicroVM lookup error path.
Traces: lambda-microvms-microvm-error-paths#task#6.

Cause 6 of 6: TerminateMicrovm.
AWS: Smithy TerminateMicrovm DELETE /2025-09-09/microvms/{microvmIdentifier}, ResourceNotFoundException @httpError 404. Recorded response: 404, `message` = `MicroVM not found: ` + the requested id.
Emulator: 404, `message` = `MicroVM not found: <invalid-microvm-id>`.
Why: same as cause 1.
Fix: TerminateMicrovm's handler / shared MicroVM lookup error path.
Traces: lambda-microvms-microvm-error-paths#task#8.

All six must be closed before this issue is done. Related but NOT covering this: open issue 20261227T135259Z-lambda-microvms-over-length-path-label-400-refusals.md concerns 400 ValidationException message text for over-length path labels on other resources, not the 404 not-found message for MicroVMs.

## Evidence
Replay of fixture lambda-microvms-microvm-error-paths (trace set simparity-wire-aws-v1), 6 mismatch clusters, all on $.message, all with expected_status 404 == actual_status 404:
- task#2 GetMicrovm: expected $.message 'MicroVM not found: <the requested microVM id>' (recorded: 'MicroVM not found: sim2real-probe-lambda-microvms-no-such-microvm-173f412d'), got 'MicroVM not found: <invalid-microvm-id>'
- task#3 SuspendMicrovm: same expected vs got
- task#4 ResumeMicrovm: same expected vs got
- task#5 CreateMicrovmAuthToken: same expected vs got
- task#6 CreateMicrovmShellAuthToken: same expected vs got
- task#8 TerminateMicrovm: same expected vs got
Fixed text 'MicroVM not found: ' matches; the interpolated identifier does not. The probe-generated id above is the per-run value that fills the template slot, not a required literal. HTTP status (404) and the ResourceNotFoundException classification match in every case.

## Steps to Reproduce
1. Start the emulator from this checkout and point a lambda MicroVM client at it.
2. Call GetMicrovm with a microvmIdentifier that does not exist in state, e.g. GET /2025-09-09/microvms/no-such-microvm-abc.
3. Observe 404 ResourceNotFoundException with body message 'MicroVM not found: <invalid-microvm-id>' instead of 'MicroVM not found: no-such-microvm-abc'.
4. Repeat with POST /2025-09-09/microvms/no-such-microvm-abc/suspend, .../resume, .../auth-token (with expirationInMinutes and allowedPorts), .../shell-auth-token (with expirationInMinutes), and DELETE /2025-09-09/microvms/no-such-microvm-abc — each returns the same placeholder text.
5. Or replay fixture lambda-microvms-microvm-error-paths steps task#2, task#3, task#4, task#5, task#6 and task#8.
