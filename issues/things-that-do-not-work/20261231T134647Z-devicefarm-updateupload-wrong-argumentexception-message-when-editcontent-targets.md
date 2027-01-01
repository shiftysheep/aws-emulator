Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devicefarm.update-upload-edit-content-reprocesses-test-spec
Issue-Shape-Id: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Key: devicefarm.update-upload-edit-content-reprocesses-test-spec|run#33|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Trace-Services: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Commit: d586fc7ccc42dc22e0a0f2561454f331ae426893

# DeviceFarm UpdateUpload: wrong ArgumentException message when editContent targets a non-test-spec upload

> _Note: this issue was identified against the code base at commit `d586fc7ccc42dc22e0a0f2561454f331ae426893`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUpload

## Description
One net-new root cause in Device Farm's UpdateUpload refusal path.

Cause 1 of 1: UpdateUpload refuses an upload whose type is not a test spec (here EXTERNAL_DATA) with the correct error code and status, but with a message AWS never emits. Failing check: devicefarm.update-upload-edit-content-reprocesses-test-spec.

AWS: Smithy (com-amazonaws-devicefarm-devicefarm-20150623): UpdateUpload input {arn (AmazonResourceName, required, @length 32..1011, @pattern ^arn:aws:devicefarm:.+$), name (Name, @length 0..256), contentType (ContentType, @length 0..64), editContent (Boolean)}; modeled errors ArgumentException / LimitExceededException / NotFoundException / ServiceAccountException, all client errors defaulting to HTTP 400. The model documents the operation as "Updates an uploaded test spec" but fixes no message text, so the message is recorded behavior only: AWS answers HTTP 400 with __type ArgumentException and message "Update upload is not allowed for <uploadType> upload types". The fixed text of that sentence is "Update upload is not allowed for " ... " upload types"; the single variable part is the upload TYPE held by the record the arn resolves to (EXTERNAL_DATA in the replayed check, any non-test-spec UploadType in general). The refused call must also leave the stored upload untouched (its name is unchanged afterwards), which the emulator does do.

Emulator: answers HTTP 400 with __type ArgumentException and message "The upload type EXTERNAL_DATA is not a test spec" — i.e. an entirely different sentence, built from a different template ("The upload type " + <type> + " is not a test spec"). The code is right, the status is right, only the message text diverges.

Why: the error message is part of the API contract. A client that surfaces, logs, matches or asserts on Device Farm's refusal text (negative tests, log scraping, error-classification rules keyed on "Update upload is not allowed for") sees a sentence that never appears on AWS, and a user-facing tool shows wording the service does not produce. A suite that passes against the emulator then fails against AWS.

Fix: the message helper the UpdateUpload handler words this refusal through — crate::state::not_a_test_spec_message, called from the non-test-spec guard in the UpdateUpload handler. The template must be reworded to AWS's sentence, with the stored record's upload type interpolated (not the request's), keeping the existing ArgumentException classification, HTTP 400 and the no-op-on-refusal behavior.

Traces: devicefarm.update-upload-edit-content-reprocesses-test-spec, asserting at check line 166 after the full APPIUM_PYTHON_TEST_SPEC create/PUT/edit/round-trip sequence passed. Code citations: services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/ops/update_upload.rs lines 180-185 (the guard that raises it) and services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/state.rs lines 811-820 (not_a_test_spec_message).

No open issue covers this: 20261229T114426Z-devicefarm-request-validation-diverges-from-aws-generic-constraint covers GetDevicePoolCompatibility/CreateProject/ListTestGridSessionArtifacts/CreateTestGridProject constraint rendering only; 20261230T203737Z covers ListDevices operator messages; 20261231T000223Z covers the presigned upload URL path.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), check devicefarm.update-upload-edit-content-reprocesses-test-spec, verdict mismatch:

  AssertionError: editing an EXTERNAL_DATA upload gave ('ArgumentException', 'The upload type EXTERNAL_DATA is not a test spec')

The check asserts the refusal of UpdateUpload(arn=<EXTERNAL_DATA upload>, name=<renamed>.yml, contentType=application/x-yaml, editContent=True) equals:
  expected: ('ArgumentException', 'Update upload is not allowed for EXTERNAL_DATA upload types')
  actual:   ('ArgumentException', 'The upload type EXTERNAL_DATA is not a test spec')

Status (400) and error code (ArgumentException) agree; only the message text diverges. 'EXTERNAL_DATA' is the variable part (the stored upload's type); the rest of the expected sentence is fixed text. Everything earlier in the check passed: CreateProject ARN shape, CreateUpload ARN shape and URL, PUT + processing to SUCCEEDED, UpdateUpload(editContent=True) reopening the spec, the second YAML being served back, the rename visible in GetUpload and ListUploads.

Model facts cited: UpdateUpload errors include ArgumentException (client, httpError 400 defaulted); the operation doc is "Updates an uploaded test spec"; no message text is modeled, so the expected sentence is recorded behavior only.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. df = client('devicefarm'); project = df.create_project(name=...)['project']['arn'].
3. data = df.create_upload(projectArn=project, name='something.dat', type='EXTERNAL_DATA')['upload'].
4. Call df.update_upload(arn=data['arn'], name='renamed.yml', contentType='application/x-yaml', editContent=True).
5. Observe HTTP 400 ArgumentException with message 'The upload type EXTERNAL_DATA is not a test spec'; AWS answers 'Update upload is not allowed for EXTERNAL_DATA upload types'.
6. Re-replay behavioral check devicefarm.update-upload-edit-content-reprocesses-test-spec to confirm the fix.
