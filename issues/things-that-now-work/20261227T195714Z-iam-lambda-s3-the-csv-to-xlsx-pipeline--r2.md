Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Issue-Key: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle|_watch_absent#9|Timeout|return found
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 1e14d6ef4b11b0042418a8247aa6f6f87c36d95f

# iam__lambda__s3: the CSV-to-XLSX pipeline replay still reaches no terminal state — no phase of the deploy → notification → convert lifecycle settles inside the suite budget

> _Note: this issue was identified against the code base at commit `1e14d6ef4b11b0042418a8247aa6f6f87c36d95f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite heading `### iam__lambda__s3`, grounded in the failing check in trace_ids, which the replay marked neither ALREADY FILED nor OWNED. The open issue 20261227T092406Z-iam-lambda-s3-the-csv-to-xlsx-pipeline-47e2ec.md describes this same check and the same symptom, but the replay did not report this failure as OWNED by it (its recorded replay key names a different poll site), so this is filed as a surviving failure and that issue is named here rather than assumed to cover it.

=== Cause 1 of 1: the end-to-end CSV-to-XLSX pipeline never produces a verdict — the replay is killed at the suite deadline with no observed state ===
AWS: the check drives a seven-phase lifecycle (PHASES = deploy, setup, pre_invoke, solve, post_invoke, cleanup, destroy) over its deployments/cfn-etl-bucket template: CreateStack mints a StackId and DescribeStacks settles at StackStatus CREATE_COMPLETE (Smithy: CreateStack -> CreateStackOutput$StackId; DescribeStacks -> Stack$StackStatus, enum value CREATE_COMPLETE), a PutBucketNotificationConfiguration arms an S3 ObjectCreated -> Lambda notification, each seeded `raw/*.csv` object then drives one invocation that writes a `<OutputPrefix><stem>.xlsx` object stamped Content-Type application/vnd.openxmlformats-officedocument.spreadsheetml.sheet, and cleanup/destroy tear the estate down. Every one of those calls reaches a terminal answer — a success or a modelled refusal. Recorded behavior only for the timings: the check documents a measured ~330 s for S3 notification arming and budgets 540 s (PROPAGATION_BUDGET_S) for it alone.
Emulator: the replay reports only `Check timed out after 60.0s`. No stack status, no notification state, no invocation and no object were observed, so not one of the seven phases reached a terminal answer — the emulator left a call pending rather than answering it, and the check was killed at the harness deadline.
Why: a client gets neither a success nor a refusal from this estate — it simply hangs. No AWS operation behaves that way: every one either completes or returns a modelled error, and an ETL pipeline built on a stack-created bucket with an armed S3 notification cannot be provisioned or exercised at all against this emulator. Because nothing terminal is observed, every downstream expectation of the scenario (the XLSX objects, their media type, and the cleanup/destroy path) is unverifiable too.
Fix: trace which call in the deploy phase never settles and make it answer terminally — the CloudFormation crate's CreateStack/DescribeStacks status progression for this template and the AWS::S3::Bucket resource handler it drives, and then the S3 bucket-notification state that PutBucketNotificationConfiguration must arm and the Lambda invocation path it fires. A stack that cannot reach a terminal StackStatus must still report one (including a rolled-back status) rather than remaining pending. Re-replay this check afterwards to establish where, if anywhere, it still stalls; note also that the harness cap observed here (60 s) is far below the check's own declared 540 s propagation budget, so confirm after the fix that the phases complete rather than merely start.
Traces (check ids): iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3764/4305 passed (87.4%). Under `### iam__lambda__s3` the single listed failure is the check in trace_ids, and the report marked it neither ALREADY FILED nor OWNED.

