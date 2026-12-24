Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sns__sqs.iam-role-trust-mismatched-principal-sqs-blocked
Issue-Key: lambda__sns__sqs.iam-role-trust-mismatched-principal-sqs-blocked|run#16|AssertionError|assert message1 == expected_denial, f"expected message {expected_denial!r}, got {message1!r}"
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 088114f1af6501e424dc69370c8191f823420109

# sts AssumeRole trust-policy denial appends the authorization-details console trailer this recording does not carry

> _Note: this issue was identified against the code base at commit `088114f1af6501e424dc69370c8191f823420109`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
ONE net-new root cause, grounded in one failing behavioral check from simparity-behavioral-aws-v1. The check is reported under the `### lambda__sns__sqs` heading, is blocked by no unimplemented scaffold stub, and the replay reports it owned by no open issue.

Cause 1 of 1: the AssumeRole trust-policy refusal carries a second, console-pointer sentence AWS does not send for this denial class.

AWS: STS speaks awsQuery (com.amazonaws.sts#AWSSecurityTokenServiceV20110615, 2011-06-15). Smithy models NO authorization error on AssumeRole at all — its modelled errors are ExpiredTokenException(400), InvalidContextAssertionException(400), MalformedPolicyDocument(400), PackedPolicyTooLarge(400) and RegionDisabledException(403); AccessDenied/HTTP 403 is the authorization layer's service-common error, so its text is recorded behavior only. When the named role's trust policy does not admit the calling principal (here the trust names a service principal, `lambda.amazonaws.com`, while the caller is an IAM user), the recorded refusal is HTTP 403, Error.Code `AccessDenied`, and Error.Message is exactly ONE sentence and nothing after it. Fixed text: `User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>`. Variable parts, taken from the signed request and emulator state: <caller-arn> is the ARN the signing credentials resolve to (what GetCallerIdentity returns for them) and <role-arn> is the ARN of the role named in the request's RoleArn. There is no trailing deny-reason clause and no console pointer in this class. Note the trailer is NOT a blanket property of refusals in this build: some recorded denials DO carry it (that is open issue 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md, where the MFA-gated AssumeRole denial is MISSING it) while this trust-policy denial carries none — so the discriminator must be the denial class, not a global on/off. HTTP 403 and Error.Code `AccessDenied` are correct in the emulator and are not at issue; the check asserts the code first and that assertion passes, and it re-asserts the identical refusal on three further attempts spaced seconds apart, so the deny decision itself is right and settled.

Emulator: the refusal sentence is byte-for-byte correct, then a second sentence is appended that AWS did not send for this class: `. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>`, with the same per-run authorization id inside the link and after `authorization id:`. The id and the region in it are per-run values and are NOT the defect; the defect is the presence of the whole sentence, emitted by the shared denial-message builder for every STS denial regardless of class.

Why: a client relying on AWS's behavior matches, logs or asserts on the denial text for a trust-policy mismatch — the single most common AssumeRole failure. It is handed text AWS never sent, so message-equality assertions and policy-troubleshooting tooling built against real AWS break even though the status and code match, and an operator is pointed at a console link and an authorization id that identify nothing. Because the sibling MFA-gated denial needs the trailer PRESENT, a blanket choice in either direction leaves half the corpus wrong.

Fix: the sts AssumeRole denial path — the shared AccessDenied body serializer the sts handlers call (the same builder named by 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md). The trailer must be emitted per denial class, not unconditionally; closing this must leave the trailer-bearing STS refusals of that open issue passing too. This is the serializer, not the trust-policy evaluator: the allow/deny decision and the error code are already right.

Traces: lambda__sns__sqs.iam-role-trust-mismatched-principal-sqs-blocked.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 795/890 passed (89.3%), 82 mismatched, 13 errored, 0 skipped, bootstrap_signal false. 86/90 lambda__sns__sqs checks pass; the three sibling failures in that service are reported OWNED by open issues, this one is not.

[mismatch] lambda__sns__sqs.iam-role-trust-mismatched-principal-sqs-blocked
  check_lambda__sns__sqs_iam_role_trust_mismatched_principal_sqs_blocked.py:47
    assert message1 == expected_denial, f"expected message {expected_denial!r}, got {message1!r}"
  The preceding assertion `code1 == "AccessDenied"` PASSED, so the status and error code are right; only the message diverges.

  EXPECTED (AWS, recorded behavior only — no message text is modelled):
    'User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>'
  ACTUAL (emulator): that same sentence PLUS
    '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>'

  The run's literal values that filled the template — caller arn 'arn:aws:iam::000000000000:user/emulator', role arn 'arn:aws:iam::000000000000:role/sim2real-behav-badredrive-role-ad0ee59c0b4d', region 'us-west-2' and authorization id 'dfc3oh4h6454xzvhg3orvgipb' — are per-run state and are not part of the requirement. The requirement is that the message is the refusal sentence and stops there.

Model grounding — smithy_query query="operation" operation="AssumeRole" on services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json: AssumeRole input requires RoleArn (arnType, @length 20-2048) and RoleSessionName (roleSessionNameType, @length 2-64, @pattern ^[\w+=,.@-]*$); its modelled errors are ExpiredTokenException(400), InvalidContextAssertionException(400), MalformedPolicyDocumentException(400), PackedPolicyTooLargeException(400), RegionDisabledException(403). No AccessDenied error and no message text appear anywhere in the model, so the quoted sentence is recorded behavior only.

Related open issue, which does NOT cover this check (it carries the opposite direction for a different denial class and none of this check's replay key): 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md. The same builder defect in the iam service is 20261126T141645Z-iam-2-net-new-causes-the-accessdenied-authorization.md.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or run the single check lambda__sns__sqs.iam-role-trust-mismatched-principal-sqs-blocked).
2. sts GetCallerIdentity with the harness credentials and keep the returned Arn as <caller-arn>.
3. iam CreateRole(RoleName=<r>, AssumeRolePolicyDocument={"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}) — a trust policy that admits a service principal, not the caller. Keep Role.Arn as <role-arn>.
4. iam PutRolePolicy on <r> granting sqs:StartMessageMoveTask/SendMessage/ReceiveMessage/DeleteMessage/GetQueueAttributes on the queue pair (identity-based grants are irrelevant to the trust decision and only make the setup realistic).
5. sts AssumeRole(RoleArn=<role-arn>, RoleSessionName="s1") with the caller's own credentials. Expect HTTP 403, Error.Code 'AccessDenied', and Error.Message exactly 'User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>' with NOTHING after it. Observed: the '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>' sentence is appended.
6. Repeat the AssumeRole three more times a few seconds apart (the check does this, with RoleSessionName s2/s3/s4) and confirm the identical message each time — the divergence is the trailer, not an eventual-consistency window.
7. Confirm the sibling class still needs the trailer: the STS refusals listed in 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md must keep it, so the fix has to be per denial class, not a blanket on/off.
8. Re-replay lambda__sns__sqs.iam-role-trust-mismatched-principal-sqs-blocked and confirm it passes, including its positive control (an identical role trusting <caller-arn> is assumed and completes the SQS redrive).
