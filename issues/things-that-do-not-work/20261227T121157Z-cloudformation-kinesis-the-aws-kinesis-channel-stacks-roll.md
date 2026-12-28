Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__kinesis.deploy-cfn-kinesis-channel-provisioned-and-removed cloudformation__kinesis.deploy-cfn-kinesis-channel-name-change-plans-replacement-tag-change-in-place cloudformation__kinesis.deploy-cfn-kinesis-channel-execution-role-change-requires-replacement
Issue-Key: cloudformation__kinesis.deploy-cfn-kinesis-channel-provisioned-and-removed|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__kinesis.deploy-cfn-kinesis-channel-name-change-plans-replacement-tag-change-in-place|run#12|AssertionError|assert status == "CREATE_COMPLETE", f"stack create ended {status!r}"
Issue-Key: cloudformation__kinesis.deploy-cfn-kinesis-channel-execution-role-change-requires-replacement|run#9|AssertionError|assert status == "CREATE_COMPLETE", f"the channel stack ended {status!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__kinesis: the AWS::Kinesis::Channel stacks roll back — the AWS::S3::Bucket beside the channel is refused by the emulator's own S3 ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 3 failing checks.

Cause 1 of 1: the AWS::S3::Bucket declared alongside the Kinesis channel ends CREATE_FAILED, so every channel stack rolls back and neither the provisioning nor the replacement-planning behaviour is graded.
AWS: CreateBucket against a Regional endpoint places the bucket in that Region; later us-west-2-scoped requests are authorized, the bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE, after which the channel is provisioned, a name change plans a replacement, a tag change is applied in place and an execution-role change requires a replacement. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: resource rows are [Bucket CREATE_FAILED, Stream CREATE_COMPLETE, Bucket DELETE_COMPLETE, Stream DELETE_COMPLETE, <stack> ROLLBACK_COMPLETE] and all three channel checks stop at the rollback.
Why: no Kinesis channel estate that stages data in S3 can be deployed against the emulator outside us-east-1.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler.
Traces: cloudformation__kinesis.deploy-cfn-kinesis-channel-provisioned-and-removed, cloudformation__kinesis.deploy-cfn-kinesis-channel-name-change-plans-replacement-tag-change-in-place, cloudformation__kinesis.deploy-cfn-kinesis-channel-execution-role-change-requires-replacement

## Evidence
deploy-cfn-kinesis-channel-provisioned-and-removed:
  expected: CREATE_COMPLETE
  actual:   AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket','CREATE_FAILED'),('Stream','CREATE_COMPLETE'),('Bucket','DELETE_COMPLETE'),('Stream','DELETE_COMPLETE'),('sim2real-kch-stack-c23278fb80cd','ROLLBACK_COMPLETE')]

deploy-cfn-kinesis-channel-name-change-plans-replacement-tag-change-in-place:
  actual: AssertionError: stack create ended 'ROLLBACK_COMPLETE'

deploy-cfn-kinesis-channel-execution-role-change-requires-replacement:
  actual: AssertionError: the channel stack ended 'ROLLBACK_COMPLETE'

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack on a template holding a plain AWS::S3::Bucket, an AWS::Kinesis::Stream and an AWS::Kinesis::Channel.
3. Wait: the stack ends ROLLBACK_COMPLETE with the Bucket CREATE_FAILED and the S3 400 'authorization header is malformed ... expecting us-east-1' message.