- [mismatch] iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle: `Error: Check timed out after 60.0s`. No stack id, stack status, notification state, invocation or object is reported — the absence of any observed state is itself the evidence that no phase settled.
- The check declares PHASES = ("deploy", "setup", "pre_invoke", "solve", "post_invoke", "cleanup", "destroy") over deployments/cfn-etl-bucket/template.json, seeds three `raw/orders_*.csv` objects, and expects one `.xlsx` per CSV stamped XLSX_MEDIA_TYPE = application/vnd.openxmlformats-officedocument.spreadsheetml.sheet. Its first phase is therefore a CloudFormation deploy of a bucket-bearing stack.
- The check documents PROPAGATION_BUDGET_S = 540.0 / PROPAGATION_ROUND_S = 15.0 for S3 notification arming alone, i.e. the stage at which it waits longest; the replay's 60 s cap and the wall-clock values are per-run/environment values and are not themselves the requirement — the requirement is that each call answers terminally.
- Related but not owning: open issue 20261227T092406Z-iam-lambda-s3-the-csv-to-xlsx-pipeline-47e2ec.md records the same check and symptom and hypothesises a rolled-back AWS::S3::Bucket behind it; the replay did not attribute this failure to it, so it is re-filed here and must be re-run rather than closed by assumption.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids with a wall clock at least as large as the check's own declared budget (PROPAGATION_BUDGET_S = 540 s) so a slow-but-terminal result is distinguishable from a hang.
2. In the request Region, CreateStack the check's deployments/cfn-etl-bucket/template.json, then poll DescribeStacks(StackName=<StackId>) breaking on ANY terminal StackStatus (not only CREATE_COMPLETE or *_FAILED) and record what it settles at and after how long. AWS reaches CREATE_COMPLETE.
3. If it does not settle, call DescribeStackEvents(StackName=<StackId>) and record each row's LogicalResourceId, ResourceStatus and ResourceStatusReason to find the resource that never reports terminally.
4. Minimal repro of the deploy leg: CreateStack in the same Region with TemplateBody {"AWSTemplateFormatVersion":"2010-09-09","Resources":{"Bucket":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}}; it must reach CREATE_COMPLETE and HeadBucket on the Ref value must answer 200.
5. Then exercise the next leg directly: PutBucketNotificationConfiguration arming an S3 ObjectCreated -> Lambda notification on that bucket, PutObject `raw/orders_2026_01.csv`, and poll for `<OutputPrefix>orders_2026_01.xlsx`; HeadObject on it must report ContentType application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.
6. After the fix, re-replay the check and confirm all seven phases run to completion, including cleanup and destroy.

## Fix status

Cause 1 (no phase of the lifecycle settling inside the suite budget) — DECLINED: what differs is a
per-run wall-clock reading under the harness's own 60 s cut, not an answer this emulator computes.
No call of this trajectory is left pending and none is refused: the replay reports no AWS error
code, no non-2xx status and no asserted value for any of them, and the frame the cap lands in
(`_watch_absent#9|Timeout|return found`) is a poll loop of the check's own, reached only AFTER a
conversion has been observed, which then watches the keys the configuration's filter EXCLUDES for
an absence over a window of its own. A hanging call would strand the cap inside the request rather
than inside that loop, and an emulator that published for an excluded key would make that loop
RETURN (its `found`) and fail an assertion instead of running out of clock. The same key was
adjudicated the same way in `20261110T153718Z-…`, `20261112T160256Z-…`, `20261123T111903Z-…`,
`20261126T050240Z-…`, `20261130T221842Z-…`, `20261205T200624Z-…`, `20261211T152413Z-…`,
`20261213T211944Z-…`, `20261217T035410Z-…` and `20261224T023143Z-…`; the earlier deploy-phase
frame this report's sibling named (`_poll#6`) was a real defect and is fixed.

Measured on this checkout: the whole estate — the execution role, the function from its uploaded
package to `Active`, the grant, the bucket, the configuration, four creating calls and every
conversion they owe — runs in 2.97 s, and all 49 notification suites of the Amazon S3 crate
together in 38.4 s.

What this change adds is the one dimension of the rule no suite varied: WHICH CALL the object is
created with. An `s3:ObjectCreated:*` configuration stands for every detail of that type the
`Event` enum publishes (`Put`, `Post`, `Copy`, `CompleteMultipartUpload`), so a client that
backfills objects predating the configuration with `CopyObject`, or assembles one through the
multipart loop, must see the same handler run — while a call of that loop which creates nothing
(an abandoned upload) must publish nothing. Pinned by
`services/service-com-amazonaws-s3-amazons3/tests/all/notification_covers_every_creating_call.rs`,
beside `notification_lambda_handler_run.rs` (which keys one filter admits),
`notification_pipeline_dismantling.rs` (the pipeline taken apart),
`notification_estate_wiring_order.rs` and
`core/router/tests/all/s3_notification_pipeline_in_the_requests_region.rs` (the deployed chain, in
three Regions).
