Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sts.account-principal-trust-without-an-identity-grant-assume-role-denied iam__sts.trust-naming-a-deleted-user-does-not-admit-its-recreated-namesake-denied iam__sts.trust-policy-naming-a-user-admits-that-user-without-an-identity-grant
Issue-Key: iam__sts.account-principal-trust-without-an-identity-grant-assume-role-denied|_refused#14|AssertionError|raise AssertionError(f"expected a refusal; the call answered with keys {sorted(got)!r}")
Issue-Key: iam__sts.trust-naming-a-deleted-user-does-not-admit-its-recreated-namesake-denied|_error_of#23|AssertionError|raise AssertionError(f"the call should have been refused; it answered with keys {sorted(reply)!r}")
Issue-Key: iam__sts.trust-policy-naming-a-user-admits-that-user-without-an-identity-grant|run#29|AssertionError|assert (code, message) == ("AccessDenied", _denial_text(message, other["Arn"], role["Arn"])), (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# sts AssumeRole: trust-policy principal evaluation admits callers AWS refuses, and the denial message omits its authorization-details trailer

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
3 causes.

Cause 1 of 3: a trust policy naming the ACCOUNT root admits a user that holds no identity-based sts:AssumeRole grant.
AWS: when a role's trust policy names arn:<partition>:iam::<account>:root, the trust only delegates the decision to the account — the calling user must ALSO be allowed sts:AssumeRole on that role by its own identity policy. A user with no policy at all is refused HTTP 403 AccessDenied; a twin user granted sts:AssumeRole on the role assumes it. Reference: https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_evaluation-logic-cross-account.html.
Emulator: the policy-less user's AssumeRole succeeds, answering a full response (AssumedRoleUser, Credentials, PackedPolicySize, SessionTokenSize, SessionTokenUtilization).
Why: every user in the account can assume every role whose trust names the account root — the most common trust form — so a client cannot model or test delegation at all, and a least-privilege review passes a policy AWS would refuse.
Fix: the AssumeRole handler's trust evaluation in the STS service — require an identity-based grant when the trust names the account principal rather than the caller.
Traces: iam__sts.account-principal-trust-without-an-identity-grant-assume-role-denied

Cause 2 of 3: trust principals are matched by name, so a deleted user's recreated namesake is admitted.
AWS: a principal written into a trust policy is stored as the principal's unique id; deleting the user and creating a new one with the same name leaves the trust naming a principal that no longer exists, and the namesake's AssumeRole is refused with AccessDenied.
Emulator: the recreated namesake's AssumeRole succeeds, answering the same full credential response.
Why: the identity of a trusted principal is not stable — recreating a name silently re-grants a trust that was supposed to die with the original user, which is a privilege-escalation path a client cannot detect.
Fix: the trust-policy principal resolution in the IAM/STS state (store and compare the principal's unique id, not its ARN string).
Traces: iam__sts.trust-naming-a-deleted-user-does-not-admit-its-recreated-namesake-denied

Cause 3 of 3: the AssumeRole AccessDenied message omits AWS's authorization-details trailer.
AWS: when a user that the trust policy does not name calls AssumeRole, the HTTP 403 AccessDenied message is "User: <user-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>. Go to <console authorization-details URL> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>". The fixed text is "User: ", " is not authorized to perform: sts:AssumeRole on resource: ", ". Go to ", " for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: "; the caller ARN and role ARN come from the request, and the console link and authorization id are per-request values (their content is not asserted, only their presence).
Emulator: the message stops after the role ARN — "User: arn:<partition>:iam::<account>:user/<user> is not authorized to perform: sts:AssumeRole on resource: arn:<partition>:iam::<account>:role/<role>" — with no terminating period, no console link and no authorization id.
Why: clients and operators that parse or surface this message lose the pointer AWS gives for diagnosing a denial; the message is a requirement and this one diverges in its fixed text. (The converse defect — the trailer being appended where AWS has none — is already filed for ec2 as 20261225T073115Z-ec2-iam-sts-ec2-the-unauthorizedoperation-authorization-details-trailer-is-appended.md; this is the STS AssumeRole message, which AWS DOES carry the trailer on.)
Fix: the AssumeRole handler's AccessDenied serialization in the STS service.
Traces: iam__sts.trust-policy-naming-a-user-admits-that-user-without-an-identity-grant

## Evidence
Account-root trust, policy-less user — expected ('AccessDenied', ...); got a success: "the call answered with keys ['AssumedRoleUser', 'Credentials', 'PackedPolicySize', 'ResponseMetadata', 'SessionTokenSize', 'SessionTokenUtilization']".
Recreated namesake of a deleted, trusted user — expected a refusal; got the same success key set.
Unnamed user's AssumeRole message — expected "User: <user-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>. Go to <link> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>"; got 'User: arn:aws:iam::000000000000:user/<user> is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/<role>' (no trailer).

## Steps to Reproduce
Cause 1: create a role whose trust names arn:<partition>:iam::<account>:root; create two users with access keys, grant only one sts:AssumeRole on the role; AssumeRole as the policy-less user -> expect AccessDenied, observe credentials.
Cause 2: create a user, name its ARN in a role's trust policy, delete the user, recreate a user with the same name and a new key; AssumeRole -> expect AccessDenied, observe credentials.
Cause 3: create a role whose trust names ONE user ARN; from a second, policy-less user of the account call AssumeRole; compare the AccessDenied message with the AWS form above.
