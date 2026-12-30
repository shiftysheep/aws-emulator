Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__stepfunctions.sdk-put-object-task-if-none-match-on-an-existing-key-rejected-and-the-object-kept
Issue-Key: s3__stepfunctions.sdk-put-object-task-if-none-match-on-an-existing-key-rejected-and-the-object-kept|run#24|AssertionError|assert second["status"] == "FAILED", f"the second write ended {second['status']!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 41df47014d9425c728e642403db1ba2d00596ecc

# s3: PutObject ignores If-None-Match, so a conditional write over an existing key succeeds and replaces the object instead of failing PreconditionFailed

> _Note: this issue was identified against the code base at commit `41df47014d9425c728e642403db1ba2d00596ecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
Cause 1 of 1: the If-None-Match precondition on PutObject is not evaluated.

AWS: Smithy (s3) binds PutObject's `IfNoneMatch` member to the HTTP header `If-None-Match` on PUT /{Bucket}/{Key+}. With `If-None-Match: *`, S3 performs the write only if no object exists at that key; when one does, the request is refused with HTTP 412 and the error code `PreconditionFailed` (message 'At least one of the pre-conditions you specified did not hold'), and the stored object — its body, ETag and version — is left exactly as it was. Through a Step Functions `arn:aws:states:::aws-sdk:s3:putObject` Task that refusal surfaces as a task failure (error name S3.PreconditionFailedException / S3.S3Exception depending on the integration) and the execution ends FAILED.

Emulator: the second PutObject with `If-None-Match: *` on an already-existing key is accepted with 200, so the Step Functions task SUCCEEDS and the execution ends 'SUCCEEDED'; the header is not consulted at all.

Why: If-None-Match is the primitive clients use for create-if-absent and for optimistic-concurrency leader election. Accepting the write silently overwrites data the caller explicitly asked not to clobber — a lost update — and every branch a client builds on the 412 (treat-as-already-exists, back off, read the winner) is dead code.

Fix: the PutObject handler's conditional-request validation — the precondition must be checked against the key's current state before the body is committed, and must answer 412 PreconditionFailed without mutating the object.

Traces: s3__stepfunctions.sdk-put-object-task-if-none-match-on-an-existing-key-rejected-and-the-object-kept.

## Evidence
Expected: the second execution's DescribeExecution status == 'FAILED' (the PutObject task refused with HTTP 412 / code PreconditionFailed), and GetObject still returns the first body and ETag.
Actual: `AssertionError: the second write ended 'SUCCEEDED'` — the task returned a normal PutObject response and the write was applied.
The fixed text of the AWS refusal is the code 'PreconditionFailed' with status 412; the bucket, key and ETag in the message are values from the request and the emulator's state.

## Steps to Reproduce
1. Create a bucket and PutObject a key with some body.
2. Create a state machine with a Task whose Resource is arn:aws:states:::aws-sdk:s3:putObject and Parameters {Bucket, Key (the same key), Body, IfNoneMatch: '*'}.
3. StartExecution and wait for the terminal status.
4. Observe SUCCEEDED and a replaced object, where AWS fails the task with 412 PreconditionFailed and keeps the original object.
