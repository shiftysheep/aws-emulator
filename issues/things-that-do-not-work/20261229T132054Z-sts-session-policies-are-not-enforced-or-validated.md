Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.assume-role-with-saml-role-attribute-with-several-pairs-serves-each-listed-role sts.refreshed-role-session-gets-a-new-access-key-and-the-earlier-one-keeps-working sts.scoped-credentials-policy-incomplete-arn-rejected sts.session-token-credentials-reach-scoped-and-delegated-token-operations sts.get-access-key-info-names-the-account-of-a-key-set-inactive sts.get-session-token-still-issued-under-an-explicit-deny-of-its-action sts.userid-deny-naming-an-iam-user-refuses-its-session-token-credentials-denied sts.assume-role-managed-session-policy-with-incomplete-arn-grants-as-completed sts.assume-role-with-web-identity-eleventh-managed-session-policy-rejected sts.assume-role-session-policy-arn-naming-a-missing-policy-rejected sts.assume-role-session-tag-key-with-reserved-aws-prefix-rejected sts.get-federation-token-session-policy-incomplete-arn-rejected sts.assume-role-with-web-identity-inline-policy-with-incomplete-arn-rejected sts.scoped-credentials-ignore-a-source-identity-sent-with-the-request
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts.assume-role-with-saml-role-attribute-with-several-pairs-serves-each-listed-role|run#14|AssertionError|assert re.fullmatch(r"ASIA[A-Z0-9]{16}", creds["AccessKeyId"]), (
Issue-Key: sts.refreshed-role-session-gets-a-new-access-key-and-the-earlier-one-keeps-working|run#14|AssertionError|assert _TEMP_KEY.fullmatch(answer["Credentials"]["AccessKeyId"]), (
Issue-Key: sts.scoped-credentials-policy-incomplete-arn-rejected|run#19|AssertionError|assert re.fullmatch(r"ASIA[A-Z0-9]{12,124}", scoped_key), (
Issue-Key: sts.session-token-credentials-reach-scoped-and-delegated-token-operations|run#23|AssertionError|assert re.fullmatch(r"ASIA[A-Z0-9]{12,124}", scoped_key), (
Issue-Key: sts.get-access-key-info-names-the-account-of-a-key-set-inactive|run#9|AssertionError|assert key_id.startswith("AKIA") and len(key_id) == 20, (
Issue-Key: sts.get-session-token-still-issued-under-an-explicit-deny-of-its-action|run#16|AssertionError|assert re.fullmatch(r"AKIA[A-Z0-9]{16,}", key_id), (
Issue-Key: sts.userid-deny-naming-an-iam-user-refuses-its-session-token-credentials-denied|run#19|AssertionError|assert re.fullmatch(r"AKIA[A-Z0-9]{16,}", key_id), (
Issue-Key: sts.assume-role-managed-session-policy-with-incomplete-arn-grants-as-completed|_refusal#33|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {sorted(got)!r}")
Issue-Key: sts.assume-role-with-web-identity-eleventh-managed-session-policy-rejected|_refusal#31|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {sorted(got)!r}")
Issue-Key: sts.assume-role-session-policy-arn-naming-a-missing-policy-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused; it returned {sorted(result)!r}")
Issue-Key: sts.assume-role-session-tag-key-with-reserved-aws-prefix-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused; it returned {sorted(result)!r}")
Issue-Key: sts.get-federation-token-session-policy-incomplete-arn-rejected|_refused#17|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {sorted(got)!r}")
Issue-Key: sts.assume-role-with-web-identity-inline-policy-with-incomplete-arn-rejected|_refusal#27|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {sorted(got)!r}")
Issue-Key: iam|GetRole|AccessDenied
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# sts: session policies are not enforced or validated, credential key classes are wrong, and aws:SourceIdentity is missing from the request context

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
7 causes.

