Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ssm.cfn-nested-three-level-grandchild-update-failure-rolls-back-every-level
Issue-Key: cloudformation__ssm.cfn-nested-three-level-grandchild-update-failure-rolls-back-every-level|run#14|AssertionError|assert root["StackStatus"] == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ssm#AmazonSSM
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__ssm: the three-level nested stack never reaches CREATE_COMPLETE — the root rolls back with no failure reason

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: a three-level nested stack (root → child → grandchild) ends ROLLBACK_COMPLETE at create, so the grandchild-update-failure cascade it is meant to exercise is never reached.
AWS: CreateStack on a valid three-level nested template reaches CREATE_COMPLETE; a later grandchild update failure then rolls back every level and each level's events carry their reason.
Emulator: the root reaches ROLLBACK_COMPLETE with a `None` failure reason. Hypothesis: the nested children's TemplateURL fetch hits the same SigV4 Region gate that refuses every other S3 call in this suite ("S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'"); the replay records only the terminal status and the empty reason.
Why: a client cannot deploy nested stacks more than one level deep, and gets no reason to act on when the root rolls back.
Fix: the AWS::CloudFormation::Stack child handler (including its S3 TemplateURL fetch) and CloudFormation's event recording, so a rolled-back stack always carries its reason.
Traces: cloudformation__ssm.cfn-nested-three-level-grandchild-update-failure-rolls-back-every-level

## Evidence
cfn-nested-three-level-grandchild-update-failure-rolls-back-every-level:
  expected: the root stack reaches CREATE_COMPLETE before the update is attempted
  actual:   AssertionError: the root must reach CREATE_COMPLETE, got 'ROLLBACK_COMPLETE': None

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. PutObject the child and grandchild templates (the grandchild declaring an AWS::SSM::Parameter) into a bucket, then CreateStack on a root template whose only resource is an AWS::CloudFormation::Stack pointing at the child.
3. Wait: the root ends ROLLBACK_COMPLETE and DescribeStacks reports no StackStatusReason.
