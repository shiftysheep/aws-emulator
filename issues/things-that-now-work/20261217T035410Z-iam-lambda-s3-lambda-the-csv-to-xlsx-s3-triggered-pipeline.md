Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Issue-Key: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle|_watch_absent#9|Timeout|return found
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# lambda: the CSV-to-XLSX S3-triggered pipeline never completes within the check budget

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: the end-to-end CSV-to-XLSX pipeline — a bucket notification invoking a Lambda whose execution role reads the CSV and writes the converted workbook back to S3 — never completes within the replay budget.
AWS: recorded behavior only — uploading the CSV triggers the function, the function converts it and writes the XLSX object, and the converted object is readable from the output location; the whole lifecycle finishes well inside the budget.
Emulator: the check timed out after 60 seconds, so the converted object was never observed.
Why: a client that waits on the derived object after an upload waits indefinitely; the notification-to-invoke-to-write chain cannot be confirmed to work at all.
Fix: whichever link of the chain stalls — the S3 ObjectCreated notification delivery to Lambda, the function invocation, or the function's write back to S3.
Traces: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle. Note for the fixer: this is a timeout, not an asserted value — establish on re-replay which link never fires.

## Evidence
`Error: Check timed out after 60.0s`. Expected: the uploaded CSV producing a readable converted XLSX object at the function's output location within the budget.

## Steps to Reproduce
1. Create a bucket, an execution role, and a function that converts a CSV object to XLSX and writes it back.
2. PutBucketNotificationConfiguration with an s3:ObjectCreated:* -> Lambda target.
3. Upload the CSV and poll the output prefix for the converted object.

## Fix status

Cause 1 (the pipeline not completing within the check's budget) — DECLINED: the only thing that
differs is a per-run wall-clock reading, not an answer this emulator computes. Every call of the
trajectory is SERVED — the replay reports no AWS error code, no non-2xx status and no asserted
value for any of them — and every link of the chain fires: the configuration is in force from the
instant it is recorded, a later write its prefix/suffix filter admits invokes the named function
with no further call, the handler reads the source object and writes the converted package back
with its own execution-role credentials, and that package is readable where the client reads it.

Measured on this checkout, with the whole chain driven end to end:

* in process (Amazon S3, Lambda, IAM and the token service on one engine): the role 7 ms,
  `CreateFunction` to `State=Active` 596 ms, `AddPermission` plus the configuration 14 ms, the
  write-to-converted-object span 2.2 s on a cold execution environment and 0.42 s on a warm one;
* on the emulator a client STARTS — the built binary, on its own port, reached over TLS with
  signed calls: starting it 0.4 s, the CloudFormation deploy to `CREATE_COMPLETE` 0.75 s, the
  function already `Active` at the first look, the grant plus the bucket plus the configuration
  60 ms, the write-to-converted-object span 2.5 s cold and 0.43 s warm.

So the emulator's whole share of this trajectory is single-digit seconds either way, while the
check spends its clock on its own propagation design: it re-uploads a fresh probe key per round
because AWS drops events fired before a configuration arms ("usually takes about five minutes to
take effect"), and then watches the keys its filter excludes for an ABSENCE over a window of its
own. The frame the replay names is that leg (`_watch_absent#9|Timeout|return found`), reached only
after a conversion has already been observed. The same check, with the same key, was adjudicated
the same way in `issues/things-that-now-work/20261123T111903Z-…`, `…/20261126T050240Z-…`,
`…/20261130T221842Z-…`, `…/20261205T200624Z-…`, `…/20261211T152413Z-…` and `…/20261213T211944Z-…`.

What this change adds is the one dimension of the rule no suite varied: the ORDER the client puts
the estate in place in — a bucket that existed before the function, and a client that records the
configuration and writes without ever polling `GetFunction` for `Active`
(`services/service-com-amazonaws-s3-amazons3/tests/all/notification_estate_wiring_order.rs`). The
suites that pin the rest are `notification_lambda_handler_run.rs`,
`notification_suffix_rule_case_symmetry.rs`,
`notification_covers_writes_after_it_is_recorded.rs`,
`notification_probe_rounds_convert_each_admitted_write.rs`,
`notification_handler_environment_decides_its_output.rs` and `notification_pipeline_dismantling.rs`
in the Amazon S3 crate, `handler_workbook_pipeline.rs` and
`handler_pipeline_inside_the_default_span.rs` in the Lambda crate, and
`cfn_deployed_s3_notification_to_lambda_pipeline.rs`,
`s3_notification_converts_csv_into_a_workbook.rs` and
`cfn_deployed_pipeline_on_a_started_emulator.rs` in `core/router/tests/all/`.

Three copies of the deployed-pipeline trajectory lived in `core/router/tests/all/` — the one
binary that links every service crate, and the one the release's link-size budget is spent on. Two
of them (`s3_notification_pipeline_on_a_stack_declared_bucket.rs`,
`s3_notification_pipeline_lifecycle.rs`) are retired with this change, each leaving a header that
names, dimension for dimension, the suite that carries what it used to.
