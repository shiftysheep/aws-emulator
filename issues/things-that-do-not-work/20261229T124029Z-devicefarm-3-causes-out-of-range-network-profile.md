Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devicefarm.network-profile-downlink-delay-above-2000-is-ignored devicefarm.update-network-profile-ignores-uplink-jitter-above-2000 devicefarm.update-device-pool-max-devices-with-clear-max-devices-rejected devicefarm.upload-presigned-put-content-reads-back-through-upload-url devicefarm.update-upload-edit-content-reprocesses-test-spec
Issue-Shape-Id: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Key: devicefarm.network-profile-downlink-delay-above-2000-is-ignored|run#14|AssertionError|assert (echoed["downlinkDelayMs"], echoed["uplinkDelayMs"]) == (_START_DELAY_MS, _NEW_UPLINK_MS), (
Issue-Key: devicefarm.update-network-profile-ignores-uplink-jitter-above-2000|run#12|AssertionError|assert echoed_jitter == below, (
Issue-Key: devicefarm.update-device-pool-max-devices-with-clear-max-devices-rejected|run#7|AssertionError|assert got == (
Issue-Key: devicefarm.upload-presigned-put-content-reads-back-through-upload-url|run#25|AssertionError|assert status == 200, f"GET of the processed upload's URL returned {status}: {served[:200]!r}"
Issue-Key: devicefarm.update-upload-edit-content-reprocesses-test-spec|_get#17|HTTPError|with urllib.request.urlopen(req, timeout=30, context=_ssl_context(ctx.http_verify)) as r:
Issue-Finder-Service: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Trace-Services: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Commit: af3730b7865cf87c64d904a300cd28f769a04101

# DeviceFarm: 3 causes — out-of-range network-profile delay/jitter stored instead of ignored, wrong clearMaxDevices+maxDevices refusal message, and an upload url that only ever verifies a PUT (GET → 403 SignatureDoesNotMatch)

> _Note: this issue was identified against the code base at commit `af3730b7865cf87c64d904a300cd28f769a04101`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUpload

## Description
Replay of the behavioral suite against the Device Farm emulator found THREE independent root causes in operations that are implemented and answering. A fixer must close ALL THREE before submitting.

Cause 1 of 3: UpdateNetworkProfile stores a delay/jitter value above the documented 0–2000 ms range instead of ignoring it.
AWS: Smithy (com-amazonaws-devicefarm-devicefarm-20150623): UpdateNetworkProfile.uplinkDelayMs / downlinkDelayMs / uplinkJitterMs / downlinkJitterMs all target Long and carry NO @range in the model, but the member documentation states the rule — e.g. UpdateNetworkProfileRequest$uplinkJitterMs: "Time variation in the delay of received packets in milliseconds as an integer from 0 to 2000." Recorded behavior: AWS answers HTTP 200 with no error for a value above 2000, and does NOT store it — the profile keeps the value it already held for that member, while any in-range member sent in the SAME request is applied normally; the boundary value 2000 itself is stored as sent. There is no clamping to the maximum and no ArgumentException.
Emulator: accepts the out-of-range value and stores it verbatim. UpdateNetworkProfile(downlinkDelayMs=2001, uplinkDelayMs=300) echoes (2001, 300) where AWS echoes (<previously stored downlink>, 300); UpdateNetworkProfile(uplinkJitterMs=2001) echoes 2001 where AWS echoes the stored 1999. The same divergence holds for the value GetNetworkProfile reads back afterwards.
Why: a client that sends a computed/mis-scaled delay or jitter above 2000 ms sees the emulator confirm a profile configuration AWS would never hold, so a test run shaped against the emulator uses network conditions that silently differ from production, and a client that reads the profile back to learn the effective value is told the rejected value is in force.
Fix: UpdateNetworkProfile's handler/validation in the Device Farm service — the per-member 0–2000 bound belongs beside the update's field merge, dropping an out-of-range delay/jitter member from the update (leaving the stored value) rather than writing it, while still applying the other members of the same request. CreateNetworkProfile's equivalent members deserve the same treatment.
Traces: devicefarm.network-profile-downlink-delay-above-2000-is-ignored, devicefarm.update-network-profile-ignores-uplink-jitter-above-2000.

