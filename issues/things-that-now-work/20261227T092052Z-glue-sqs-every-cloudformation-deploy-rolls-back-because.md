Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__sqs.deploy-glue-crawler-with-sqs-event-queue-positive glue__sqs.deploy-eventbridge-glue-job-state-rule-to-sqs-positive glue__sqs.deploy-eventbridge-rule-missing-target-permission-negative glue__sqs.deploy-glue-crawler-role-trust-policy-positive glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive glue__sqs.deploy-stack-update-changes-sqs-queue-arn-positive glue__sqs.deploy-sqs-queue-policy-missing-glue-principal-negative
Issue-Key: glue__sqs.deploy-glue-crawler-with-sqs-event-queue-positive|_deploy_cfn#7|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}: {reasons}")
Issue-Key: glue__sqs.deploy-eventbridge-glue-job-state-rule-to-sqs-positive|_deploy_cfn#10|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: glue__sqs.deploy-eventbridge-rule-missing-target-permission-negative|_deploy_cfn#11|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: glue__sqs.deploy-glue-crawler-role-trust-policy-positive|_deploy_cfn#7|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive|_deploy_cfn#8|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: glue__sqs.deploy-stack-update-changes-sqs-queue-arn-positive|_deploy_cfn#8|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: glue__sqs|CreateBucket|BucketAlreadyOwnedByYou
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.sqs#AmazonSQS
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# glue__sqs: every CloudFormation deploy rolls back because its AWS::S3::Bucket is refused 400 AuthorizationHeaderMalformed ("expecting 'us-east-1'"), and the undeletable leftover bucket then breaks the follow-on CreateBucket

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — a CloudFormation-managed AWS::S3::Bucket cannot be created, so every deploy-based check under this service heading ends ROLLBACK_COMPLETE before the EventBridge-rule / crawler-DLQ / crawler-event-queue / stack-update behavior it grades is reached, and because the rollback's own DeleteBucket is refused by the same mismatch the bucket is left behind — which then refuses the check that re-creates it directly. Failing checks: glue__sqs.deploy-eventbridge-glue-job-state-rule-to-sqs-positive, .deploy-eventbridge-rule-missing-target-permission-negative, .deploy-glue-crawler-role-trust-policy-positive, .deploy-glue-crawler-sqs-dlq-configured-positive, .deploy-glue-crawler-with-sqs-event-queue-positive (prints the reason verbatim), .deploy-stack-update-changes-sqs-queue-arn-positive, and .deploy-sqs-queue-policy-missing-glue-principal-negative (the leftover-bucket consequence).

AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that same region; the call succeeds, the resource reaches CREATE_COMPLETE, and when a stack rolls back the bucket it created is deleted again. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the Authorization header's credential-scope region is not the region the addressed endpoint serves, and AWS never raises it for CloudFormation's own CreateBucket/DeleteBucket. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`, both regions being values taken from the request and the endpoint.

Emulator: the bucket resource (`DataBucket`) is answered CREATE_FAILED with HTTP 400 AuthorizationHeaderMalformed wrapped by the resource handler, CloudFormation rolls the stack back to ROLLBACK_COMPLETE, and the rollback's DeleteBucket is refused identically ("the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..."), so the created bucket survives the rollback. In glue__sqs.deploy-sqs-queue-policy-missing-glue-principal-negative that leftover is the visible failure: after the (expected) rollback the check rebuilds the same estate directly against the service APIs and its own CreateBucket for that bucket name is answered BucketAlreadyOwnedByYou, aborting the check. Direct S3 calls from the checks' own sessions succeed in this run, so the CloudFormation resource provider and the S3 authorization check disagree about which region this endpoint serves.

Why: no Glue/SQS estate that stages crawler data in a stack-owned bucket can be deployed through CloudFormation; positive scenarios cannot stand the estate up, negative scenarios report the right terminal status for an entirely wrong cause (an operator is told the request was mis-signed rather than which property AWS rejected), and the undeletable leftover bucket poisons every later attempt to create that name, turning a one-off deploy failure into a permanently blocked namespace.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and the S3 handler's authorization-header region check must agree on the region this deployment serves — the provider must address and sign S3 in the stack's own region, and the S3 request-authorization path must accept that region instead of a hard-coded us-east-1, so that both the create and the rollback's delete succeed and no leftover bucket remains.

Traces: the seven check ids in trace_ids; the verbatim resource reason is in .deploy-glue-crawler-with-sqs-event-queue-positive and the leftover-bucket consequence in .deploy-sqs-queue-policy-missing-glue-principal-negative.

## Evidence
Expected (AWS): the stack's AWS::S3::Bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE (positive checks) or fails on the resource actually under test (negative checks); a rolled-back stack deletes the bucket it created, so a later CreateBucket for that name succeeds.

Actual (emulator), glue__sqs.deploy-glue-crawler-with-sqs-event-queue-positive:
  AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE: DataBucket(CREATE_FAILED): Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (...)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)

The other five deploy checks report only the terminal status:
  .deploy-eventbridge-glue-job-state-rule-to-sqs-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  .deploy-eventbridge-rule-missing-target-permission-negative -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  .deploy-glue-crawler-role-trust-policy-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  .deploy-glue-crawler-sqs-dlq-configured-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  .deploy-stack-update-changes-sqs-queue-arn-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE

The leftover-bucket consequence, glue__sqs.deploy-sqs-queue-policy-missing-glue-principal-negative (verdict=error):
  botocore.errorfactory.BucketAlreadyOwnedByYou: An error occurred (BucketAlreadyOwnedByYou) when calling the CreateBucket operation: Your previous request to create the named bucket succeeded and you already own it.
raised by the check's own `_create_bucket(ctx, s3, bucket_name, ctx.region)` after the stack that declared the same `DataBucket` had already rolled back — i.e. the rolled-back stack created the bucket and never deleted it.

In the quoted S3 message the fixed text is "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; the region tokens, request ids, request token and stack/bucket names are per-run values, not requirements.

Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]; AuthorizationHeaderMalformed is not among them.

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with a template of `{"EventQueue": AWS::SQS::Queue, "DataBucket": AWS::S3::Bucket (BucketName set), "CrawlerRole": AWS::IAM::Role, "GlueDatabase": AWS::Glue::Database, "Crawler": AWS::Glue::Crawler with an S3Target carrying EventQueueArn}`.
3. Poll DescribeStacks to terminal: ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. DescribeStackEvents: DataBucket is CREATE_FAILED wrapping an S3 400 AuthorizationHeaderMalformed ("the region '<signed>' is wrong; expecting '<expected>'"), and the same refusal is reported for the rollback's DeleteBucket.
5. After the rollback, call S3 CreateBucket for that same bucket name with the check's own session: it answers BucketAlreadyOwnedByYou — the rolled-back stack left the bucket behind.
6. For contrast, CreateBucket a fresh name directly with the same session/region: it succeeds, so only the CloudFormation-internal S3 call is refused.
7. Replay the seven checks in trace_ids.
