Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3.s3-object-created-timeout-reaches-on-failure-bucket-and-post-deadline-write-never-lands
Issue-Key: lambda__s3.s3-object-created-timeout-reaches-on-failure-bucket-and-post-deadline-write-never-lands|_wait_for#39|AssertionError|raise AssertionError(f"nothing after {want_s:.0f}s: {what}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda__s3: an asynchronous S3-notification invoke that times out writes no record to its OnFailure destination

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFunctionEventInvokeConfig

## Description
Cause 1 of 1: a function invoked asynchronously by an S3 ObjectCreated notification whose handler exceeds its timeout never produces an on-failure destination record.
AWS: recorded behavior only. When an asynchronous invocation exhausts its retries because the handler timed out, Lambda delivers the async failure envelope to the destination named by PutFunctionEventInvokeConfig's DestinationConfig.OnFailure (here an S3 bucket) — the record names the failing invocation and its error — and any write the handler attempts after its deadline never lands.
Emulator: no on-failure record appears for the timed-out object within 240 s of polling, so the destination is never written (AssertionError: nothing after 240s: no on-failure record for the object whose handler timed out).
Why: a client that relies on an OnFailure destination to capture timed-out asynchronous work loses those events entirely and has no record that the invocation ever failed.
Fix: the asynchronous invocation retry/terminal handling in the Lambda event-invoke path — a handler timeout must exhaust retries and emit the failure envelope to the configured OnFailure destination.
Traces: lambda__s3.s3-object-created-timeout-reaches-on-failure-bucket-and-post-deadline-write-never-lands.

## Evidence
AssertionError: nothing after 240s: no on-failure record for the object whose handler timed out — polling the OnFailure destination bucket after an S3 ObjectCreated notification invoked a handler that exceeds its Timeout.

## Steps to Reproduce
1. Create a function whose handler sleeps past its Timeout, and set PutFunctionEventInvokeConfig with MaximumRetryAttempts=0 and DestinationConfig.OnFailure pointing at an S3 bucket.
2. Arm an S3 ObjectCreated notification on a source bucket for that function.
3. Put an object; poll the on-failure destination for the failure record.
