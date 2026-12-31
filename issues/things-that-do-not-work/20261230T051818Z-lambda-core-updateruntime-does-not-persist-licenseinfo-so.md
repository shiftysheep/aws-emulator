Issue-Source: trace-sweep-divergence
Issue-Trace: lambdacore-update-runtime-description-length-bounds
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambdacore-update-runtime-description-length-bounds
Issue-Shape-Id: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Key: lambda-core|UpdateRuntime|2xx->2xx|$.LicenseInfo
Issue-Key: lambda-core|GetRuntime|2xx->2xx|$.LicenseInfo
Issue-Finder-Service: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Trace-Services: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 63352c8605b635babed176bb94b6862ba2440138

# lambda-core UpdateRuntime does not persist LicenseInfo so it vanishes from UpdateRuntime and GetRuntime

> _Note: this issue was identified against the code base at commit `63352c8605b635babed176bb94b6862ba2440138`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRuntime

## Description
2 causes — the same lost runtime attribute observed on the write path and then on the read path. Both steps return the correct HTTP 200 and an otherwise correct body; the sole diverging key is the absence of $.LicenseInfo.

Cause 1 of 2 — UpdateRuntime's response omits LicenseInfo.
AWS: Smithy com.amazonaws.lambdacore#UpdateRuntime (PUT /2026-10-01/runtimes/{RuntimeName}, success code 200, @idempotent) takes LicenseInfo -> RuntimeLicenseInfo (@length min 0 max 1024) on input and returns LicenseInfo -> RuntimeLicenseInfo in UpdateRuntimeResponse alongside Arn, Name, Description, ReleaseLifecycle, Created and LastModified; the operation doc states it 'Updates the properties of an existing customer-managed runtime, such as its description, license info...'. The recording shows a 200 response whose $.LicenseInfo carries the runtime's license string (recorded value 'Apache-2.0' — an example of the member's content, not a requirement). The requirement is that whatever LicenseInfo the runtime carries after the update is echoed in the response; a request that does not mention LicenseInfo leaves the stored value unchanged (@idempotent partial update), and a request that sets it returns the new value.
Emulator: answers 200 with the rest of the body correct but with no $.LicenseInfo member at all.
Why: a client that sets a runtime's license and reads the write response back cannot confirm the value took; worse, since the member is simply absent rather than empty, SDK deserialization yields null and a caller that round-trips the response into a subsequent UpdateRuntime silently clears the attribute.
Fix: UpdateRuntime's handler/state must store LicenseInfo on the runtime record (preserving the existing value when the member is omitted from the request) and its serializer must emit the member in UpdateRuntimeResponse.
Traces: lambdacore-update-runtime-description-length-bounds#task#5; also #task#7.

Cause 2 of 2 — GetRuntime's response omits LicenseInfo for the same runtime.
AWS: Smithy GetRuntime (GET /2026-10-01/runtimes/{RuntimeName}, @readonly, success code 200) returns LicenseInfo -> RuntimeLicenseInfo in GetRuntimeResponse. Recorded behavior: a GetRuntime issued after the runtime's license has been set returns 200 with $.LicenseInfo equal to that stored value.
Emulator: answers 200 with no $.LicenseInfo member, confirming the value is not held in state rather than merely dropped by the update serializer.
Why: the attribute is unreadable for the lifetime of the runtime — license/compliance tooling that enumerates runtimes and reads LicenseInfo sees null for every runtime and reports every runtime as unlicensed.
Fix: the runtime state record and GetRuntime's serializer, together with the UpdateRuntime write path in cause 1; one shared persisted field fixes both.
Traces: lambdacore-update-runtime-description-length-bounds#task#6; also #task#8.

Hypothesis (not stated by the model or the recording): the emulator's runtime record has no LicenseInfo field at all, so CreateRuntime/UpdateRuntime accept and discard the member, which is why both the write and the read path report it missing. No open issue carries these replay keys.

## Evidence
Cause 1 — lambdacore-update-runtime-description-length-bounds#task#5, UpdateRuntime: status 200 expected and 200 received; $.LicenseInfo missing — expected the runtime's stored license string (recorded 'Apache-2.0'), got None. Divergence key service=lambda-core|UpdateRuntime|status=200->200|keys=$.LicenseInfo; cluster also covers #task#7 (2 affected steps).
Cause 2 — lambdacore-update-runtime-description-length-bounds#task#6, GetRuntime: status 200/200; $.LicenseInfo missing — expected the same stored license string, got None. Divergence key service=lambda-core|GetRuntime|status=200->200|keys=$.LicenseInfo; cluster also covers #task#8 (2 affected steps).
No other response member diverged in either step, so the runtime is created/updated correctly apart from this attribute.

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus) against the emulator built from this checkout.
2. Cause 1: create a runtime carrying a LicenseInfo value, then PUT /2026-10-01/runtimes/<RuntimeName> updating its Description (fixture lambdacore-update-runtime-description-length-bounds, step task#5) — observe a 200 response with no $.LicenseInfo member.
3. Cause 2: GET /2026-10-01/runtimes/<RuntimeName> for the same runtime (same fixture, step task#6) — observe a 200 response with no $.LicenseInfo member, i.e. the value is absent from state, not just from the update response.
4. Re-replay lambdacore-update-runtime-description-length-bounds#task#5 and #task#6 (and #task#7, #task#8 in the same clusters) to confirm $.LicenseInfo is present and equals the stored value.
