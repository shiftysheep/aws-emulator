Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__iam__lakeformation__s3.e2e-troubleshoot-glue-job-table-read-failure-lifecycle
Issue-Key: glue__iam__lakeformation__s3.e2e-troubleshoot-glue-job-table-read-failure-lifecycle|phase#3|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lakeformation#AWSLakeFormation com.amazonaws.s3#AmazonS3
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# glue__iam__lakeformation__s3: the troubleshoot-glue-job-table-read-failure lifecycle stops in phase 1 — the stack carrying its AWS::S3::Bucket ends ROLLBACK_COMPLETE

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — the five-phase lifecycle that diagnoses a Glue job failing to read a Lake Formation-governed table never gets past its deploy phase: the stack ends ROLLBACK_COMPLETE. Failing check: glue__iam__lakeformation__s3.e2e-troubleshoot-glue-job-table-read-failure-lifecycle.

AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that same region; it succeeds and the resource reaches CREATE_COMPLETE, so the Glue database/table registered with Lake Formation over that bucket, and the job role granted on it, can be created. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the Authorization header's credential-scope region is not the region the addressed endpoint serves. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`, both regions taken from the request and the endpoint.

Emulator: the deploy phase's stack reaches ROLLBACK_COMPLETE. The check prints no resource reason, but the identical AWS::S3::Bucket refusal is printed verbatim by sibling groups in this same replay (athena__glue__s3.deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative, glue__sqs.deploy-glue-crawler-with-sqs-event-queue-positive): HTTP 400 AuthorizationHeaderMalformed, "the region 'us-west-2' is wrong; expecting 'us-east-1'", wrapped by the resource handler, with the rollback's own DeleteBucket refused the same way. Hypothesis: the stack's data bucket is the failing resource for that same signing mismatch — it is the S3 resource everything in this estate depends on, and direct S3 calls from the check's own session succeed in this run, so only the CloudFormation-internal S3 call is refused.

Why: a client cannot deploy a Lake Formation-governed Glue estate through CloudFormation at all; the troubleshooting path this check grades (job read refused, grant diagnosed, grant added, read succeeds) is unreachable and the stack event blames a mis-signed request rather than any template property.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves — the provider must address and sign S3 in the stack's own region, and the S3 authorization path must accept that region instead of a hard-coded us-east-1.

Traces: glue__iam__lakeformation__s3.e2e-troubleshoot-glue-job-table-read-failure-lifecycle.

## Evidence
Expected (AWS): the deploy phase's stack reaches CREATE_COMPLETE and the lifecycle proceeds to its remaining four phases.

Actual (emulator):
  AssertionError: [phase 1/5 deploy] stack sim2real-gluelf-e2e-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE

The AWS::S3::Bucket reason, printed verbatim by sibling checks replayed against the same emulator in this run:
  'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)'
Fixed text: "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; the region tokens, request ids and the stack/bucket names are per-run values.

Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]; AuthorizationHeaderMalformed is not among them.

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with the lifecycle's template (an AWS::S3::Bucket, a Glue database/table over it, a Lake Formation resource registration and an IAM role for the Glue job).
3. Poll DescribeStacks to terminal: ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. DescribeStackEvents and read the bucket's CREATE_FAILED ResourceStatusReason: an S3 400 AuthorizationHeaderMalformed naming a region mismatch, with the rollback's DeleteBucket refused identically.
5. Call S3 CreateBucket directly with the same session/region: it succeeds.
6. Replay glue__iam__lakeformation__s3.e2e-troubleshoot-glue-job-table-read-failure-lifecycle.
