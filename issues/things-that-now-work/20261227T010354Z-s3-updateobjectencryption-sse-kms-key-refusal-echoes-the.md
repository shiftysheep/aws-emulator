Issue-Source: trace-sweep-divergence
Issue-Trace: s3-update-object-encryption-kms-key-arn-length-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-update-object-encryption-kms-key-arn-length-bounds
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.Message
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7d9e8e2b89a2c8f6015261f27449d8f03ad15607

# s3 UpdateObjectEncryption SSE-KMS key refusal echoes the submitted key id instead of AWS's "Invalid arn <region>" wording

> _Note: this issue was identified against the code base at commit `7d9e8e2b89a2c8f6015261f27449d8f03ad15607`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateObjectEncryption

## Description
One net-new wire cause in S3's UpdateObjectEncryption SSE-KMS key validation.

Cause 1 of 1: the refusal message for an out-of-bounds/invalid SSE-KMS key reference is emulator-authored and leaks the submitted value (fixture s3-update-object-encryption-kms-key-arn-length-bounds, step task#6).

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json) binds UpdateObjectEncryption as PUT /{Bucket}/{Key+}?encryption with a required httpPayload of union ObjectEncryption (member SSE-KMS -> SSEKMSEncryption), whose key member targets SSEKMSKeyId - a plain `string`, marked @sensitive, carrying NO @length and NO @pattern. The modeled errors are AccessDenied (403), InvalidRequest (400) and NoSuchKey (404); none of them documents the message text. So the requirement comes from the recording: when the SSE-KMS key reference in the payload is not a usable key id or ARN - here a value far past any ARN length bound - S3 answers HTTP 400 with the message "Invalid arn us-east-1". The fixed text of that message is "Invalid arn "; its single variable part is the region the request was made against, taken from the request (us-east-1 in this recording, not a constant). The rejected key value itself is NOT part of the message - AWS never echoes it back, which is consistent with SSEKMSKeyId being @sensitive. The recorded status (400) and the recorded error code were both matched by the emulator; the replay reports a mismatch on $.Error.Message alone.

Emulator: answers the same HTTP 400 and the same error code, but with the message "Invalid keyId <submitted value>" - the whole rejected key reference (in this step a 2048-character run of '0') is interpolated into the message body. So the emulator diverges in two ways at once: it uses the wrong fixed text ("Invalid keyId " rather than "Invalid arn "), and it fills the variable slot from the wrong source (the request's rejected key value rather than the request's region).

Why: a client that keys off the refusal text - error-message assertions, log scrubbing, support tooling, or any SDK/test that distinguishes a malformed-ARN refusal from other 400s on this operation - sees a message AWS never emits, so the refusal is misclassified. Worse, because SSEKMSKeyId is modeled @sensitive, echoing the caller-supplied key reference back in an error body writes a value AWS deliberately withholds into client logs and traces, and makes the response size scale with the rejected input instead of being bounded.

Fix: the SSE-KMS key-reference validation on the UpdateObjectEncryption handler (the path that builds the 400 refusal for an unusable key reference in the ObjectEncryption/SSE-KMS payload). It must emit the fixed text "Invalid arn " followed by the request's region, and must not interpolate the submitted SSEKMSKeyId into the message at all.

Traces: s3-update-object-encryption-kms-key-arn-length-bounds#task#6 (the cluster's only affected step).

No open issue covers this operation: a search of the open issues for "UpdateObjectEncryption" returns nothing, and the existing S3 server-side-encryption issues (20261129T083755Z-s3-server-side-encryption-writes-never-check-the.md, 20261220T194417Z-s3-server-side-encryption-header-validation-answers-the.md) are about PutObject header validation and KMS key usability, not this operation's key-reference message.

## Evidence
Replay cluster index 99, verdict mismatch, divergence_key "service=s3|UpdateObjectEncryption|status=400->400|keys=$.Error.Message", affected_count 1.

Expected (recorded AWS): HTTP 400, $.Error.Message == 'Invalid arn us-east-1'
Actual (emulator):       HTTP 400, $.Error.Message == 'Invalid keyId 000000000000...0000' (the full submitted key reference, ~2048 '0' characters, echoed verbatim)

Status and error code agree with the recording; $.Error.Message is the only diverging key. Fixed text required: "Invalid arn ". Variable part required: the request's region (us-east-1 in this recording). Value that must NOT appear: the submitted SSE-KMS key reference.

## Steps to Reproduce
1. Replay fixture s3-update-object-encryption-kms-key-arn-length-bounds against the emulator and stop at step task#6.
2. That step issues PUT /{Bucket}/{Key+}?encryption (UpdateObjectEncryption) with an ObjectEncryption payload selecting SSE-KMS and a KMS key reference whose length is past the ARN bound (a long run of '0').
3. Observe the 400 response body: the emulator returns $.Error.Message = 'Invalid keyId <the whole submitted value>'.
4. Expected per the recording: $.Error.Message = 'Invalid arn ' + the request's region (recorded: 'Invalid arn us-east-1'), with the submitted key reference absent from the body.
