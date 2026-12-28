Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__glue__kinesis__s3.e2e-kds-firehose-iceberg-athena-lifecycle
Issue-Key: firehose__glue__kinesis__s3.e2e-kds-firehose-iceberg-athena-lifecycle|phase#10|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.glue#AWSGlue com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# firehose__glue__kinesis__s3: the KDS→Firehose→Iceberg→Athena lifecycle stops in phase 1 — the sink estate stack's AWS::S3::Bucket (IcebergSink) fails, so the stack rolls back

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — the kds-iceberg-sink-estate stack ends ROLLBACK_COMPLETE, so the whole six-phase lifecycle (stream → Firehose delivery → Iceberg table → Athena read → cleanup) never starts. The template declares `KdsStream` (AWS::Kinesis::Stream), `IcebergSink` (AWS::S3::Bucket with BucketName, AES256 encryption and a public-access block), `IcebergSinkPolicy` (AWS::S3::BucketPolicy) and `FirehoseRole` (AWS::IAM::Role) — the bucket is the resource the policy and the role's grants are built from. Failing check: firehose__glue__kinesis__s3.e2e-kds-firehose-iceberg-athena-lifecycle.

AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that region; it succeeds, the resource reaches CREATE_COMPLETE, and the stack publishes its S3BucketName output. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the Authorization header's credential-scope region is not the region the addressed endpoint serves. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`, both regions taken from the request and the endpoint.

Emulator: the stack reaches ROLLBACK_COMPLETE in phase 1. This check does not print the failing resource's reason, but the identical AWS::S3::Bucket refusal is printed verbatim by sibling groups in the same replay (athena__glue__s3.deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative, glue__sqs.deploy-glue-crawler-with-sqs-event-queue-positive): HTTP 400 AuthorizationHeaderMalformed, "the region 'us-west-2' is wrong; expecting 'us-east-1'", wrapped by the resource handler, with the rollback's DeleteBucket refused the same way. Hypothesis: `IcebergSink` is the failing resource for that same signing mismatch — it is the only AWS::S3::Bucket in the template, and direct S3 calls from the check's own session succeed in this run, so only the CloudFormation-internal S3 call is refused.

Why: a client cannot stand up a Firehose-to-Iceberg sink through CloudFormation at all; the entire streaming path (delivery-stream writes landing as Iceberg data files, the Glue table tracking them, Athena reading them back, and the cleanup contract) is unreachable, and the stack event blames a mis-signed request instead of any template property.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves — the provider must address and sign S3 in the stack's own region, and the S3 authorization path must accept that region instead of a hard-coded us-east-1.

Traces: firehose__glue__kinesis__s3.e2e-kds-firehose-iceberg-athena-lifecycle.

## Evidence
Expected (AWS): the sink estate stack reaches CREATE_COMPLETE with outputs KinesisStreamName/KinesisStreamArn/S3BucketName/FirehoseRoleName/FirehoseRoleArn, and the lifecycle proceeds to its remaining five phases.

Actual (emulator):
  AssertionError: [phase 1/6 deploy] stack sim2real-kds-lc-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE — read its stack events for the resource that failed

The AWS::S3::Bucket reason, printed verbatim by sibling checks replayed against the same emulator in this run:
  'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)'
Fixed text: "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; the region tokens, ids and the stack/bucket names are per-run values.

Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]; AuthorizationHeaderMalformed is not among them.

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with deployments/kds-iceberg-sink-estate/template.json (AWS::Kinesis::Stream + AWS::S3::Bucket IcebergSink + AWS::S3::BucketPolicy + AWS::IAM::Role), Parameters StreamName/BucketName/RoleName.
3. Poll DescribeStacks to terminal: ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. DescribeStackEvents and read the IcebergSink CREATE_FAILED ResourceStatusReason: an S3 400 AuthorizationHeaderMalformed naming a region mismatch, with the rollback's DeleteBucket refused identically.
5. Call S3 CreateBucket directly with the same session/region: it succeeds.
6. Replay firehose__glue__kinesis__s3.e2e-kds-firehose-iceberg-athena-lifecycle.
