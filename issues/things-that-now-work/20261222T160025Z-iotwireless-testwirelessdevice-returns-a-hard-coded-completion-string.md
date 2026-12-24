Issue-Source: trace-sweep-divergence
Issue-Trace: iot-wireless-device-statistics-and-simulated-uplink
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-wireless-device-statistics-and-simulated-uplink
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|TestWirelessDevice|2xx->2xx|$.Result
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: 5571a84c22820a8e31cb09165e7d16a87c3a592f

# iotwireless TestWirelessDevice returns a hard-coded completion string instead of the service's in-progress Result

> _Note: this issue was identified against the code base at commit `5571a84c22820a8e31cb09165e7d16a87c3a592f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestWirelessDevice

## Description
Cause 1 of 1: TestWirelessDevice answers 200 with a fabricated terminal-success Result string, where AWS answers 200 with its asynchronous in-progress Result string.

AWS: Smithy (services/service-com-amazonaws-iotwireless-iotwireless): TestWirelessDevice POST /wireless-devices/{Id}/test, http code 200, input { Id -> WirelessDeviceId @httpLabel @required @length 0..256 }, output TestWirelessDeviceResponse { Result -> Result @length 0..2048 }, documented as "The result returned by the test."; modeled errors InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400). The model does not enumerate the Result values, so for the value itself this is recorded behavior only: the recorded 200 response for a POST of the test to an existing wireless device carries Result = "Testing in progress". That whole string is fixed text — the test is kicked off asynchronously and the response reports that it was accepted and is running; it carries no variable part from the request or from state.

Emulator: status 200 (matching), but $.Result = "Test succeeded. one message is sent" instead of "Testing in progress" (value_mismatch). The emulator reports a completed, successful test with a delivered message synchronously inside the call that only starts it, and the string is evidently a constant baked into the handler rather than a projection of any test state.

Why: TestWirelessDevice is the only signal a client gets about the connectivity test it just requested. A client that keys on the Result text to decide whether to keep polling device statistics / uplink metadata for the simulated uplink concludes against the emulator that the test already finished and that a message was delivered, so it stops polling and then reads statistics that the test has not yet produced; conversely, a client that treats "Test succeeded..." as the terminal confirmation of delivery gets a false positive from the emulator for a test that AWS has merely queued. The two strings also differ in kind (progress report vs delivery assertion), so any equality or substring check on Result behaves differently against the emulator than against AWS.

Fix: the TestWirelessDevice handler's response construction in the iotwireless service crate — it must emit the service's acceptance/in-progress Result for a test it has only started, rather than a constant success-with-delivery sentence; any terminal outcome belongs to the device's test/uplink state that subsequent reads project, not to this call's immediate response.

Traces: iot-wireless-device-statistics-and-simulated-uplink#task#9 (1 affected step).

Related but not covering: the open issue 20261209T082312Z-iotwireless-read-responses-omit-modeled-members-and-confuse.md bundles seven iotwireless read-path serializer/state-projection defects (omitted modeled members, absent-vs-empty confusion). It does not carry this divergence's replay key and does not touch TestWirelessDevice, which is a wrong VALUE in a member that is served, not a missing or invented member.

## Evidence
Divergence cluster service=iotwireless|TestWirelessDevice|status=200->200|keys=$.Result, verdict mismatch, affected_count 1.
Expected status 200, actual status 200.
Detail: $.Result: value_mismatch (expected 'Testing in progress', got 'Test succeeded. one message is sent').
Fixture iot-wireless-device-statistics-and-simulated-uplink, step task#9 (affected: iot-wireless-device-statistics-and-simulated-uplink#task#9).
Expected error code / status: none — both sides answer 200 with no error; the whole divergence is the Result member's text. Fixed text per the recording: the entire string "Testing in progress" (no request- or state-derived values interpolated into it). Emulator's string, quoted exactly: "Test succeeded. one message is sent".
Smithy basis: TestWirelessDeviceResponse.Result -> Result, @length 0..2048, doc "The result returned by the test." (model enumerates no values, hence recorded behavior for the value).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture iot-wireless-device-statistics-and-simulated-uplink: create a wireless device, drive the device-statistics / simulated-uplink sequence up to step task#9.
3. At task#9, POST /wireless-devices/{Id}/test for that device id.
4. Compare the 200 response body's Result member: AWS's recording has Result = "Testing in progress"; the emulator serves Result = "Test succeeded. one message is sent".