Cause 1 of 7: temporary credentials carry an 'EMULATOR'-class AccessKeyId instead of a 20-character ASIA key.
AWS: Credentials.AccessKeyId from AssumeRole, AssumeRoleWithSAML, GetSessionToken and GetScopedCredentials matches ^ASIA[A-Z0-9]{16}$ — the documented marker of a temporary credential (https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_identifiers.html#identifiers-unique-ids). Character content beyond the class is recorded behavior only.
Emulator: ids begin 'EMUL'/'EMULATORAS...' (e.g. 'EMULATORASEXWPX5V67J'), failing the class test on every op.
Why: clients that classify credentials by prefix misclassify every emulator session; the assertion fires before the behaviour under test, so refresh semantics, SAML multi-pair exchange and scoped/delegated token reach are left unexercised. (Open issues 20261027T130805Z-sts-5-net-new-behavioral-root-causes-temporary.md, 20261102T105139Z-sts-assumerole-mints-temporary-credentials-with-an-emulator.md and 20261115T051545Z-sts-getsessiontoken-mints-an-emul-class-accesskeyid-instead.md describe this class for other checks but carry none of the replay keys below.)
Fix: the credential minting shared by the STS token-issuing handlers (the access-key-id generator).
Traces: sts.assume-role-with-saml-role-attribute-with-several-pairs-serves-each-listed-role, sts.refreshed-role-session-gets-a-new-access-key-and-the-earlier-one-keeps-working, sts.scoped-credentials-policy-incomplete-arn-rejected, sts.session-token-credentials-reach-scoped-and-delegated-token-operations

Cause 2 of 7: long-term access keys are not AKIA-class 20-character ids.
AWS: iam:CreateAccessKey returns an AccessKeyId matching ^AKIA[A-Z0-9]{16}$; sts:GetAccessKeyInfo resolves such a key to its owning account.
Emulator: the id is neither 20 characters nor AKIA-prefixed ("the new access key id is not of the AKIA form: 20 characters", "a long-term access key id of length 20 does not start with AKIA").
Why: the AKIA/ASIA split is how a client tells a long-term key from a session key; key-class checks, credential reports and GetAccessKeyInfo-based attribution are all wrong.
Fix: the IAM CreateAccessKey handler's key-id generation (and the STS GetAccessKeyInfo resolution that depends on the class).
Traces: sts.get-access-key-info-names-the-account-of-a-key-set-inactive, sts.get-session-token-still-issued-under-an-explicit-deny-of-its-action, sts.userid-deny-naming-an-iam-user-refuses-its-session-token-credentials-denied

Cause 3 of 7: managed session policies passed in PolicyArns are not applied as a scope-down.
AWS: PolicyArns on AssumeRole / AssumeRoleWithWebIdentity cap the session to the intersection of the role's permissions and those managed policies. A session whose only managed session policy names a DIFFERENT resource is refused the call with HTTP 403 AccessDeniedException "User: <session-arn> is not authorized to perform: <action> on resource: <resource-arn> because no session policy allows the <action> action" (fixed text as quoted; session ARN, action and resource from the request). Reference: https://docs.aws.amazon.com/STS/latest/APIReference/API_AssumeRole.html.
Emulator: the session reads the resource anyway — ssm:GetParameter returns ['Parameter', 'ResponseMetadata'] for a parameter no passed policy allows, under both AssumeRole and AssumeRoleWithWebIdentity.
Why: PolicyArns is a primary privilege-reduction mechanism; ignoring it hands every session the role's full permissions, so a caller's scope-down is silently void.
Fix: the session-policy construction in the AssumeRole / AssumeRoleWithWebIdentity handlers and the authorization that consults it.
Traces: sts.assume-role-managed-session-policy-with-incomplete-arn-grants-as-completed, sts.assume-role-with-web-identity-eleventh-managed-session-policy-rejected

Cause 4 of 7: a PolicyArns entry naming a policy that does not exist is accepted.
AWS: AssumeRole with a PolicyArns entry that matches no managed policy is refused with HTTP 400 ValidationError and exactly "At least one Policy ARN in the PolicyArns parameter does not match an existing IAM Managed Policy ARN." (all fixed text).
Emulator: the call succeeds and returns credentials (keys ['AssumedRoleUser', 'Credentials', 'PackedPolicySize', 'ResponseMetadata', 'SessionTokenSize', 'SessionTokenUtilization']).
Why: a typo in a session-policy ARN silently yields an unrestricted session instead of a validation failure — the failure mode this validation exists to prevent.
Fix: the AssumeRole handler's PolicyArns validation in the STS service.
Traces: sts.assume-role-session-policy-arn-naming-a-missing-policy-rejected

Cause 5 of 7: a session tag key with the reserved aws: prefix is accepted.
AWS: tag keys beginning with aws: are reserved; AssumeRole with Tags=[{Key: 'aws:team', ...}] is refused with HTTP 400 InvalidParameterValue and the reserved-prefix message, while the same key without the prefix (e.g. 'app:team') is accepted — so the refusal is the prefix, not the colon. Reference: https://docs.aws.amazon.com/IAM/latest/UserGuide/id_tags.html.
Emulator: the call succeeds and returns credentials.
Why: a client can inject a session tag in the reserved namespace, which in AWS is impossible, so policies keyed on aws:PrincipalTag can be spoofed in the emulator.
Fix: the AssumeRole handler's session-tag validation in the STS service.
Traces: sts.assume-role-session-tag-key-with-reserved-aws-prefix-rejected

Cause 6 of 7: an inline session policy whose Resource is an incomplete ARN is accepted instead of refused as malformed.
AWS: a policy document whose Resource is a short ARN is refused when the session is minted — GetFederationToken answers HTTP 400 MalformedPolicyDocument "The following resources are invalid : <resource>" and AssumeRoleWithWebIdentity answers MalformedPolicyDocument "The following resources are invalid. They must be either '*' or an arn pattern: <resource>" (fixed text as quoted per operation, with the offending resource string copied from the submitted policy). The identical request with the completed ARN is accepted. Reference: https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_grammar.html.
Emulator: both calls succeed — GetFederationToken returns ['Credentials', 'FederatedUser', 'PackedPolicySize', ...] and AssumeRoleWithWebIdentity returns a full web-identity response.
Why: a malformed scope-down is accepted and (per cause 3) not enforced, so a caller believes it has narrowed a session when it has not, and never sees the validation error AWS raises.
Fix: the session-policy document validation shared by the GetFederationToken and AssumeRoleWithWebIdentity handlers.
Traces: sts.get-federation-token-session-policy-incomplete-arn-rejected, sts.assume-role-with-web-identity-inline-policy-with-incomplete-arn-rejected

Cause 7 of 7: aws:SourceIdentity is not populated in the request context of a session, so a grant conditioned on it never matches.
AWS: a session assumed with SourceIdentity=<value> carries aws:SourceIdentity=<value> (and keeps it across GetScopedCredentials, which never sets or changes it), so an identity policy statement allowing iam:GetRole under Condition StringEquals aws:SourceIdentity=<value> is satisfied and GetRole succeeds, while a statement keyed on a different value is refused AccessDenied "User: <session-arn> is not authorized to perform: iam:ListRoleTags on resource: role <role-name> because no identity-based policy allows the iam:ListRoleTags action".
Emulator: the positive control fails — GetRole through the scoped session raises AccessDenied 'User: <session-arn> is not authorized to perform: iam:GetRole on resource: role <role> because no identity-based policy allows the iam:GetRole action' even though the session's source identity is the granted one.
Why: source-identity conditions, a standard delegation audit control, deny every caller rather than the intended ones; a client cannot distinguish a working grant from a broken one.
Fix: the session-context population for assumed-role and scoped credentials in the STS service (carry SourceIdentity into the request context used by policy evaluation).
Traces: sts.scoped-credentials-ignore-a-source-identity-sent-with-the-request

## Evidence
Cause 1: "expected an ASIA-prefixed temporary AccessKeyId, got 'EMULATORASEXWPX5V67J'"; "the second role's key id has 20 chars or is not ASIA-prefixed"; "GetScopedCredentials returned an access key id of unexpected shape: 'EMUL'"; "the first AccessKeyId is not a temporary key of 20 characters".
Cause 2: "a long-term access key id of length 20 does not start with AKIA"; "the new access key id is not of the AKIA form: 20 characters" (x2).
Cause 3: expected ('AccessDeniedException', 'User: <session-arn> is not authorized to perform: ssm:GetParameter on resource: <parameter-arn> because no session policy allows the ssm:GetParameter action'); got a successful GetParameter returning ['Parameter', 'ResponseMetadata'].
Cause 4: expected ('ValidationError', 'At least one Policy ARN in the PolicyArns parameter does not match an existing IAM Managed Policy ARN.'); got credentials.
Cause 5: expected ('InvalidParameterValue', <reserved aws: prefix message>); got credentials.
Cause 6: expected ('MalformedPolicyDocument', 'The following resources are invalid : <short-arn>') for GetFederationToken and ('MalformedPolicyDocument', "The following resources are invalid. They must be either '*' or an arn pattern: <truncated-arn>") for AssumeRoleWithWebIdentity; both calls succeeded.
Cause 7: expected GetRole to succeed for the session whose SourceIdentity matches the condition; got ClientError (AccessDenied) 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: iam:GetRole on resource: role <role> because no identity-based policy allows the iam:GetRole action'.

## Steps to Reproduce
Cause 1/2: AssumeRole, AssumeRoleWithSAML, GetSessionToken, GetScopedCredentials and iam:CreateAccessKey, then inspect the AccessKeyId class (ASIA/AKIA, 20 chars).
Cause 3: create two managed policies (one naming parameter A, one naming parameter B), AssumeRole with PolicyArns=[the policy naming B] and call ssm:GetParameter on A -> expect AccessDeniedException with the session-policy message; repeat with AssumeRoleWithWebIdentity and ten PolicyArns, reading a parameter none of them names.
Cause 4: AssumeRole with PolicyArns naming a policy that was never created -> expect ValidationError.
Cause 5: AssumeRole with Tags=[{'Key': 'aws:team', 'Value': 'blue'}] -> expect InvalidParameterValue (control: 'app:team' is accepted).
Cause 6: GetFederationToken with a session Policy whose Resource is 'arn:aws:sqs', and AssumeRoleWithWebIdentity with a Policy whose Resource is an ARN missing its account/resource fields -> expect MalformedPolicyDocument on both.
Cause 7: create a role allowing iam:GetRole under Condition StringEquals aws:SourceIdentity=<kept>; AssumeRole with SourceIdentity=<kept>, call GetScopedCredentials (sending a different source identity) and then GetRole with the scoped credentials -> expect success, observe AccessDenied.