Cause 2 of 3: UpdateDevicePool refuses clearMaxDevices together with maxDevices with the documentation sentence instead of AWS's error message.
AWS: Smithy: UpdateDevicePool.clearMaxDevices (Boolean) and UpdateDevicePool.maxDevices (Integer); modeled error ArgumentException (client, HTTP 400). The model's documentation for clearMaxDevices states the rule in prose ("If you use this parameter in your request, you cannot use the maxDevices parameter in the same request."), but recorded behavior shows the error AWS actually returns is HTTP 400, code ArgumentException, message "You can only specify one of clearMaxDevices or maxDevices" — that whole sentence is FIXED text, with no variable part taken from the request.
Emulator: returns the right status and the right code (ArgumentException) but the message "If you use this parameter in your request, you cannot use the maxDevices parameter in the same request." — i.e. the model's documentation sentence is being emitted as the error message.
Why: the error message is part of the API contract; a client that matches, logs or surfaces DeviceFarm's refusal text sees a sentence that never appears on AWS, and a negative test asserting AWS's message fails against the emulator even though the refusal itself is correct.
Fix: the UpdateDevicePool handler's request validation — the mutually-exclusive check for clearMaxDevices/maxDevices must raise ArgumentException with AWS's message text, not the member's documentation string. (The state the refusal protects is already correct: the pool keeps maxDevices, and clearMaxDevices alone removes the limit.)
Traces: devicefarm.update-device-pool-max-devices-with-clear-max-devices-rejected.

