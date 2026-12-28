Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml__cloudformation.deploy-cfn-cleanroomsml-training-dataset-round-trip-and-delete cleanroomsml__cloudformation.deploy-cfn-cleanroomsml-training-dataset-empty-s3-location-rejected
Issue-Key: cleanroomsml__cloudformation.deploy-cfn-cleanroomsml-training-dataset-round-trip-and-delete|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cleanroomsml__cloudformation.deploy-cfn-cleanroomsml-training-dataset-empty-s3-location-rejected|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cleanroomsml__cloudformation__s3: both training-dataset stacks roll back because their AWS::S3::Bucket is refused by the emulator's own S3 (AuthorizationHeaderMalformed, 'expecting us-east-1')

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: the AWS::S3::Bucket that backs the Clean Rooms ML training dataset ends CREATE_FAILED, so the stack rolls back and no TrainingDataset is created or refused on its own merits.
AWS: CreateBucket against a Regional endpoint places the bucket in that Region and every later request signed with that Region's credential scope is authorized, so the Bucket resource reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE; the negative arm then exercises the empty-S3-location refusal from CleanRoomsML itself. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: resource rows are [Bucket CREATE_FAILED, GlueDatabase CREATE_COMPLETE, Bucket DELETE_COMPLETE, GlueDatabase DELETE_COMPLETE, <stack> ROLLBACK_COMPLETE] for both the round-trip and the empty-location negative, so the AWS::CleanRoomsML::TrainingDataset behaviour is never reached.
Why: a client cannot deploy a Clean Rooms ML training dataset over S3 outside us-east-1, and the negative check can no longer attribute its failure to the empty S3Location it is probing.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler.
Traces: cleanroomsml__cloudformation.deploy-cfn-cleanroomsml-training-dataset-round-trip-and-delete, cleanroomsml__cloudformation.deploy-cfn-cleanroomsml-training-dataset-empty-s3-location-rejected

## Evidence
deploy-cfn-cleanroomsml-training-dataset-round-trip-and-delete:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket','CREATE_FAILED'),('GlueDatabase','CREATE_COMPLETE'),('Bucket','DELETE_COMPLETE'),('GlueDatabase','DELETE_COMPLETE'),('sim2real-crmlds-<id>','ROLLBACK_COMPLETE')]

deploy-cfn-cleanroomsml-training-dataset-empty-s3-location-rejected:
  expected: the control stack CREATE_COMPLETE, then the empty-S3Location arm refused by CleanRoomsML
  actual:   AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket','CREATE_FAILED'),('GlueDatabase','CREATE_COMPLETE'),...,('sim2real-crmldsr-<id>','ROLLBACK_COMPLETE')]

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack on a template holding a plain AWS::S3::Bucket, an AWS::Glue::Database and an AWS::CleanRoomsML::TrainingDataset.
3. Wait: the stack ends ROLLBACK_COMPLETE with the Bucket row CREATE_FAILED and the S3 400 'authorization header is malformed ... expecting us-east-1' message.
