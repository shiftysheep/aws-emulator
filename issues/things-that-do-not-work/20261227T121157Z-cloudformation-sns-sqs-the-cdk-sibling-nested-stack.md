Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sns__sqs.cdk-sibling-nested-stacks-deliver-topic-to-queue-across-a-producer-only-update
Issue-Key: cloudformation__sns__sqs.cdk-sibling-nested-stacks-deliver-topic-to-queue-across-a-producer-only-update|run#15|AssertionError|assert rc == 0, f"the first `cdk deploy` exited {rc}; output tail {out[-800:]!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__sns__sqs: the CDK sibling-nested-stack topic→queue delivery stack never reaches CREATE_COMPLETE — the root stack rolls back

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: the root stack of a CDK app with sibling nested stacks ends ROLLBACK_COMPLETE, and CloudFormation records no failure reason for it.
AWS: `cdk deploy` of an app whose root stack holds two sibling AWS::CloudFormation::Stack children (a producer topic and a consumer queue wired by a cross-stack reference) reaches CREATE_COMPLETE, and a producer-only update leaves the delivery path intact.
Emulator: the root stack reaches ROLLBACK_COMPLETE with a `None` failure reason, so the cross-stack delivery under a producer-only update is never exercised. Hypothesis: the nested children's TemplateURL fetch hits the same SigV4 Region gate that refuses every other S3 call in this suite ("S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'"); the replay records only the terminal status.
Why: a client cannot deploy CDK sibling nested stacks against the emulator, and cannot diagnose the rollback because no reason is recorded.
Fix: the AWS::CloudFormation::Stack child handler (including its S3 TemplateURL fetch) and CloudFormation's event recording, so a rolled-back root stack always carries a reason.
Traces: cloudformation__sns__sqs.cdk-sibling-nested-stacks-deliver-topic-to-queue-across-a-producer-only-update

## Evidence
cdk-sibling-nested-stacks-deliver-topic-to-queue-across-a-producer-only-update:
  expected: the root stack reaches CREATE_COMPLETE
  actual:   AssertionError: the root must reach CREATE_COMPLETE, got 'ROLLBACK_COMPLETE': None

## Steps to Reproduce
1. Point the CDK at the emulator with region us-west-2.
2. `cdk deploy` an app whose root stack contains two NestedStack siblings: one declaring an AWS::SNS::Topic, one an AWS::SQS::Queue plus subscription and queue policy, wired by a cross-stack reference.
3. The root stack ends ROLLBACK_COMPLETE and DescribeStacks reports no StackStatusReason.
