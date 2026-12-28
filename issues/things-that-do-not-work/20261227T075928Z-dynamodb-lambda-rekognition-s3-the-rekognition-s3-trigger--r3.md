Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda__rekognition__s3.e2e-diagnose-rekognition-reupload-stale-lifecycle
Issue-Key: dynamodb__lambda__rekognition__s3.e2e-diagnose-rekognition-reupload-stale-lifecycle|phase#6|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService com.amazonaws.rekognition#RekognitionService com.amazonaws.s3#AmazonS3
Issue-Commit: 34f60cf1ef2ef75a146c47269c877363eeea9401

# dynamodb__lambda__rekognition__s3: the Rekognition S3-trigger stack (bucket + notification + Lambda + permission + table) rolls back at create, so the whole reupload-stale lifecycle is ungraded

> _Note: this issue was identified against the code base at commit `34f60cf1ef2ef75a146c47269c877363eeea9401`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack over the reference Rekognition/S3-trigger template settles in ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so no phase of the six-phase lifecycle after `deploy` is ever exercised.

AWS: recorded behavior only for the resource semantics (CloudFormation resource provisioning is not described by a Smithy model; only the control-plane shapes are — CreateStack/DescribeStacks/DescribeStackEvents). AWS CloudFormation creates the template's five resources and reaches CREATE_COMPLETE: an AWS::DynamoDB::Table with a single HASH key `image_name` (S) and ProvisionedThroughput 5 RCU / 5 WCU; an AWS::IAM::Role whose AssumeRolePolicyDocument trusts lambda.amazonaws.com and that carries one inline policy; an AWS::Lambda::Function (Runtime nodejs20.x, Handler index.handler, Timeout 60, Code.ZipFile given as inline source through a template Parameter, Role from Fn::GetAtt, two Environment variables); an AWS::Lambda::Permission granting lambda:InvokeFunction to the s3.amazonaws.com principal with SourceAccount = AWS::AccountId and SourceArn built with Fn::Sub from AWS::Partition and the bucket name; and an AWS::S3::Bucket that DependsOn that permission and declares PublicAccessBlockConfiguration plus a NotificationConfiguration with three suffix-filtered LambdaConfigurations (.jpg, .jpeg, .png) pointing at the function's Fn::GetAtt Arn. On success DescribeStacks reports the stack's Outputs (BucketName, BucketArn, TableName, FunctionName, FunctionArn) resolved from Ref / Fn::GetAtt. The create is a documented reference architecture: it is ordinary, AWS-conformant use of these five resource types with no account-specific or live-only input, and the stack never rolls back on AWS.

Emulator: polling DescribeStacks until a terminal status, the stack settles in 'ROLLBACK_COMPLETE' — i.e. at least one resource reached CREATE_FAILED and CloudFormation unwound the whole stack. The check asserts the terminal status is CREATE_COMPLETE and fails in phase 1/6 with `[phase 1/6 deploy] stack <name> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE`. Which resource failed is in the stack's own events (DescribeStackEvents for the stack, the row whose ResourceStatus is CREATE_FAILED and its ResourceStatusReason) — the likely candidates are the AWS::S3::Bucket (PublicAccessBlockConfiguration and/or the three suffix-filtered LambdaConfigurations whose destination must pass the emulator's notification-destination validation), the AWS::Lambda::Permission with a bucket SourceArn built by Fn::Sub over AWS::Partition, or the AWS::Lambda::Function whose Code.ZipFile is inline source supplied through a Parameter.

Why: a client that deploys this reference architecture gets no estate at all. Every downstream behavior the lifecycle depends on — the three installed suffix-filtered notification configurations, the ObjectCreated -> Lambda delivery, the handler's conditional PutItem and its swallowed ConditionalCheckFailedException in CloudWatch Logs, the DynamoDB row staleness across a re-upload, and the clean DeleteStack at the end — is unreachable, and the stack rollback is reported in place of a usable deployment. The five phases after `deploy` (pre_invoke, solve, post_invoke, cleanup, destroy) are never graded, so this one failure masks the fidelity of every operation they would exercise.

Fix: whichever CloudFormation resource provider the stack's CREATE_FAILED event names — the AWS::S3::Bucket provider (its PublicAccessBlockConfiguration and NotificationConfiguration/LambdaConfigurations handling, including the Lambda-destination validation it runs), the AWS::Lambda::Permission provider (SourceArn/SourceAccount acceptance for an s3.amazonaws.com principal), or the AWS::Lambda::Function provider (inline Code.ZipFile and Fn::GetAtt role resolution) — plus the CloudFormation stack engine's create path that currently unwinds the stack. Read DescribeStackEvents for the stack to pick the exact provider before patching.

Note: this is NOT covered by the open issue 20261106T062901Z-dynamodb-lambda-s3-cloudformation-deployed-s3-notification-lambda-dynamodb-stack-never.md, which is about such a stack never converging (hanging past the budget); here the stack does reach a terminal status and that status is a rollback. The replay report marks this check neither ALREADY FILED nor OWNED.

## Evidence
Expected: create_stack(TemplateBody=deployments/rekognition-s3-trigger/template.json, Capabilities=['CAPABILITY_IAM'], Parameters=[BucketName, TableName, FunctionName, HandlerSource]) reaches stack status CREATE_COMPLETE, and DescribeStacks reports Outputs BucketName/TableName/FunctionName resolved; GetBucketNotificationConfiguration on the created bucket then lists three LambdaFunctionConfigurations with suffix rules ['.jpeg', '.jpg', '.png'].

Actual: the stack reaches terminal status 'ROLLBACK_COMPLETE'. Replay output:
  AssertionError: [phase 1/6 deploy] stack sim2real-scn-rekstack-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE — read its stack events for the resource that failed
(the stack name is a per-run generated value and is not part of the requirement; the requirement is the terminal status CREATE_COMPLETE for this template). Phases pre_invoke, solve, post_invoke, cleanup and destroy were never run.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite check dynamodb__lambda__rekognition__s3.e2e-diagnose-rekognition-reupload-stale-lifecycle.
2. Or directly: cloudformation CreateStack with the check's deployments/rekognition-s3-trigger/template.json, Capabilities=['CAPABILITY_IAM'] and the four parameters (BucketName, TableName, FunctionName, HandlerSource = the Node.js handler source).
3. Poll DescribeStacks(StackName=<stack>) until StackStatus is terminal — it settles ROLLBACK_COMPLETE rather than CREATE_COMPLETE.
4. Call DescribeStackEvents(StackName=<stack>) and read the row with ResourceStatus CREATE_FAILED plus its ResourceStatusReason to identify the resource provider that refused (expected: none; all five resources create).
