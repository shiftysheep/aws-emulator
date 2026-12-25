Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__iam__sts.create-tags-outside-the-session-policy-rejected
Issue-Key: ec2__iam__sts|CreateTags|UnauthorizedOperation
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# ec2 authorization denials omit AWS's per-request authorization-details pointer

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTags

## Description
Cause 1 of 1 — the UnauthorizedOperation/AccessDenied message for an EC2 call blocked by a session policy stops after the refusal sentence.
AWS: an authorization denial ends with a pointer to that request's authorization details — ". Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>" — where the console Region and the authorization id are per-request values and the SAME id appears in the link and after "authorization id:". The emulator already appends exactly this suffix on IAM denials (e.g. the GetRole refusals recorded in the sts checks), so the text is available; EC2 does not use it.
Emulator: the message ends at the refusal sentence: "You are not authorized to perform this operation. User: <session arn> is not authorized to perform: ec2:CreateTags on resource: <resource arn> because no session policy allows the ec2:CreateTags action."
Why: a client that follows the pointer to diagnose a denial (or asserts the two ids match) has nothing to follow on EC2, and the denial text differs from AWS's for the same refusal class.
Fix: the ec2 authorization-denial serializer — append the authorization-details pointer the IAM denial path already builds.
Traces: ec2__iam__sts.create-tags-outside-the-session-policy-rejected

## Evidence
AssertionError: the refusal does not end with its authorization-details pointer: 'You are not authorized to perform this operation. User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: ec2:CreateTags on resource: arn:aws:ec2:<region>:<account>:security-group/<sg-id> because no session policy allows the ec2:CreateTags action.' For contrast, the same emulator's IAM denial in sts.token-issue-time-deny... reads '... with an explicit deny in an identity-based policy. Go to https://us-east-1.console.aws.amazon.com/iam/home?region=us-east-1#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>'.

## Steps to Reproduce
1. AssumeRole with a session Policy that does not allow ec2:CreateTags. 2. Call ec2 CreateTags on a security group as that session. 3. Read the error message — it ends at "... because no session policy allows the ec2:CreateTags action." with no ". Go to https://... authorization id: <id>" suffix.
