Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.iam-role-trust-policy-wrong-principal-negative
Issue-Key: redshift__sqs.iam-role-trust-policy-wrong-principal-negative|run#14|AssertionError|assert msg == (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0614b3d619b709f818fdff38a4dad06cd8227637

# redshift__sqs: the sts AssumeRole AccessDenied message for a role whose trust policy names only a service principal appends an authorization-details console trailer AWS does not send

> _Note: this issue was identified against the code base at commit `0614b3d619b709f818fdff38a4dad06cd8227637`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
ONE net-new root cause, grounded in one failing behavioral check from simparity-behavioral-aws-v1. The check is reported under the `### redshift__sqs` heading, is blocked by no unimplemented scaffold stub, and the replay reports it owned by no open issue.

Cause 1 of 1: the AssumeRole trust-policy refusal carries a second, console-pointer sentence AWS does not send for this denial class.
Failing check id: redshift__sqs.iam-role-trust-policy-wrong-principal-negative.

AWS: STS speaks awsQuery (com.amazonaws.sts#AWSSecurityTokenServiceV20110615, api version 2011-06-15). The model declares NO authorization error on AssumeRole — its modelled errors are ExpiredTokenException(400), InvalidContextAssertionException(400), MalformedPolicyDocumentException(400), PackedPolicyTooLargeException(400) and RegionDisabledException(403); AccessDenied/HTTP 403 comes from the authorization layer, so its text is recorded behaviour only. When the role named in RoleArn has a trust policy that does not admit the calling principal (here the trust names only the service principal ec2.amazonaws.com while the caller is an IAM user), the recorded refusal is HTTP 403, Error.Code `AccessDenied`, and Error.Message is exactly ONE sentence with nothing after it. Fixed text: `User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>`. Variable parts, taken from the signed request and emulator state: <caller-arn> is the ARN the signing credentials resolve to (what GetCallerIdentity returns for them) and <role-arn> is the ARN of the role named in RoleArn. No deny-reason clause and no console pointer belong to this class.

Emulator: the refusal sentence itself is correct, and then a second sentence is appended that AWS does not send for this class: `. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>`, carrying the same per-run authorization id inside the link and after `authorization id:`. The id and the region inside it are per-run values and are NOT the defect; the defect is the presence of the whole trailing sentence, emitted by the shared STS denial-message builder regardless of denial class. HTTP 403 and Error.Code `AccessDenied` are right — the check asserts the code first and that assertion passes — and the positive control (a sibling role with the same inline SQS policy whose trust names the account root) is assumed successfully, so the trust-policy decision itself is correct.

Why: a client relying on AWS's behaviour matches, logs or asserts on the denial text for a trust-policy mismatch, which is the most common AssumeRole failure there is. It receives text AWS never sent, so message-equality assertions and policy-troubleshooting tooling written against real AWS break even though the status and code match, and an operator is pointed at a console link and an authorization id that identify nothing.

Fix: the sts AssumeRole denial path — the shared AccessDenied body serializer the sts handlers call. The trailer must be emitted per denial class rather than unconditionally; the trust-policy evaluator and the error code are already correct and must not change.

Traces: redshift__sqs.iam-role-trust-policy-wrong-principal-negative.

Related open issue, which does NOT cover this check (it carries a different service heading and a different replay key, and the replay reports this check owned by no issue): 20261218T080313Z-lambda-sns-sqs-sts-assumerole-trust-policy-denial-appends-the-authorization.md describes the same builder defect for the lambda__sns__sqs check iam-role-trust-mismatched-principal-sqs-blocked. 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md carries the OPPOSITE direction for a different denial class (a refusal that must KEEP the trailer), so a blanket on/off in either direction leaves half the corpus wrong — the discriminator has to be the denial class.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 1997/2245 passed (89.0%), 199 mismatched, 49 errored, 0 skipped, bootstrap_signal false.

[mismatch] redshift__sqs.iam-role-trust-policy-wrong-principal-negative
  check_redshift__sqs_iam_role_trust_policy_wrong_principal_negative.py:52 in run
    assert msg == (
        f"User: {caller_arn} is not authorized to perform: sts:AssumeRole on resource: {bad_role['Arn']}"
    ), msg
  AssertionError: User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/sim2real-trust-bad-role-<id>. Go to https://us-west-2.console.aws.amazon.com/iam/home?region=us-west-2#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>

The preceding assertion `code == "AccessDenied"` PASSED, and so did the positive control (the sibling role trusting arn:aws:iam::<account>:root was assumed and returned Credentials with an AccessKeyId), so the status, the error code and the allow/deny decision are all right; only the message diverges.

EXPECTED (AWS, recorded behaviour only — no message text is modelled):
  'User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>'
  — fixed text as quoted; <caller-arn> from the signing credentials (GetCallerIdentity Arn), <role-arn> from the request's RoleArn.
ACTUAL (emulator): that sentence PLUS
  '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>'

The run's literal values that filled the template — caller arn 'arn:aws:iam::000000000000:user/emulator', role arn 'arn:aws:iam::000000000000:role/sim2real-trust-bad-role-b41c26ebc9b0', region 'us-west-2' and authorization id '7prnlqze8tud33r0a4wdjakkv' — are per-run state and are not part of the requirement. The requirement is that the message is the refusal sentence and stops there.

Model grounding: AssumeRole in com.amazonaws.sts#AWSSecurityTokenServiceV20110615 requires RoleArn (arnType, @length 20-2048) and RoleSessionName (@length 2-64, @pattern ^[\w+=,.@-]*$); its modelled errors are ExpiredTokenException(400), InvalidContextAssertionException(400), MalformedPolicyDocumentException(400), PackedPolicyTooLargeException(400), RegionDisabledException(403). No AccessDenied error and no message text appear in the model, so the quoted sentence is recorded behaviour only.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or run the single check redshift__sqs.iam-role-trust-policy-wrong-principal-negative).
2. sts GetCallerIdentity with the harness credentials; keep the returned Arn as <caller-arn> and Account as <account>.
3. sqs CreateQueue(QueueName=<q>) and read its QueueArn; build an inline policy allowing sqs:SendMessage on that ARN.
4. iam CreateRole(RoleName=<good>, AssumeRolePolicyDocument={"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"sts:AssumeRole"}]}) and attach the inline policy. Positive control: sts AssumeRole on it succeeds and returns Credentials (passes today).
5. iam CreateRole(RoleName=<bad>, AssumeRolePolicyDocument={"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}) and attach the same inline policy. Keep Role.Arn as <role-arn>.
6. sts AssumeRole(RoleArn=<role-arn>, RoleSessionName="sim2real-bad-session") with the caller's own credentials. Expect HTTP 403, Error.Code 'AccessDenied', and Error.Message exactly 'User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>' with NOTHING after it. Observed: the '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>' sentence is appended.
7. Confirm the sibling class still needs the trailer: the STS refusals listed in 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md must keep it, so the fix has to be per denial class, not a blanket on/off.
8. Re-replay redshift__sqs.iam-role-trust-policy-wrong-principal-negative (and lambda__sns__sqs.iam-role-trust-mismatched-principal-sqs-blocked, the same cause under its own open issue) and confirm both pass.
