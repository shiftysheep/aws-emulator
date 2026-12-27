Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.assume-role-mfa-session-role-mfa-gated-permission-denied
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts.assume-role-mfa-session-role-mfa-gated-permission-denied|run#29|AssertionError|assert (code, message) == ("AccessDenied", _denial(head, message)), (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 892dcd17157cb649d42f52b93b08257759698364

# sts: the AssumeRole AccessDenied for a long-term user key refused by an MFA-requiring trust policy still omits AWS's per-request authorization-details pointer

> _Note: this issue was identified against the code base at commit `892dcd17157cb649d42f52b93b08257759698364`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 1: an AssumeRole refused because the role's trust policy requires aws:MultiFactorAuthPresent and the caller supplied no SerialNumber/TokenCode is answered with a denial message that stops at the role ARN and carries no authorization-details pointer.

NOTE ON OVERLAP: the open issue 20261221T203836Z-sts-the-assumerole-accessdenied-served-to-a-long.md describes this same denial class and lists the same check in its Traces; the replay report did not mark this check as OWNED by it, so it is filed here from the failing check rather than dropped. A fixer should treat that file as the same work and close both together, and must not re-oscillate the global trailer switch (see the per-class note below).

AWS: Smithy (com.amazonaws.sts#AWSSecurityTokenServiceV20110615, AssumeRole) models only ExpiredTokenException (400), InvalidContextAssertionException (400), MalformedPolicyDocumentException (400), PackedPolicyTooLargeException (400) and RegionDisabledException (403); an authorization refusal is the service-common AccessDenied with HTTP 403 and Error.Code `AccessDenied`, and its message text is recorded behavior only. For THIS denial class the recording carries the deny sentence followed by the per-request authorization-details pointer:
  `User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id>`
FIXED text (exact): `User: `, ` is not authorized to perform: sts:AssumeRole on resource: `, `. Go to https://`, `.console.aws.amazon.com/iam/home?region=`, `#/authorization-details/`, ` for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: `. VARIABLE parts come from the request and the emulator's state: `<caller-arn>` is the ARN the signing credentials resolve to (here the `arn:aws:iam::<account>:user/<name>` of the long-term access key), `<role-arn>` is the RoleArn exactly as supplied, `<region>` is the request's Region, and `<auth-id>` is a per-request id that MUST appear TWICE and IDENTICALLY — once as the last path segment of the console link and once after `authorization id: `. The check re-reads the id and the console Region out of the emulator's own message, so no recorded id, host or account value is part of the requirement.

Emulator: HTTP 403 and Error.Code `AccessDenied` are correct and the first sentence is correct, but the message ends at the role ARN — no period, no console link, no authorization id. The same suite run shows the emulator has a working trailer builder on another path (the iam:GetUser implicit-deny trailer asserted in sts.get-session-token-mfa-context-satisfies-mfa-conditioned-policy is well formed), so the omission is specific to this STS trust-policy denial path.

Why: a client reading the denial loses the authorization id it needs to call GetRequestAuthorizationDetails or to open the console authorization-details view, so the diagnosis path AWS advertises inside the message is absent, and any exact-match assertion on the refusal text fails.

Fix: STS's authorization-denial formatter for AssumeRole (the component composing the service-common AccessDenied message) must append the authorization-details pointer for this denial class, minting one `<auth-id>` per request and rendering it identically in the link path and after `authorization id: `. Scope it PER DENIAL CLASS, not with a global switch: open issue 20261218T205448Z-sts-authorization-denials-carry-the-wrong-authorization-details.md records other AssumeRole denial classes (nonexistent role, deleted role, foreign account, ExternalId mismatch) whose recordings carry NO trailer, and 20261218T080313Z / 20261218T091530Z / 20261219T100134Z cover further classes; both sets of recordings are authoritative.

Traces: sts.assume-role-mfa-session-role-mfa-gated-permission-denied (first refusal assertion).

## Evidence
Failing check sts.assume-role-mfa-session-role-mfa-gated-permission-denied, at the first refusal assertion (AssumeRole with no SerialNumber/TokenCode against a trust policy whose Condition is Bool aws:MultiFactorAuthPresent=true):

  AssertionError: AssumeRole without MFA on a trust policy requiring MFA was not refused: ('AccessDenied', 'User: arn:aws:iam::000000000000:user/sim2real-behav-mfa-u-eecd6159d140 is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/sim2real-behav-mfa-r-c5b6296cc6de')

  code:     'AccessDenied' (correct), HTTP 403 (correct)
  expected: '<deny sentence>. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id>' — the same <auth-id> in both places
  actual:   the deny sentence only; the message ends at the role ARN with no trailer at all.

The account id, user name and role name above are per-run values filling the template, not requirements; the divergence is the complete absence of the second sentence. Cross-check inside the same run: the identically shaped trailer on the iam:GetUser implicit deny (asserted by sts.get-session-token-mfa-context-satisfies-mfa-conditioned-policy) is produced correctly.

## Steps to Reproduce
1. Create an IAM user with no identity-based policies, and an access key for it.
2. Create a role whose trust policy Allows sts:AssumeRole to that user ARN with Condition {"Bool": {"aws:MultiFactorAuthPresent": "true"}}.
3. Using the user's long-term access key, call sts:AssumeRole with RoleArn = that role and any valid RoleSessionName, supplying NO SerialNumber and NO TokenCode.
4. Read Error.Code and Error.Message from the ClientError. Code is 'AccessDenied' and the status is 403 (both correct), but Message stops at '...on resource: <role-arn>' and omits '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id>' with the same <auth-id> rendered twice.
