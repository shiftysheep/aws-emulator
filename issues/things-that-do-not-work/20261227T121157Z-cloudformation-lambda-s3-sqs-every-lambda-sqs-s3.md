Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda__s3__sqs.cfn-deploy-lambda-sqs-stack-positive cloudformation__lambda__s3__sqs.cfn-deploy-lambda-sqs-stack-prefixed-json-objects-and-attributed-messages cloudformation__lambda__s3__sqs.cfn-deploy-s3-notification-sqs-stack-positive cloudformation__lambda__s3__sqs.cfn-deploy-sqs-event-source-mapping-drives-lambda-into-s3 cloudformation__lambda__s3__sqs.cfn-template-from-s3-positive
Issue-Key: cloudformation__lambda__s3__sqs.cfn-deploy-lambda-sqs-stack-positive|_deploy_cfn#1|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: cloudformation__lambda__s3__sqs.cfn-deploy-lambda-sqs-stack-prefixed-json-objects-and-attributed-messages|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: cloudformation__lambda__s3__sqs.cfn-deploy-s3-notification-sqs-stack-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: cloudformation__lambda__s3__sqs.cfn-deploy-sqs-event-source-mapping-drives-lambda-into-s3|_deploy_cfn#1|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: cloudformation__lambda__s3__sqs|CreateStack|ValidationError
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__lambda__s3__sqs: every Lambda/SQS/S3 CFN deploy stack ends ROLLBACK_COMPLETE and the S3-template deploy is refused ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 5 failing checks.

Cause 1 of 1: the emulator's S3 refuses every us-west-2-signed request, so the AWS::S3::Bucket in each template ends CREATE_FAILED (stack ROLLBACK_COMPLETE) and CloudFormation's own TemplateURL read is refused outright.
AWS: CreateBucket against a Regional endpoint places the bucket in that Region and every later request signed with that Region's credential scope is authorized; the bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE, after which the S3→SQS notification, the SQS event-source mapping and the Lambda→S3 writes are exercisable. CreateStack with a TemplateURL in that Region returns a StackId. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: four stacks end ROLLBACK_COMPLETE ('Stack <name> ended in ROLLBACK_COMPLETE'), and cfn-template-from-s3-positive is refused at the API with the S3 Region message, so none of the notification/event-source behaviour is ever reached.
Why: a client cannot deploy any Lambda+SQS+S3 pipeline against the emulator outside us-east-1 — neither by TemplateBody (the bucket fails) nor by TemplateURL (the fetch fails).
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler and through CloudFormation's own S3 client for TemplateURL.
Traces: cloudformation__lambda__s3__sqs.cfn-deploy-lambda-sqs-stack-positive, cloudformation__lambda__s3__sqs.cfn-deploy-lambda-sqs-stack-prefixed-json-objects-and-attributed-messages, cloudformation__lambda__s3__sqs.cfn-deploy-s3-notification-sqs-stack-positive, cloudformation__lambda__s3__sqs.cfn-deploy-sqs-event-source-mapping-drives-lambda-into-s3, cloudformation__lambda__s3__sqs.cfn-template-from-s3-positive

## Evidence
cfn-deploy-lambda-sqs-stack-positive (and 3 siblings):
  expected: Stack sim2real-xsvc-stk-<id> reaches CREATE_COMPLETE
  actual:   AssertionError: Stack sim2real-xsvc-stk-7938647eeaff ended in ROLLBACK_COMPLETE

cfn-template-from-s3-positive:
  expected: CreateStack with TemplateURL returns a StackId
  actual:   botocore ClientError (ValidationError) on CreateStack: S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack on a template holding an AWS::S3::Bucket, an AWS::SQS::Queue, an AWS::Lambda::Function and an AWS::Lambda::EventSourceMapping.
3. Wait: the stack ends ROLLBACK_COMPLETE with the Bucket CREATE_FAILED and the S3 400 'authorization header is malformed ... expecting us-east-1' message.
4. Separately PutObject the same template and CreateStack(TemplateURL=...): the call is refused with the same S3 message.
