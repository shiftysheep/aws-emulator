Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.assume-role-replayed-mfa-token-code-rejected sts.get-session-token-issued-to-a-user-with-no-policies sts.get-caller-identity-answers-through-an-explicit-deny sts.saml-exchange-with-own-signed-assertion-vends-working-role-credentials sts.chained-session-tag-redefining-an-inherited-transitive-key-rejected sts.session-tag-overrides-a-role-tag-of-the-same-key-in-any-case sts.assume-role-with-saml-issues-credentials-bound-to-the-signed-assertion sts.mfa-gated-deactivate-mfa-device-rejected-without-an-mfa-session sts.scoped-credentials-layer-a-narrower-policy-on-the-same-session sts.scoped-credentials-reject-an-invalid-scope-down-policy-document sts.web-identity-exchange-needs-no-signature-while-assume-role-does
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts.assume-role-replayed-mfa-token-code-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {sorted(got)!r}")
Issue-Key: sts.get-session-token-issued-to-a-user-with-no-policies|_denial#15|AttributeError|auth_id = message.rsplit(" ", 1)[-1]
Issue-Key: sts.get-caller-identity-answers-through-an-explicit-deny|run#20|Timeout|time.sleep(min(2 * (attempt + 1), 10))
Issue-Key: sts.saml-exchange-with-own-signed-assertion-vends-working-role-credentials|run#18|Timeout|time.sleep(delay)
Issue-Key: sts.chained-session-tag-redefining-an-inherited-transitive-key-rejected|run#19|AssertionError|assert got == ("InvalidParameterValue", _CLASH), (
Issue-Key: sts|AssumeRole|AccessDenied
Issue-Key: sts.assume-role-with-saml-issues-credentials-bound-to-the-signed-assertion|run#32|AssertionError|assert creds["AccessKeyId"].startswith("ASIA"), "the access key id is not a temporary ASIA key"
Issue-Key: sts.mfa-gated-deactivate-mfa-device-rejected-without-an-mfa-session|run#11|AssertionError|assert _KEY_ID.fullmatch(key_id), f"unexpected access key id shape ({len(key_id)} chars)"
Issue-Key: sts.scoped-credentials-layer-a-narrower-policy-on-the-same-session|_check_layer#25|AssertionError|assert _ACCESS_KEY.match(creds["AccessKeyId"]), (
Issue-Key: sts.scoped-credentials-reject-an-invalid-scope-down-policy-document|run#23|AssertionError|assert _ACCESS_KEY.match(key_id), f"scoped AccessKeyId has {len(key_id)} chars"
Issue-Key: sts.web-identity-exchange-needs-no-signature-while-assume-role-does|run#24|AssertionError|assert _TEMP_KEY_ID.fullmatch(creds["AccessKeyId"]), (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# sts credential and policy evaluation: replayed MFA codes accepted, GetFederationToken and GetAccessKeyInfo unauthorized, SAML exchange refuses unsigned requests, session tags mis-handled, and temporary keys still carry the EMUL prefix (7 causes)

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Seven net-new causes in STS credential issuance and policy evaluation. Where an already-open issue describes the same root cause for other operations it is named, as none of these checks is listed on one.

Cause 1 of 7 — a replayed MFA TokenCode is accepted.
AWS: a TOTP code is single-use: an AssumeRole replaying a code the device already spent is refused (AccessDenied naming the MFA failure) and mints nothing.
Emulator: the replayed call succeeds, returning AssumedRoleUser/Credentials/PackedPolicySize (response keys ['AssumedRoleUser','Credentials','PackedPolicySize','ResponseMetadata','SessionTokenSize','SessionTokenUtilization']).
Why: MFA adds no replay protection — a captured code works forever, and no client can test the spent-code path. Recorded behavior only.
Fix: the STS MFA verification path — mark a validated code/step as spent per device and refuse a second use.
Traces: sts.assume-role-replayed-mfa-token-code-rejected

