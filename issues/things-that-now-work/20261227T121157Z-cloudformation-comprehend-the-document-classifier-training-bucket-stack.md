Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__comprehend.deploy-document-classifier-trains-reads-back-and-goes-with-stack
Issue-Key: cloudformation__comprehend.deploy-document-classifier-trains-reads-back-and-goes-with-stack|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__comprehend: the document-classifier training-bucket stack rolls back — its AWS::S3::Bucket is refused by the emulator's own S3 ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: the AWS::S3::Bucket that holds the training corpus ends CREATE_FAILED, so the base stack rolls back and the Comprehend document classifier is never trained or read back.
AWS: CreateBucket against a Regional endpoint places the bucket in that Region and later us-west-2-scoped requests are authorized, so TrainingBucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE, after which the AWS::Comprehend::DocumentClassifier trains, reads back and goes with the stack. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: resource rows are [TrainingBucket CREATE_FAILED, TrainingBucket DELETE_COMPLETE, <stack> ROLLBACK_COMPLETE].
Why: no Comprehend training estate that stages data in S3 can be deployed against the emulator outside us-east-1.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler.
Traces: cloudformation__comprehend.deploy-document-classifier-trains-reads-back-and-goes-with-stack

## Evidence
deploy-document-classifier-trains-reads-back-and-goes-with-stack:
  expected: base stack CREATE_COMPLETE with TrainingBucket CREATE_COMPLETE
  actual:   AssertionError: base stack ended 'ROLLBACK_COMPLETE': [('TrainingBucket','CREATE_FAILED'),('TrainingBucket','DELETE_COMPLETE'),('sim2real-cfn-dclf-1c1637c19f30','ROLLBACK_COMPLETE')]

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack on a template holding a plain AWS::S3::Bucket plus the IAM data-access role for Comprehend.
3. Wait: the stack ends ROLLBACK_COMPLETE with the bucket CREATE_FAILED and the S3 400 'authorization header is malformed ... expecting us-east-1' message.
