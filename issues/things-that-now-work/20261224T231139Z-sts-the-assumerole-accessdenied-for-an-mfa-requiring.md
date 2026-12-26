Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.assume-role-trust-policy-mfa-condition-refuses-non-mfa-assume sts.mfa-conditioned-role-assumable-only-with-a-real-virtual-mfa-device-token
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts.assume-role-trust-policy-mfa-condition-refuses-non-mfa-assume|run#26|AssertionError|assert denied_message == (
Issue-Key: sts.mfa-conditioned-role-assumable-only-with-a-real-virtual-mfa-device-token|run#52|AssertionError|assert no_mfa_message == expected_no_mfa_message, (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 9c04adbafef827457670891bc8a484ee867b7a44

# sts: the AssumeRole AccessDenied for an MFA-requiring trust policy appends the authorization-details console trailer these recordings do not carry

> _Note: this issue was identified against the code base at commit `9c04adbafef827457670891bc8a484ee867b7a44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 1: an sts:AssumeRole refused because the target role's trust policy carries Condition {"Bool": {"aws:MultiFactorAuthPresent": "true"}} and the caller signed with an IAM user's long-term access key (no SerialNumber/TokenCode, so no MFA context) is answered with the correct HTTP 403 / Error.Code AccessDenied, but the Error.Message has a second sentence appended that AWS does not send for this denial class. Failing checks: sts.assume-role-trust-policy-mfa-condition-refuses-non-mfa-assume, sts.mfa-conditioned-role-assumable-only-with-a-real-virtual-mfa-device-token.

AWS: Smithy (services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json, AssumeRole) models only ExpiredTokenException (400), InvalidContextAssertion (400), MalformedPolicyDocument (400), PackedPolicyTooLarge (400) and RegionDisabledException (403); an authorization refusal is the service-common AccessDenied at HTTP 403 and its text is recorded behavior only. For THIS denial class both recordings carry exactly ONE sentence and nothing after it:
  `User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>`
FIXED text (exact): `User: `, ` is not authorized to perform: sts:AssumeRole on resource: `. VARIABLE parts come from the request and the emulator's state: <caller-arn> is the ARN the signing long-term key resolves to (arn:aws:iam::<account>:user/<name>) and <role-arn> is the RoleArn exactly as supplied. There is NO terminating period and NO following sentence. The account id, user name and role name in the quoted replay output below are per-run values filling that template, never requirements.

Emulator: status 403 and code AccessDenied are correct and sentence 1 is byte-for-byte correct, but the message continues with `. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>` — the per-request authorization-details pointer. Both failing checks compare the whole message for equality and differ by exactly that appended sentence.

Why: a client that matches STS refusal text (operators, policy-troubleshooting tooling, tests written against real AWS) receives a longer string than AWS produces for an MFA-condition trust-policy denial, so exact-match handling of the refusal fails even though the decision, status and error code are right.

Fix: STS's authorization-refusal message builder for the AssumeRole handler — the component that composes the service-common AccessDenied body. The trailer must be emitted PER DENIAL CLASS from the recordings, not by a global switch: the MFA-condition trust-policy denial exercised by these two checks records NO trailer, while other recordings in the same family do carry one. Related open issues that do NOT carry these two checks' replay keys, named so the fixer sees the family and does not re-oscillate the switch: 20261222T092259Z-sts-the-assumerole-accessdenied-for-a-long-term.md and 20261219T100134Z-iam-sts-sts-assumerole-from-a-role-session-onto-a.md both ask for the trailer to be ADDED on their own (different) denial recordings; the fixed issues 20261221T203836Z-sts-the-assumerole-accessdenied-served-to-a-long.md, 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md and 20261218T205448Z-sts-authorization-denials-carry-the-wrong-authorization-details.md previously moved this trailer in one direction or the other. Neither set covers these two checks, and the fix must leave the trailer-carrying recordings passing.

Traces: sts.assume-role-trust-policy-mfa-condition-refuses-non-mfa-assume (assertion on denied_message after update_assume_role_policy tightened the trust policy with the MFA Bool condition); sts.mfa-conditioned-role-assumable-only-with-a-real-virtual-mfa-device-token (NEGATIVE half, assertion on no_mfa_message before the virtual MFA device is enrolled).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 384/435 passed (88.3%), 44 mismatched, 7 errored, 0 skipped, bootstrap_signal false. sts answers (178/206 sts checks pass). Both failures are listed under the `### sts` heading and are marked neither ALREADY FILED nor OWNED.

