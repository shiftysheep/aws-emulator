Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation__lambda.cfn-nested-stack-lambda-provider-reuse-positive
Issue-Key: apigateway__cloudformation__lambda.cfn-nested-stack-lambda-provider-reuse-positive|_deploy_cfn#8|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# apigateway__cloudformation__lambda: the nested-stack Lambda-provider-reuse stack ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: a parent stack whose nested stacks share one Lambda custom-resource provider never creates.
AWS: CreateStack on a valid template returns a StackId and the stack settles CREATE_COMPLETE; nested AWS::CloudFormation::Stack children are created in dependency order and the shared provider function is reused by each child.
Emulator: the stack settles ROLLBACK_COMPLETE, so neither the provider reuse nor anything downstream is observable. Hypothesis: the S3-backed asset/template fetch the nested children need is refused by the same SigV4 Region gate that makes every AWS::S3::Bucket in this suite end CREATE_FAILED ("The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'"); the replay output records only the terminal stack status.
Why: a client deploying nested stacks with a shared custom-resource provider gets a rolled-back stack with no usable resources where AWS gives a working estate.
Fix: the CreateStack nested-stack provisioning path, and the S3 client CloudFormation uses for child TemplateURL fetches.
Traces: apigateway__cloudformation__lambda.cfn-nested-stack-lambda-provider-reuse-positive

## Evidence
cfn-nested-stack-lambda-provider-reuse-positive:
  expected: Stack sim2real-xsvc-stk-<id> reaches CREATE_COMPLETE
  actual:   AssertionError: Stack sim2real-xsvc-stk-e0a5d0968b62 ended in ROLLBACK_COMPLETE

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack with a parent template holding two AWS::CloudFormation::Stack children that both reference one AWS::Lambda::Function custom-resource provider via a parent output.
3. Wait for the terminal status: it is ROLLBACK_COMPLETE, not CREATE_COMPLETE.
4. DescribeStackEvents on the parent and child to see which resource failed.
