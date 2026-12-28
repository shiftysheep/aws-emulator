Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Issue-Key: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle|_watch_absent#9|Timeout|return found
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 76e99868ba614ebf5cfc0ef3e884f3446351e91f

# iam__lambda__s3: the CSV-to-xlsx pipeline lifecycle stalls — an armed ObjectCreated notification on raw/ produces no converted object, so the propagation probe never converges

> _Note: this issue was identified against the code base at commit `76e99868ba614ebf5cfc0ef3e884f3446351e91f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketNotificationConfiguration

## Description
Cause 1 of 1: an S3 bucket notification armed on the s3:ObjectCreated:* event for the raw/ prefix never invokes the target Lambda, so the event-driven CSV-to-xlsx pipeline produces no output object and the check's propagation probe never converges; the check is cut off by the harness budget (60s) with no verdict.

AWS: recorded behavior only — S3 PutBucketNotificationConfiguration with a LambdaFunctionConfigurations entry for s3:ObjectCreated:* and a key prefix filter arms the bucket, and thereafter every PutObject under that prefix asynchronously invokes the named function (the function must carry a lambda:AddPermission grant for s3.amazonaws.com; the check creates it). The S3 User Guide states a notification configuration change "usually takes about five minutes to take effect" and that events firing before it arms are dropped and never redelivered, which is why the check probes in rounds for up to 540s rather than once. Keys that the prefix/suffix filter rejects must produce nothing. On the recording, a fresh CSV put under raw/ yields exactly one .xlsx under the stack's output prefix, stamped application/vnd.openxmlformats-officedocument.spreadsheetml.sheet, with no further API call.

Emulator: the check reports only `Error: Check timed out after 60.0s`. The solve phase's propagation loop puts a fresh CSV under raw/ each round and lists the output prefix, exiting as soon as ANY new key appears; its own failure text is "no fresh CSV under raw/ produced any new object under <prefix> within 540.0s over N rounds — the notification never armed". The emulator produced no new key, so the loop spun until the harness budget expired and the post_invoke/cleanup/destroy phases never ran. Every other deploy-e2e-lifecycle check in this suite completes inside the same 60s budget, so the budget is not the distinguishing factor. Two open issues describe the same shape for neighbouring estates but do not carry this check's replay key, so they are named here rather than relied on: 20261207T100134Z-lambda-s3-an-armed-s3-objectcreated-lambda-notification.md and 20261103T093042Z-cloudformation-iam-lambda-s3-a-corrected-bucket-lambda.md.

Why: a client that builds the canonical event-driven pipeline (PutBucketNotificationConfiguration + AddPermission + PutObject) sees the write succeed and the handler never run, so no derived object ever appears and no error is reported anywhere. The failure is silent: there is nothing to retry and nothing to read, and any integration test or backfill that waits for the derived object hangs instead of failing.

Fix: the S3 notification dispatcher — the component that evaluates a bucket's LambdaFunctionConfigurations (event-type match, prefix/suffix filter) on object creation and performs the asynchronous Lambda invoke — together with the Lambda async invoke path it hands off to. The notification configuration itself is accepted; what is missing is delivery.

Traces: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle (mismatch, "Check timed out after 60.0s").

## Evidence
Expected (recorded AWS behavior): after the pipeline is created (IAM role, Lambda function Active, AddPermission for s3.amazonaws.com, PutBucketNotificationConfiguration for s3:ObjectCreated:* under raw/), a PutObject of a fresh CSV under raw/ yields one new .xlsx under the stack's output prefix within the propagation window, while filter-rejected keys yield nothing; the backfill of the three pre-seeded CSVs likewise yields one .xlsx per CSV.

Actual (emulator): the check produced no assertion at all — `Error: Check timed out after 60.0s`. The solve phase's backfill/propagation polls (list the output prefix after each PutObject; 15s rounds inside a 540s budget) never observed any new key, so the probe never returned and the later phases (post_invoke rollback, cleanup, destroy) never ran.

## Steps to Reproduce
1. Deploy the check's template (deployments/cfn-etl-bucket/template.json) and read the ETLBucketName and output-prefix outputs.
2. Seed three CSV objects under raw/.
3. Create the IAM role and the converter Lambda, wait for State Active, call lambda AddPermission granting s3.amazonaws.com invoke, then call s3 PutBucketNotificationConfiguration with a LambdaFunctionConfigurations entry for s3:ObjectCreated:* filtered to prefix raw/.
4. PutObject a fresh CSV under raw/ and list the output prefix repeatedly.
5. Observe no new object ever appears under the output prefix — the function is never invoked and no log group is created for it.

## Fix status

Cause 1 (the armed notification producing no converted object) — the delivery it reports as absent is
present, and what really stopped this check at this commit was one step EARLIER, in the stack that
creates the ETL bucket.

FIXED: CloudFormation addressed every in-process call it makes for itself (Amazon S3, IAM) at ONE
fixed Region's endpoint while signing for the stack's own Region, so outside that Region every S3
call it made was refused `AuthorizationHeaderMalformed` — the `AWS::S3::Bucket` resource failed and
the stack settled at `ROLLBACK_COMPLETE`, and a `TemplateURL` fetch was refused `ValidationError`
carrying the same sentence. Both hops are now built by the workspace's single in-process client
constructions, which address a Region's own endpoint and sign for that same Region.

DECLINED on the residual: with the stack deploying, the replay's frame moves off the deploy-phase
wait (`_poll#6|Timeout|time.sleep(interval_s)`) and onto `_watch_absent#9`, the leg this check reaches
only after a conversion has already been observed and which watches the keys its filter excludes for
an ABSENCE over a window of its own. What differs there is a wall-clock reading under the harness's
60 s cut, not an answer this emulator computes; every call of the trajectory is served. The same key
was adjudicated the same way in `20261123T111903Z-…`, `20261126T050240Z-…`, `20261130T221842Z-…`,
`20261205T200624Z-…`, `20261211T152413Z-…`, `20261213T211944Z-…` and `20261217T035410Z-…`.

The rule is pinned end to end, in three Regions, by
`core/router/tests/all/s3_notification_pipeline_in_the_requests_region.rs`.
