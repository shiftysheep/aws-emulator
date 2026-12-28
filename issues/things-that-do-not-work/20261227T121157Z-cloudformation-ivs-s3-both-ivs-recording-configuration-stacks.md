Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ivs__s3.deploy-ivs-recording-configuration-s3-destination-round-trip-and-delete cloudformation__ivs__s3.deploy-ivs-recording-configuration-nonexistent-bucket-rejected-and-rolled-back
Issue-Key: cloudformation__ivs__s3.deploy-ivs-recording-configuration-s3-destination-round-trip-and-delete|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__ivs__s3.deploy-ivs-recording-configuration-nonexistent-bucket-rejected-and-rolled-back|failed_reason#13|AssertionError|assert len(rows) == 1, f"expected one {status} row for {logical_id}, got {rows!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ivs#AmazonInteractiveVideoService com.amazonaws.s3#AmazonS3
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__ivs__s3: both IVS recording-configuration stacks roll back because their AWS::S3::Bucket is refused by the emulator's own S3 ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: the AWS::S3::Bucket that is the IVS recording destination ends CREATE_FAILED, so the stack rolls back and the AWS::IVS::RecordingConfiguration is never created or refused on its own merits.
AWS: CreateBucket against a Regional endpoint places the bucket in that Region; later us-west-2-scoped requests are authorized, the bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE, after which the recording configuration round-trips and a configuration naming a nonexistent bucket produces its own CREATE_FAILED row. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: the positive stack ends ROLLBACK_COMPLETE with [Bucket CREATE_FAILED, Bucket DELETE_COMPLETE, <stack> ROLLBACK_COMPLETE], and the nonexistent-bucket negative sees no CREATE_FAILED row for the RecCfg resource at all because the bucket failed first.
Why: no IVS channel can record to S3 against the emulator outside us-east-1, and the negative check can no longer attribute its failure to the missing bucket it probes.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler.
Traces: cloudformation__ivs__s3.deploy-ivs-recording-configuration-s3-destination-round-trip-and-delete, cloudformation__ivs__s3.deploy-ivs-recording-configuration-nonexistent-bucket-rejected-and-rolled-back

## Evidence
deploy-ivs-recording-configuration-s3-destination-round-trip-and-delete:
  expected: CREATE_COMPLETE
  actual:   AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket','CREATE_FAILED'),('Bucket','DELETE_COMPLETE'),('sim2real-behav-ivsrec-b5f7468e10d1','ROLLBACK_COMPLETE')]

deploy-ivs-recording-configuration-nonexistent-bucket-rejected-and-rolled-back:
  expected: one CREATE_FAILED row for RecCfg
  actual:   AssertionError: expected one CREATE_FAILED row for RecCfg, got []

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack on a template with a plain AWS::S3::Bucket plus an AWS::IVS::RecordingConfiguration whose DestinationConfiguration.S3.BucketName refs it.
3. Wait: the stack ends ROLLBACK_COMPLETE with the Bucket CREATE_FAILED and the S3 400 'authorization header is malformed ... expecting us-east-1' message.
