Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connecthealth.start-medical-coding-job-text-over-limit-rejected
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth.start-medical-coding-job-text-over-limit-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# connecthealth StartMedicalCodingJob accepts text one character past the 100,000-character limit instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMedicalCodingJob

## Description
One net-new cause, grounded in the behavioral suite.

Cause 1 of 1: StartMedicalCodingJob does not enforce the maximum length of the `text` member, so a note longer than the documented limit is accepted and a job is minted for work AWS never starts.

AWS: Smithy: StartMedicalCodingJob input `text` -> SensitiveNonEmptyString, @required, @sensitive, pattern [\s\S]*\S[\s\S]*; errors include ValidationException @httpError 400; success code 200; endpoint hostPrefix "runtime.". The model declares NO @length on `text`, so the size bound is recorded/documented behavior only (the service's troubleshooting documentation states a 100,000-character ceiling on the text submitted for medical coding). Recorded behavior: a request whose `text` is 100,001 characters is refused with HTTP 400, error code ValidationException, and the message "Text field exceeds maximum length of 100000 characters" — the fixed text is "Text field exceeds maximum length of " and " characters"; the only variable part is the limit the service enforces (100000). The caller's text is NEVER echoed (it is @sensitive). No object is written under the job's output path.

Emulator: answers HTTP 200 for the same request, mints a jobId/jobArn (`.../medical-coding-job/<uuid>`) and a creationTime, and persists the job. No refusal is produced at any length: the handler validates only domainId/datasetId resolution, the per-domain job ceiling and the encounter-context member rules.

Why: an invalid request leaves durable state. A client that submits an oversized note is handed a jobId and polls GetMedicalCodingJob watching a job progress, so the error class AWS surfaces synchronously at submit time is never surfaced at all; size-guard and clamping logic on the client side is never exercised, and a caller cannot distinguish "accepted" from "too large".

Fix: belongs in StartMedicalCodingJob's request validation (services/service-com-amazonaws-connecthealth-connecthealth/src/ops/start_medical_coding_job.rs — the pre-store validation seam that already applies the encounter-context member rules), which must measure the submitted `text` in CHARACTERS and refuse anything past the 100,000-character ceiling with the modelled ValidationException and that fixed sentence, before any job id, ARN or state is minted.

Related, and NOT covering this: the resolved issue 20261217T113858Z-connecthealth-8-net-new-causes-refusals-of-invalid.md (its Cause 8) put StartMedicalCodingJob behind the shape-level front door for values its SHAPES reject with the fixed sentence "Request validation failed"; the text ceiling is not a shape constraint in the model and carries its own message, so it is still unenforced. The emulator here ACCEPTS the call, so this is not a reopened refusal.

## Evidence
Behavioral check connecthealth.start-medical-coding-job-text-over-limit-rejected (mismatch).

Request: StartMedicalCodingJob on a freshly created domain with text of exactly 100,001 characters, encounterContext {encounterType: IN_PERSON, encounterReason: ...}, patientContext {sex: UNKNOWN, status: ESTABLISHED}, outputDataConfig.s3OutputPath s3://<bucket>/over-limit/, a clientToken.

Expected: ClientError with Code "ValidationException" and Message "Text field exceeds maximum length of 100000 characters" (HTTP 400), and no object written under the output prefix.

Actual: HTTP 200 with a started job —
  AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'jobArn': 'arn:aws:health-agent:<region>:<account>:domain/<domainId>/medical-coding-job/<jobId>', 'jobId': '<uuid>', 'creationTime': <ts>}
(host, bucket, ids and timestamps are per-run values and are not part of the requirement.)

## Steps to Reproduce
1. CreateDomain (no kmsKeyArn needed) and note its domainId.
2. Create an S3 bucket for the output path.
3. Call StartMedicalCodingJob with domainId, outputDataConfig={'s3OutputPath': 's3://<bucket>/over-limit/'} and `text` built to exactly 100,001 characters.
4. Observe HTTP 200 with a minted jobId/jobArn; expect HTTP 400 ValidationException with message 'Text field exceeds maximum length of 100000 characters' and no job created and nothing written under the prefix.
