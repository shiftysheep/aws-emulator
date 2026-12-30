Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__iam.register-task-definition-with-tags-without-tag-resource-rejected
Issue-Key: ecs__iam.register-task-definition-with-tags-without-tag-resource-rejected|run#26|AssertionError|assert first.get("registeredBy") == caller, (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# ECS RegisterTaskDefinition records a fixed emulator principal in registeredBy

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
Cause 1 of 1: the task definition's registeredBy names the emulator's default IAM user rather than the principal that made the call, so the field is wrong for every caller other than that user.

AWS: recorded behavior only for the value. RegisterTaskDefinition stores, and DescribeTaskDefinition/RegisterTaskDefinition return, registeredBy = the ARN of the calling principal — for an assumed-role session that is arn:aws:sts::<account>:assumed-role/<role-name>/<session-name>, i.e. exactly what GetCallerIdentity reports for the same credentials. The ARN is taken from the request's signing identity; it is not a constant.

Emulator: registeredBy reads 'arn:aws:iam::<account>:user/emulator' on a registration made by an assumed-role session, both in the RegisterTaskDefinition response and in DescribeTaskDefinition.

Why: audit and ownership logic that attributes a revision to the identity that registered it attributes every revision to one principal; a client filtering revisions by registerer sees nothing.

Fix: the RegisterTaskDefinition handler/state — populate registeredBy from the request's caller identity.

Traces: ecs__iam.register-task-definition-with-tags-without-tag-resource-rejected.

## Evidence
"the untagged registration names registeredBy 'arn:aws:iam::000000000000:user/emulator'" — expected the calling session's ARN (arn:aws:sts::<account>:assumed-role/<role>/<session>).

## Steps to Reproduce
1. Assume a role that may RegisterTaskDefinition.
2. RegisterTaskDefinition with those credentials.
3. Read registeredBy in the response and via DescribeTaskDefinition(include=['TAGS']) — it names the emulator user, not the session.