[mismatch] sts.assume-role-trust-policy-mfa-condition-refuses-non-mfa-assume
check_sts_assume_role_trust_policy_mfa_condition_refuses_non_mfa_assume.py:205
  assert denied_message == (f"User: {_identity()['Arn']} is not authorized to perform: sts:AssumeRole on resource: {role_arn}")
AssertionError (the received message): 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/sim2real-behav-sts-role-173984cc3ae0. Go to https://us-east-1.console.aws.amazon.com/iam/home?region=us-east-1#/authorization-details/7z5c2uaecrirxzoy3yjtl1van for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: 7z5c2uaecrirxzoy3yjtl1van'

[mismatch] sts.mfa-conditioned-role-assumable-only-with-a-real-virtual-mfa-device-token
check_sts_mfa_conditioned_role_assumable_only_with_a_real_virtual_mfa_device_token.py:316
  assert no_mfa_message == expected_no_mfa_message
AssertionError: expected the refusal message 'User: arn:aws:iam::000000000000:user/sim2real-behav-sts-user-ff03aeb14b45 is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/sim2real-behav-sts-role-863e8be856c3', got 'User: ... on resource: arn:aws:iam::000000000000:role/sim2real-behav-sts-role-863e8be856c3. Go to https://us-east-1.console.aws.amazon.com/iam/home?region=us-east-1#/authorization-details/5uo5lbdr8mshsyzot8j9v8xbj for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: 5uo5lbdr8mshsyzot8j9v8xbj'

EXPECTED (AWS): HTTP 403, Error.Code 'AccessDenied', Error.Message = 'User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>' and nothing more — no terminating period, no console link, no authorization id.
ACTUAL (emulator): HTTP 403, Error.Code 'AccessDenied' (both correct), plus the appended authorization-details sentence.
The account id, user names, role names, region host and the authorization id in the strings above are per-run values; the divergence is the presence of the whole second sentence. Each check's positive control converged in the same run: the role was assumable before the MFA condition was added / with an MFA-bearing GetSessionToken session, so only the refusal's text diverges.

Model grounding — smithy_query query="operation" operation="AssumeRole" on services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json: input {RoleArn required @length 20-2048, RoleSessionName required @length 2-64 @pattern ^[\w+=,.@-]*$, SerialNumber @length 9-256, TokenCode @length 6 @pattern ^[\d]*$, DurationSeconds @range 900-43200, ...}; errors ExpiredTokenException 400, InvalidContextAssertion 400, MalformedPolicyDocument 400, PackedPolicyTooLarge 400, RegionDisabledException 403. No authorization error and no message text is modelled, so the single-sentence message is recorded behavior only.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1.
2. iam CreateUser with no identity policy granting s3, CreateAccessKey for it, and PutUserPolicy allowing sts:AssumeRole on the role below (so the refusal can only come from the trust policy's MFA condition).
3. iam CreateRole with a trust policy that Allows sts:AssumeRole to that user/account root with Condition {"Bool": {"aws:MultiFactorAuthPresent": "true"}} (or create it without the condition, confirm AssumeRole succeeds as a positive control, then iam UpdateAssumeRolePolicy to add the condition).
4. Using the user's long-term access key, call sts AssumeRole(RoleArn=<role>, RoleSessionName=<name>) with NO SerialNumber and NO TokenCode; poll until it is refused.
5. Read the ClientError: Error.Code is 'AccessDenied' and the status is 403 (both correct). Expect Error.Message == 'User: arn:aws:iam::<account>:user/<name> is not authorized to perform: sts:AssumeRole on resource: <role-arn>' with nothing after the role ARN. Observed: the message continues '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>'.
6. Confirm the trailer-carrying denial recordings still pass (e.g. sts.assume-role-mfa-session-role-mfa-gated-permission-denied and the iam:GetRole implicit-deny checks), so the trailer is suppressed per denial class rather than globally.
7. Re-replay sts.assume-role-trust-policy-mfa-condition-refuses-non-mfa-assume and sts.mfa-conditioned-role-assumable-only-with-a-real-virtual-mfa-device-token and confirm both pass.