Cause 3 of 3: the url an upload reports is always signed for PUT, so following it with GET is refused 403 SignatureDoesNotMatch — a processed upload never serves its content back.
AWS: Smithy: Upload$url — "The presigned Amazon S3 URL that was used to store a file using a PUT request"; CreateUpload/UpdateUpload/GetUpload all return an Upload. Recorded behavior: the url CreateUpload (and UpdateUpload with editContent=true) returns admits the PUT that stores the content, and the url a SUCCEEDED upload reports from GetUpload is a DIFFERENT presigned URL that admits a GET of the stored object and serves back exactly the bytes that were PUT with HTTP 200 (its X-Amz-Signature differs from the PUT url's). A client therefore round-trips content: CreateUpload → PUT url → poll GetUpload → GET url.
Emulator: the locator is minted once, at CreateUpload, as a PUT-signed SigV4 query URL (services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/state/upload_content.rs — upload_content_url() builds SignedUrlRequest::new(http::Method::PUT, "s3", path) and the record stores that one string, which every later read of the record republishes). Following that url with GET is answered by the emulator's own S3 front door with HTTP 403 and the XML body <Error><Code>SignatureDoesNotMatch</Code><Message>The request signature we calculated does not match the signature you provided. Check your key and signing method.</Message>… because the signature covers the PUT method. The PUT itself succeeds, so the content is stored and the upload does reach SUCCEEDED; only reading it back is impossible.
Why: the documented read path of the Device Farm data plane is unusable — a client that stores a test package or test spec and then fetches the processed upload's url (to verify, to re-download, or to hand the URL on) gets 403 SignatureDoesNotMatch instead of its own bytes, and an UpdateUpload(editContent=true) round trip cannot be verified at all.
Fix: the Upload url projection in the Device Farm state (the locator must not be a single stored string minted for PUT) — a read of an upload whose content is stored should publish a GET-signed presigned URL of the same object, while CreateUpload and UpdateUpload(editContent=true) keep publishing the PUT-signed write URL; the two must carry different signatures.
Traces: devicefarm.upload-presigned-put-content-reads-back-through-upload-url (GET of the processed upload's url answered 403), devicefarm.update-upload-edit-content-reprocesses-test-spec (the GET of the first processed spec's url raised HTTP Error 403: Forbidden, aborting the editContent round trip before the EXTERNAL_DATA refusal could be exercised).

Neither open Device Farm issue covers these: 20261229T114426Z-devicefarm-request-validation-diverges-from-aws-generic-constraint is about generic constraint-message rendering on GetDevicePoolCompatibility / CreateProject / ListTestGridSessionArtifacts / CreateTestGridProject, and 20261109T130344Z-cloudformation-devicefarm-no-aws-devicefarm-resource-type-is is about CloudFormation resource types.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, devicefarm 6/19 (32%), 13 failed (8 of them blocked by already-filed unimplemented stubs and skipped here).

Cause 1:
  [mismatch] devicefarm.network-profile-downlink-delay-above-2000-is-ignored
    AssertionError: an update to downlinkDelayMs=2001, uplinkDelayMs=300 echoed (2001, 300), expected (150, 300)
    (150 is the value the profile already stored; 300 is the in-range member sent in the same request)
  [mismatch] devicefarm.update-network-profile-ignores-uplink-jitter-above-2000
    AssertionError: an update to 2001 ms echoed uplinkJitterMs 2001, expected the stored 1999 kept

Cause 2:
  [mismatch] devicefarm.update-device-pool-max-devices-with-clear-max-devices-rejected
    expected (code, message): ('ArgumentException', 'You can only specify one of clearMaxDevices or maxDevices')
    actual   (code, message): ('ArgumentException', 'If you use this parameter in your request, you cannot use the maxDevices parameter in the same request.')
    status/code agree (400 / ArgumentException); only the message text diverges.

Cause 3:
  [mismatch] devicefarm.upload-presigned-put-content-reads-back-through-upload-url
    PUT to the CreateUpload url: 200 (passes). GetUpload reaches SUCCEEDED.
    AssertionError: GET of the processed upload's URL returned 403: b'<Error><Code>SignatureDoesNotMatch</Code><Message>The request signature we calculated does not match the signature you provided. Check your key and signing method.</Message><AWSAccessKeyId>…'
  [error] devicefarm.update-upload-edit-content-reprocesses-test-spec
    urllib.error.HTTPError: HTTP Error 403: Forbidden — raised following the url of the first SUCCEEDED APPIUM_PYTHON_TEST_SPEC upload with GET.
  Source: services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/state/upload_content.rs lines ~138-161 (upload_content_url signs http::Method::PUT) and src/ops/create_upload.rs line 237 (url: upload_content_url(ctx, &arn) stored once on UploadRecord).

Model facts cited (smithy_query on services/service-com-amazonaws-devicefarm-devicefarm-20150623/smithy-model/com-amazonaws-devicefarm-devicefarm-20150623.json): UpdateNetworkProfileRequest$uplinkJitterMs doc "…as an integer from 0 to 2000"; UpdateDevicePoolRequest$clearMaxDevices doc "If you use this parameter in your request, you cannot use the maxDevices parameter in the same request."; ArgumentException is a client error defaulting to HTTP 400 on UpdateDevicePool, UpdateNetworkProfile, CreateUpload, UpdateUpload and GetUpload.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite (run_behavioral_suite) and look at the ### devicefarm section.
3. Cause 1: replay devicefarm.network-profile-downlink-delay-above-2000-is-ignored — CreateProject, CreateNetworkProfile(downlinkDelayMs=150, uplinkDelayMs=150), then UpdateNetworkProfile(downlinkDelayMs=2001, uplinkDelayMs=300); expect the echoed/stored downlink to stay 150 and the uplink to become 300, and UpdateNetworkProfile(downlinkDelayMs=2000) to store 2000. Replay devicefarm.update-network-profile-ignores-uplink-jitter-above-2000 for the jitter member.
4. Cause 2: replay devicefarm.update-device-pool-max-devices-with-clear-max-devices-rejected — CreateDevicePool(maxDevices=2), then UpdateDevicePool(clearMaxDevices=True, maxDevices=3); compare the Error.Message to "You can only specify one of clearMaxDevices or maxDevices".
5. Cause 3: replay devicefarm.upload-presigned-put-content-reads-back-through-upload-url — CreateUpload(type=EXTERNAL_DATA), PUT a zip to upload.url (200), poll GetUpload to SUCCEEDED, then GET the url GetUpload reports: observe 403 SignatureDoesNotMatch instead of 200 and the stored bytes. devicefarm.update-upload-edit-content-reprocesses-test-spec hits the same wall on an APPIUM_PYTHON_TEST_SPEC upload.
