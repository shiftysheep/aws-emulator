Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys
Issue-Key: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys|_run_cli#13|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.rds#AmazonRDSv19 com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# REOPENS 20261213T055745Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-athena-codebuild-dynamodb-ec2-ecs-kinesis-rds-route53--r4.md: a Custom::CDKBucketDeployment custom resource still never responds, so the two-region CDK storage estate cannot deploy

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
REOPENS 20261213T055745Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-athena-codebuild-dynamodb-ec2-ecs-kinesis-rds-route53--r4.md: its fix left the call refused. That issue was resolved for this same check and the same resource, and the deploy still fails on the identical custom-resource cause, so this is not a new defect. THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: a CloudFormation custom resource backed by a Lambda provider (the CDK BucketDeployment construct's Custom::CDKBucketDeployment) never delivers a response to its pre-signed CloudFormation callback, so the resource stalls and the stack is failed and rolled back.
Failing check ids: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys.
AWS: recorded behavior only (the custom-resource protocol is not in a Smithy model): CloudFormation invokes the custom resource's service token asynchronously with the Create event including a ResponseURL, the provider PUTs a SUCCESS document to that URL, and CloudFormation settles the resource. `cdk deploy --all` of an app containing an s3deploy.BucketDeployment therefore exits 0 with every stack CREATE_COMPLETE.
Emulator: the DevBucket stack fails with, for the resource `<stack>/S3DeployFile/CustomResource/Default (Custom::CDKBucketDeployment ...)`, the reason "CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [<request id>]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version." The stack rolls back and `cdk deploy --all` exits 1 with "DeploymentError: Resource updates failed". The stack-name suffix and request id in the output are per-run values; the requirement is that a custom resource whose provider is invoked settles on the provider's response.
Why: every CloudFormation/CDK application that uses a custom resource — BucketDeployment, AwsCustomResource, custom_resources.Provider, any cfn-response handler — cannot be deployed, and nothing behind the deploy (the estate serving traffic, the destroy phase) can be exercised.
Fix: the CloudFormation custom-resource provider path — the asynchronous invoke of the service-token Lambda, the ResponseURL endpoint that must accept the provider's PUT, and the resource's completion from that response (plus the Lambda runtime the bundled CDK provider handler runs on).
Traces: the check id above.

## Evidence
Behavioral suite replay, service athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm: 0/1 (0%), 1 failed. AssertionError: "`cdk deploy --all` exited 1, expected 0". Output tail: `❌  sim2real-ds-<id>-DevBucket failed to deploy` / `‣ DeploymentError: Resource updates failed:` / `sim2real-ds-<id>-DevBucket/S3DeployFile/CustomResource/Default  (Custom::CDKBucketDeployment S3DeployFileCustomResource332DDD49)` / `CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [<request id>] ...`. The rest of the output is CDK construct annotations (ECS circuitBreaker / minHealthyPercent warnings), not failures.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Synthesize and deploy the two-region CDK storage app (it contains an s3deploy.BucketDeployment): `cdk deploy --all`.
3. Observe the DevBucket stack fail on its Custom::CDKBucketDeployment resource with "CloudFormation did not receive a response from your Custom Resource", the stack roll back, and the command exit 1.
4. Expected: the provider Lambda is invoked, PUTs its SUCCESS document to the ResponseURL, the resource reaches CREATE_COMPLETE and the deploy exits 0.
5. Or replay the check id in trace_ids.
