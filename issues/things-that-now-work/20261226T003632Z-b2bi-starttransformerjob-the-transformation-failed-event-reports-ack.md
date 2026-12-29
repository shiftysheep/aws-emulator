Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: b2bi__events.unparseable-input-job-emits-transformation-failed-not-completed
Issue-Key: b2bi__events.unparseable-input-job-emits-transformation-failed-not-completed|run#47|AssertionError|assert (detail["ack-generation-status"], detail["validation-status"]) == (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.b2bi#B2BI com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 3383c250df07b76a841ed504553789546f7ba33f

# b2bi StartTransformerJob: the Transformation Failed event reports ack-generation-status/validation-status FAILED instead of NOT_ATTEMPTED

> _Note: this issue was identified against the code base at commit `3383c250df07b76a841ed504553789546f7ba33f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTransformerJob

## Description
Cause 1 of 1: a transformer job whose input file is not a readable X12 interchange is correctly announced on the default event bus as `aws.b2bi` / `Transformation Failed` with `failure-code` `FILE_TRANSFORM_FAILED`, but the two step-status members of that event's `detail` carry the wrong value.

AWS: the `detail` members `ack-generation-status` and `validation-status` are not in the Smithy model (no shape or enum in services/service-com-amazonaws-b2bi-b2bi/smithy-model/com-amazonaws-b2bi-b2bi.json exposes them; StartTransformerJob's output is only `transformerJobId`, GetTransformerJob's is `status`/`outputFiles`/`message`), so this is the EventBridge detail contract documented at https://docs.aws.amazon.com/b2bi/latest/userguide/eventbridge.html — recorded behavior only. On a `Transformation Failed` event whose `failure-code` is `FILE_TRANSFORM_FAILED`, the file never reached validation and no acknowledgment document was ever generated, so AWS reports each of those steps as NOT ATTEMPTED rather than as having failed: `"ack-generation-status": "NOT_ATTEMPTED"` and `"validation-status": "NOT_ATTEMPTED"`. Those two strings are fixed text of this event class — they are not derived from the request or from job state. Everything else the recording asserts about the event is already right in the emulator: `resources` naming only the transformer ARN, `failure-code` `FILE_TRANSFORM_FAILED`, `failure-message` equal to the job record's `message`, `input-file-s3-attributes` giving the input bucket/object-key/object-size-bytes, and no `output-file-s3-attributes` member at all.

Emulator: the event instead carries `"ack-generation-status": "FAILED"` and `"validation-status": "FAILED"`. The replay fails on the paired assertion with `AssertionError: failure event ack/validation status 'FAILED'/'FAILED'`. The values are hardcoded: `JobEvent::failed` writes `DETAIL_VALIDATION_STATUS = VALIDATION_FAILED` ("FAILED") and `DETAIL_ACK_GENERATION_STATUS = ACK_GENERATION_FAILED` ("FAILED") unconditionally for every failed run, and the service's own unit test asserts that pair, so the defect is baked into both the emitter and its test.

Why: a consumer distinguishes "this step ran and produced a negative verdict" from "this step never ran" by exactly these two values. A rule or a downstream workflow that matches on `{"detail": {"validation-status": ["FAILED"]}}` to route genuine X12 validation findings, or that keys remediation off `NOT_ATTEMPTED` to re-drive a file that was never parsed, is driven to the wrong branch: an unparseable file is reported as a validated-and-rejected interchange and as an acknowledgment generation that was attempted and failed, neither of which happened. A client also cannot tell an input that failed the transformer's configured validation rules (where `validation-messages` is populated) from one that was never an interchange at all, because both now report `FAILED` with no findings.

Fix: the failure announcement builder for a transformer job — the `JobEvent::failed` constructor in the b2bi StartTransformerJob event emitter. It needs a distinct status value for a step whose outcome was never reached (NOT_ATTEMPTED) rather than reusing the validation-failed/ack-failed constants, applied to both `validation-status` and `ack-generation-status` on every `Transformation Failed` detail; the service's co-located unit test asserting the `FAILED`/`FAILED` pair has to move with it. Note this is unrelated to the open issue 20261221T193138Z-b2bi-starttransformerjob-transformed-output-object-is-named-with.md, which concerns the output object NAME on a succeeding job, not the detail of the failure event.

Traces: b2bi__events.unparseable-input-job-emits-transformation-failed-not-completed.

## Evidence
Failing check: b2bi__events.unparseable-input-job-emits-transformation-failed-not-completed [mismatch]

Replay output:
  File "check_b2bi__events_unparseable_input_job_emits_transformation_failed_not_completed.py", line 301, in run
    assert (detail["ack-generation-status"], detail["validation-status"]) == (
  AssertionError: failure event ack/validation status 'FAILED'/'FAILED'

Expected (AWS), in the `detail` of the `aws.b2bi` / `Transformation Failed` event for a job whose `failure-code` is `FILE_TRANSFORM_FAILED`:
  "ack-generation-status": "NOT_ATTEMPTED"
  "validation-status":     "NOT_ATTEMPTED"

Actual (emulator):
  "ack-generation-status": "FAILED"
  "validation-status":     "FAILED"

Fixed text vs. values: both member names and both expected values are fixed text of this event class. Nothing here is taken from the request or from emulator state — unlike `failure-message` (the job record's own `message`), `input-file-s3-attributes` (the request's bucket, key and the byte count of the object) and `transformer-job-id`, all of which the emulator already reports correctly.

Source of the hardcoded values, services/service-com-amazonaws-b2bi-b2bi/src/ops/start_transformer_job/events.rs:
  line 133  pub(crate) const VALIDATION_FAILED: &str = "FAILED";
  line 140  pub(crate) const ACK_GENERATION_FAILED: &str = "FAILED";
  line 355  pub(crate) fn failed(job_id: &str, input: &FileAttributes, message: &str) -> Self {
  line 359      detail[DETAIL_VALIDATION_STATUS] = json!(VALIDATION_FAILED);
  line 360      detail[DETAIL_ACK_GENERATION_STATUS] = json!(ACK_GENERATION_FAILED);
and the in-crate test at lines 782-794 asserts that same `FAILED`/`FAILED` pair.

The emitter's own doc comment (lines 352-354, and 135-140) states the reasoning behind the divergence explicitly — "both steps report the failure rather than a verdict neither reached" / "The one value this event family states for a step that did not produce what it owed" — i.e. it deliberately reuses FAILED where AWS reports NOT_ATTEMPTED.

The rest of the event is already correct, so the check reaches this assertion only after passing the `resources == [transformerArn]`, `failure-code == FILE_TRANSFORM_FAILED`, `failure-message == job.message` and `input-file-s3-attributes` assertions.

## Steps to Reproduce
1. Create an S3 bucket and put into it (a) a valid single-transaction X12 4010 850 interchange and (b) an object whose body is plain text that is not an interchange at all (e.g. b"PLAIN TEXT MEMO, NOT AN INTERCHANGE\n").
2. Create an SQS queue, grant events.amazonaws.com sqs:SendMessage on it scoped to the rule ARN.
3. b2bi CreateTransformer with inputConversion fromFormat=X12, x12 transactionSet=X12_850 version=VERSION_4010, mapping templateLanguage=JSONATA template="$"; then UpdateTransformer status=active.
4. events PutRule on the default bus with EventPattern {"source": ["aws.b2bi", <probe source>], "resources": [<transformerArn>]} and PutTargets pointing at the queue; confirm the route delivers with a probe PutEvents.
5. b2bi StartTransformerJob with inputFile = the NON-interchange object and outputLocation = a prefix in the same bucket; poll GetTransformerJob until status != "running" (it ends "failed" with empty outputFiles, as expected).
6. Receive the messages on the queue and pick the event with detail-type "Transformation Failed" whose detail["transformer-job-id"] is that job id.
7. Inspect detail["ack-generation-status"] and detail["validation-status"].
   Expected: ("NOT_ATTEMPTED", "NOT_ATTEMPTED").
   Observed: ("FAILED", "FAILED").
