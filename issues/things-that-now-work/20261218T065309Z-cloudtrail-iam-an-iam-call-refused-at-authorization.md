Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__iam.obs-iam-1-denied-create-user-is-audited-as-access-denied-naming-the-session
Issue-Key: cloudtrail__iam.obs-iam-1-denied-create-user-is-audited-as-access-denied-naming-the-session|run#63|AssertionError|assert denied_env["Resources"] == [], (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6

# cloudtrail__iam: an IAM call refused at authorization is audited with a Resources list naming the resource it never touched

> _Note: this issue was identified against the code base at commit `c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUser

## Description
Cause 1 of 1 — the audit envelope of an access-denied IAM call still names the request's resource.
AWS: Smithy: LookupEvents -> Event$Resources (ResourceList of Resource), "A list of resources referenced by the event returned". For a call stopped at authorization this is recorded behavior only: an iam:CreateUser refused for want of permission is indexed in us-east-1 with errorCode 'AccessDenied', the SDK's message verbatim (naming iam:CreateUser and the assumed-role session ARN), requestParameters null, responseElements null — and the LookupEvents envelope's Resources is EMPTY, because the refused call reached no operation and referenced no resource. The emulator already gets the code, the message, the null parameters/response, awsRegion, readOnly, requestID and userIdentity right; only the resource list diverges.
Emulator: the same refused CreateUser is listed with Resources [{'ResourceType': 'AWS::IAM::User', 'ResourceName': '<the UserName the request asked for>'}] — the audit leg derives the record's resources from the request's identifier members whatever the outcome, so it names a user that was never created, under the same record whose requestParameters it correctly reports as null.
Why: a client reading event history to answer "which resources did this principal act on" sees an AWS::IAM::User that does not exist and was never touched; a ResourceName/ResourceType lookup for that user name returns the denial as if it were an action on the user, and compliance tooling that diffs resources referenced by successful versus denied calls gets a false positive. It is also self-inconsistent: the record claims no request parameters but names a resource only those parameters could supply.
Fix: the IAM service's management-event audit leg — services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/service/management_events.rs — must contribute no audited resources for a call that stopped at authorization, under the same condition that already nulls requestParameters/responseElements (the stopped_at_authorization gate), rather than deriving them from the request's identifier members unconditionally.
Traces: cloudtrail__iam.obs-iam-1-denied-create-user-is-audited-as-access-denied-naming-the-session.

## Evidence
Assertion: `assert denied_env["Resources"] == []` -> AssertionError: the envelope for the refused call reports Resources [{'ResourceType': 'AWS::IAM::User', 'ResourceName': 'sim2real-behav-obsiam1du-<suffix>'}]; a refused call touched nothing. Expected: Resources == [] on the LookupEvents envelope for the AccessDenied CreateUser record (every earlier assertion in the same check — errorCode AccessDenied, byte-identical errorMessage naming iam:CreateUser and the session ARN, requestParameters null, responseElements null, awsRegion us-east-1, readOnly false, requestID match, userIdentity.type AssumedRole — passed).

## Steps to Reproduce
Assume a role whose inline policy allows iam:GetRole but not iam:CreateUser; with that session call iam:CreateUser(UserName=<name>) and capture the AccessDenied error's request id. Poll cloudtrail:LookupEvents in us-east-1 for the CreateUser event with that requestID and inspect the Event envelope's Resources — on AWS it is empty; the emulator lists {'AWS::IAM::User', <UserName>}.