Cause 2 of 7 — GetFederationToken is not authorized.
AWS: GetFederationToken needs sts:GetFederationToken; an IAM user with no policies at all is refused with AccessDenied, "User: <user arn> is not authorized to perform: sts:GetFederationToken on resource: arn:aws:sts::<account>:federated-user/<Name>" plus AWS's authorization-details pointer, while the same policy-less user still gets credentials from GetSessionToken.
Emulator: GetFederationToken answers successfully for the policy-less user (the check's refusal helper received a response dict instead of an error message, raising AttributeError: 'dict' object has no attribute 'rsplit').
Why: an unprivileged user can mint federated credentials, and the distinction between GetSessionToken (needs nothing) and GetFederationToken (needs a grant) is erased. Recorded behavior only.
Fix: the sts GetFederationToken handler — authorize sts:GetFederationToken on arn:aws:sts::<account>:federated-user/<Name> before minting.
Traces: sts.get-session-token-issued-to-a-user-with-no-policies

Cause 3 of 7 — an explicit Deny is not applied to sts:GetAccessKeyInfo.
AWS: GetCallerIdentity needs no permission and answers through any deny, but its sibling GetAccessKeyInfo is authorized: a role whose only policy denies sts:GetCallerIdentity and sts:GetAccessKeyInfo is refused on GetAccessKeyInfo with AccessDenied, "User: <session arn> is not authorized to perform: sts:GetAccessKeyInfo with an explicit deny in an identity-based policy" (+ pointer).
Emulator: GetAccessKeyInfo keeps answering under the explicit deny; the check polls for the refusal and is cut off at its 60 s budget, so no refusal is ever produced.
Why: an explicit Deny on an STS read does nothing, and a client waiting for the deny to take effect hangs. Recorded behavior only.
Fix: the sts GetAccessKeyInfo handler — evaluate the caller's identity policy (including Deny) for sts:GetAccessKeyInfo.
Traces: sts.get-caller-identity-answers-through-an-explicit-deny

Cause 4 of 7 — AssumeRoleWithSAML refuses an unsigned (anonymous) request.
AWS: AssumeRoleWithSAML takes no SigV4 signature — the SAML assertion signed by the provider's key IS the credential — so an anonymous request carrying an assertion signed by the registered provider returns credentials plus Subject/SubjectType/Issuer/Audience/NameQualifier.
Emulator: the unsigned call is refused (AccessDenied/InvalidIdentityToken) on every attempt; the check retries with backoff and is cut off at its 60 s budget. The sibling web-identity exchange (also unsigned) is served, so the refusal is specific to the SAML path.
Why: the federation entry point for SAML IdPs is unusable from a browser/SDK that has no AWS credentials — the exact caller it exists for. Recorded behavior only.
Fix: the sts AssumeRoleWithSAML handler — accept anonymous requests and authenticate them by validating the assertion's signature against the registered SAML provider's metadata.
Traces: sts.saml-exchange-with-own-signed-assertion-vends-working-role-credentials

Cause 5 of 7 — the chained transitive session-tag clash is refused with the wrong message.
AWS: re-passing a tag key that an inherited transitive tag already holds is refused with InvalidParameterValue and the fixed sentence "One of the specified transitive tag keys can't be set because it conflicts with a transitive tag key from the calling session." (no variable parts — the key is not named), in any letter case.
Emulator: the code is right but the message is the emulator's own: "Tag key 'Project' is an inherited transitive session tag of the calling session and cannot be passed again."
Why: the refusal text differs from AWS's for the same violation (and names a key where AWS names none).
Fix: the sts AssumeRole session-tag validation — the transitive-clash message.
Traces: sts.chained-session-tag-redefining-an-inherited-transitive-key-rejected

Cause 6 of 7 — a session tag that overrides a role tag of the same key makes AssumeRole fail.
AWS: a session tag with the same key as a role tag (in any letter case) overrides the role tag, and the AssumeRole succeeds.
Emulator: the AssumeRole is refused with AccessDenied, "User: <session arn> is not authorized to perform: sts:AssumeRole on resource: <role arn>".
Why: the documented precedence of session tags over role tags cannot be exercised; a caller passing a tag the role already carries loses the role entirely. Recorded behavior only.
Fix: the sts AssumeRole session-tag merge/authorization path — case-insensitive override of role tags by session tags rather than a denial.
Traces: sts.session-tag-overrides-a-role-tag-of-the-same-key-in-any-case

Cause 7 of 7 — temporary credentials still carry an 'EMUL'-class AccessKeyId instead of ASIA.
AWS: every temporary credential (AssumeRole, AssumeRoleWithSAML, AssumeRoleWithWebIdentity, GetSessionToken, GetScopedCredentials) has an AccessKeyId matching ASIA followed by 16 upper-case alphanumerics.
Emulator: the key is 'EMULATORAS...' (20 chars, wrong prefix class) on all of these paths. Same root cause as the open issues 20261027T130805Z-sts-5-net-new-behavioral-root-causes-temporary.md, 20261102T105139Z-sts-assumerole-mints-temporary-credentials-with-an-emulator.md and 20261115T051545Z-sts-getsessiontoken-mints-an-emul-class-accesskeyid-instead.md, but none of them carries the five check ids below, which fail on the SAML, MFA-device, scope-down and web-identity paths.
Why: any client that classifies a credential by key prefix (long-term AKIA vs temporary ASIA) misclassifies every credential the emulator mints.
Fix: the shared temporary-credential minting path — issue ASIA-class access key ids.
Traces: sts.assume-role-with-saml-issues-credentials-bound-to-the-signed-assertion, sts.mfa-gated-deactivate-mfa-device-rejected-without-an-mfa-session, sts.scoped-credentials-layer-a-narrower-policy-on-the-same-session, sts.scoped-credentials-reject-an-invalid-scope-down-policy-document, sts.web-identity-exchange-needs-no-signature-while-assume-role-does

## Evidence
- sts.assume-role-replayed-mfa-token-code-rejected: AssertionError: expected a refusal, the call succeeded: ['AssumedRoleUser', 'Credentials', 'PackedPolicySize', 'ResponseMetadata', 'SessionTokenSize', 'SessionTokenUtilization']
- sts.get-session-token-issued-to-a-user-with-no-policies: AttributeError: 'dict' object has no attribute 'rsplit' at message.rsplit(...) — the refusal helper was handed the GetFederationToken response dict because the call succeeded where AccessDenied was due
- sts.get-caller-identity-answers-through-an-explicit-deny: Check timed out after 60.0s — the check polls GetAccessKeyInfo up to 10 times (2→10 s backoff) for the explicit-deny refusal and never gets one
- sts.saml-exchange-with-own-signed-assertion-vends-working-role-credentials: Check timed out after 60.0s inside the retry loop that tolerates only AccessDenied/InvalidIdentityToken on an UNSIGNED assume_role_with_saml
- sts.chained-session-tag-redefining-an-inherited-transitive-key-rejected: gave ('InvalidParameterValue', "Tag key 'Project' is an inherited transitive session tag of the calling session and cannot be passed again."), expected ('InvalidParameterValue', "One of the specified transitive tag keys can't be set because it conflicts with a transitive tag key from the calling session.")
- sts.session-tag-overrides-a-role-tag-of-the-same-key-in-any-case: ClientError (AccessDenied) when calling AssumeRole: User: arn:aws:sts::<account>:assumed-role/<caller>/role-tag-only is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::<account>:role/<role>
- ASIA cluster: 'the access key id is not a temporary ASIA key' / 'unexpected access key id shape (20 chars)' / 'AccessKeyId has length 20 and does not match ASIA...' / 'scoped AccessKeyId has 20 chars' / 'expected a temporary ASIA access key id, got one of 20 chars'

## Steps to Reproduce
1. Replayed MFA: create a user + virtual MFA device, AssumeRole with a TokenCode, then AssumeRole again with the same code — observe success.
2. GetFederationToken: create a user with no policies and an access key; call GetFederationToken(Name='no-grant') with it — observe credentials instead of AccessDenied.
3. Explicit deny: create a role whose only policy denies sts:GetCallerIdentity and sts:GetAccessKeyInfo, assume it, call GetAccessKeyInfo — observe it keeps answering.
4. SAML: CreateSAMLProvider with a self-signed metadata document, create a role trusting it, and call AssumeRoleWithSAML on an UNSIGNED client with an assertion signed by that key — observe repeated AccessDenied/InvalidIdentityToken.
5. Transitive tags: AssumeRole with Tags Project/Stage and TransitiveTagKeys=['Project'], then AssumeRole from that session passing Tags [{'Key':'Project'|'PROJECT'}] — read the message.
6. Session tag override: tag a role with Key=K, then AssumeRole passing a session tag with the same key in another case — observe AccessDenied.
7. ASIA: inspect Credentials.AccessKeyId from AssumeRoleWithSAML, GetSessionToken and GetScopedCredentials.
