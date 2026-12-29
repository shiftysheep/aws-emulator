Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__lambda__logs__s3.serverless-remove-bucket-not-empty-blocks-stack-delete
Issue-Key: cloudformation__iam__lambda__logs__s3.serverless-remove-bucket-not-empty-blocks-stack-delete|_npm_install_serverless#12|Timeout|r = subprocess.run(
Issue-Commit: 420350f825c98dc2b3ede9e89f2eda74a3dff373

# cloudformation + iam + lambda + logs + s3: the `serverless remove` check still reaches no verdict, because its 60 s budget is spent installing the Serverless Framework before the emulator is called (1 cause, not an emulator defect)

> _This report CARRIES FORWARD the replay key of
> `20261201T020217Z-cloudformation-iam-lambda-logs-s3-the-serverless-remove.md`, which is now
> under `issues/things-that-now-work/`. That report asked for "the stack-delete path in the
> CloudFormation DeleteStack handler and the stack-resource state behind it … together with the
> S3 DeleteBucket validation that must answer 409 BucketNotEmpty for a bucket that still holds
> objects"; both are implemented and are now pinned end to end over five services' wires by
> `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/serverless_estate_removal_blocked_by_a_held_bucket.rs`
> beside `tests/all/blocked_bucket_delete_retried_after_remediation.rs` and
> `tests/all/refused_resource_sdk_exception.rs`. The check STILL does not pass, for the single
> reason below, which is not in any service crate — so the key is re-filed here so it stays
> attributed to a cause instead of being recorded as working._

## Operation
DeleteStack (and the `npm install serverless@3.40.0` step the check runs before it)

## Description

Cause 1 of 1: the check's own 60 s budget is consumed by the Serverless Framework install it
runs before it touches the emulator, so nothing downstream of that install is graded.

The replay key the check reports is
`…|_npm_install_serverless#12|Timeout|r = subprocess.run(`: the timeout fires at the
`subprocess.run(` call of the harness's `_npm_install_serverless` step — `npm install
serverless@3.40.0`, a registry install of the Serverless Framework v3 package tree — and the
only output is `Error: Check timed out after 60.0s`, with no traceback, no emulator response and
no assertion frame. `serverless deploy`, `serverless remove`, the
`DELETE_IN_PROGRESS` → `DELETE_FAILED` poll and every refusal the check grades all come AFTER
that step, so none of them ran.

Emulator: the behaviour the check would grade is served. A `DeleteStack` over a stack whose
bucket still holds an object settles `DELETE_FAILED` with exactly one `DELETE_FAILED` resource
event for that bucket, whose `ResourceStatusReason` is the resource-handler envelope carrying
Amazon S3's own sentence, `Service: S3`, `Status Code: 409`, both call ids and
`HandlerErrorCode: GeneralServiceException`; Amazon S3 refuses the same `DeleteBucket` itself
with HTTP 409 `BucketNotEmpty` and keeps what the bucket held; every resource no service refused
is already gone; and the identical `DeleteStack`, repeated once the bucket is emptied, reaches
`DELETE_COMPLETE`, after which Amazon S3 answers `NoSuchBucket`, AWS Lambda
`ResourceNotFoundException`, IAM `NoSuchEntity`, Amazon CloudWatch Logs
`ResourceNotFoundException` and CloudFormation `ValidationError` for what each of them held.

Why: nothing in a service crate can shorten a package install the replay harness runs in a
subprocess, so this key cannot be closed by emulator work. It is recorded here rather than
closed so that a later run under a budget that admits the install — or a harness that installs
the toolchain once outside the per-check cap — has a cause to attribute the check to, and so
that the check is not counted as passing while it still times out.

Fix: none available inside the emulator. What would make this check gradable is harness-side: a
per-check budget that accommodates `npm install serverless@3.40.0`, or an install hoisted out of
the measured window (a pre-warmed `node_modules`, a cached package store). If a future replay
gets past the install and then diverges, that divergence is a NEW cause and belongs in its own
report, with the emulator-side rule as pinned by the suites named above.

Traces: cloudformation__iam__lambda__logs__s3.serverless-remove-bucket-not-empty-blocks-stack-delete.

## Evidence
Replay of the check against this checkout: 1 of 1 failed,
`[mismatch] Error: Check timed out after 60.0s`, verdict `failed`, the key reported
`still_failing`, `unchanged: true` across two replays taken before and after the proof suite was
added — the second confirming that no emulator change moves this key, because no emulator call
is reached.

Expected: the install completes inside the check's window so the deploy, the blocked removal and
the refusals after it can be graded.
Actual: the 60 s cap fires inside the install subprocess; no emulator response is captured at
all.

## Steps to Reproduce
1. Replay `cloudformation__iam__lambda__logs__s3.serverless-remove-bucket-not-empty-blocks-stack-delete`
   against a build of this checkout, and read the reported key: the frame is
   `_npm_install_serverless#12 | Timeout | r = subprocess.run(`.
2. For the emulator-side behaviour the check would grade, run
   `cargo test -p service-com-amazonaws-cloudformation-cloudformation --test all serverless_estate_removal_blocked_by_a_held_bucket`:
   the blocked removal settles `DELETE_FAILED` with one event per refused resource, Amazon S3
   refuses the direct `DeleteBucket` with 409 `BucketNotEmpty`, and the emptied retry reaches
   `DELETE_COMPLETE` with every owning service answering its own absence refusal.
