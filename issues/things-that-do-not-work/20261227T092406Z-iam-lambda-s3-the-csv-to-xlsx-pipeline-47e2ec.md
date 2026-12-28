Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Issue-Key: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle|_poll#6|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# iam__lambda__s3: the CSV-to-XLSX pipeline replay never reaches a terminal state — the deploy phase settles at no status within the suite's budget

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite heading `### iam__lambda__s3`, grounded in the failing check in trace_ids, which the replay did not mark ALREADY FILED or OWNED.

=== Cause 1 of 1: the deploy phase of the CSV-to-XLSX pipeline replay never settles, so the check produces no result at all ===
AWS: CreateStack of the check's deployments/cfn-etl-bucket template mints a StackId and the stack settles at DescribeStacks StackStatus CREATE_COMPLETE (Smithy: CreateStack output CreateStackOutput$StackId; DescribeStacks -> Stack$StackStatus, enum StackStatus value CREATE_COMPLETE) within the check's declared budget, after which its seven phases (deploy, setup, pre_invoke, solve, post_invoke, cleanup, destroy) run; the dominant declared wait is the ~5 minutes S3 takes to arm a PutBucketNotificationConfiguration. Recorded behavior only for the timings.
Emulator: the replay reports 'Check timed out after 60.0s' — no terminal stack status was ever observed, so not one of the seven phases completed. Hypothesis: the stack's AWS::S3::Bucket rolls back as it does under every sibling heading in this replay (the handler there relays 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' ... " (HandlerErrorCode: InvalidRequest)'), and this check's wait loop breaks only on CREATE_COMPLETE or a status ending in FAILED, so ROLLBACK_COMPLETE spins until the budget rather than being reported — exactly the pattern the already-filed sibling 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md recorded for its own retain-policy check. It is filed separately rather than folded into that bucket cause because the replay recorded no status for it, so it must be re-run and confirmed rather than assumed closed.
Why: a client gets neither a success nor a refusal — the deploy simply never settles, which no AWS operation does; and an ETL pipeline over a stack-created bucket cannot be provisioned at all.
Fix: the CloudFormation crate's AWS::S3::Bucket resource handler and the Region its S3 client resolves and signs for (equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created with LocationConstraint = the request Region); after that, re-replay this check and, if it still does not settle, trace which stack or S3 notification state never reaches a terminal value.
Traces (check ids): iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle.

No open issue carries this replay key.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1398/1614 passed (86.6%). The `### iam__lambda__s3` heading's single failure is in trace_ids and is not marked ALREADY FILED or OWNED.

- e2e-csv-to-xlsx-pipeline-lifecycle [mismatch]: 'Check timed out after 60.0s'. The check declares PHASES = (deploy, setup, pre_invoke, solve, post_invoke, cleanup, destroy) over deployments/cfn-etl-bucket/template.json and documents a 540 s budget for the S3 notification-config arming alone, so its first phase is a CloudFormation deploy of a bucket-bearing stack. The suite reports no stack status for it, which is itself the evidence: no terminal state was reached.
- Corroborating, from the same replay under sibling headings: every bucket-bearing stack settles at ROLLBACK_COMPLETE and the AWS::S3::Bucket handler's reason is S3's AuthorizationHeaderMalformed 'the region \'us-west-2\' is wrong; expecting \'us-east-1\''. Region names, request ids and tokens there are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. In the request Region (us-west-2 in the replay), CreateStack the check's deployments/cfn-etl-bucket/template.json and poll DescribeStacks until terminal, breaking on ANY terminal status (not only CREATE_COMPLETE or *_FAILED): record what it settles at and how long it takes. AWS reaches CREATE_COMPLETE.
3. Call DescribeStackEvents(StackName=<StackId>) and read the CREATE_FAILED row's LogicalResourceId and ResourceStatusReason.
4. Minimal repro: CreateStack in the same Region with TemplateBody {"AWSTemplateFormatVersion":"2010-09-09","Resources":{"Bucket":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}}; it must reach CREATE_COMPLETE with HeadBucket answering 200 on the Ref value.
5. After the fix, re-replay the check and confirm all seven phases run: PutBucketNotificationConfiguration arms, an uploaded CSV produces an XLSX object stamped application/vnd.openxmlformats-officedocument.spreadsheetml.sheet, and cleanup/destroy complete.
