Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__lambda__s3.cdk-deploy-role-passrole-rejects-non-cfn-exec-role
Issue-Key: sts|AssumeRole|AccessDenied
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: aabae10d68927bbd4edba92c54e9e31d9e270938

# sts: the AssumeRole AccessDenied raised by a trust policy's `Null: {sts:ExternalId: true}` condition omits AWS's per-request authorization-details pointer

> _Note: this issue was identified against the code base at commit `aabae10d68927bbd4edba92c54e9e31d9e270938`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 1: an sts:AssumeRole that is refused because the target role's trust policy carries Condition {"Null": {"sts:ExternalId": "true"}} and the caller DID supply an ExternalId is answered with a denial message that stops at the role ARN and carries no authorization-details pointer.

NOTE ON OVERLAP: the open issues 20261222T092259Z-sts-the-assumerole-accessdenied-for-a-long-term.md and 20261224T231139Z-sts-the-assumerole-accessdenied-for-an-mfa-requiring.md describe the trailer on the MFA-requiring trust-policy denial class (one for its absence, one for its presence). Neither covers this denial class and the replay report did not mark this check as OWNED by either, so it is filed here from the failing check rather than dropped. A fixer must scope the change PER DENIAL CLASS and must not flip a global trailer switch, because other AssumeRole denial classes are recorded with NO trailer.

AWS: Smithy (com.amazonaws.sts#AWSSecurityTokenServiceV20110615, AssumeRole) models only ExpiredTokenException (400), InvalidContextAssertionException (400), MalformedPolicyDocumentException (400), PackedPolicyTooLargeException (400) and RegionDisabledException (403); an authorization refusal is the service-common AccessDenied with HTTP 403 and Error.Code `AccessDenied`, and the message text is recorded behavior only. For THIS denial class the recording carries the deny sentence followed by the per-request authorization-details pointer:
  `User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id>`
FIXED text (exact): `User: `, ` is not authorized to perform: sts:AssumeRole on resource: `, `. Go to https://`, `.console.aws.amazon.com/iam/home?region=`, `#/authorization-details/`, ` for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: `. VARIABLE parts come from the request and the emulator's state: `<caller-arn>` is the ARN the signing credentials resolve to, `<role-arn>` is RoleArn exactly as supplied, `<region>` is the request's Region, and `<auth-id>` is a per-request id that MUST appear TWICE and IDENTICALLY — once as the last path segment of the console link and once after `authorization id: `. The check re-reads the id and the console region out of the emulator's own message (regex `\. Go to https://[a-z0-9-]+\.console\.aws\.amazon\.com/iam/home\?region=[a-z0-9-]+#/authorization-details/(\w+) for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: \1`), so no recorded id, host, account or role name is part of the requirement.

Emulator: HTTP 403 and Error.Code `AccessDenied` are correct and the first sentence is correct, but the message ends at the role ARN — no period, no console link, no authorization id, so the regex above matches nothing and the check falls back to the `<authorization-details pointer>` placeholder it prints in the failure.

Why: a client reading this denial loses the authorization id it needs to call GetRequestAuthorizationDetails or to open the console authorization-details view, so the diagnosis path AWS advertises inside the message itself is absent; any client or test asserting on the exact refusal text of a CDK deploy-role assume sees a different message than AWS sends.

Fix: STS's authorization-denial formatter for AssumeRole — the component composing the service-common AccessDenied message for a trust-policy refusal — must append the authorization-details pointer for this denial class, minting one `<auth-id>` per request and rendering it identically in the link path and after `authorization id: `.

Traces: cloudformation__iam__lambda__s3.cdk-deploy-role-passrole-rejects-non-cfn-exec-role (step 4, the first refusal assertion of the check).

## Evidence
Failing check cloudformation__iam__lambda__s3.cdk-deploy-role-passrole-rejects-non-cfn-exec-role, at run.py line 136 (`_expect(lambda: sts.assume_role(...), ..., iam_api=True)`), which calls AssumeRole on the CDK bootstrap deploy role with ExternalId supplied while the role's trust policy carries Condition {"Null": {"sts:ExternalId": "true"}}:

  AssertionError: the trust policy's `Null: {sts:ExternalId: true}` condition must deny an assume that supplies an ExternalId:
    expected ('AccessDenied', 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/cdk-qc598551eb-deploy-role-000000000000-us-west-2. Go to <authorization-details pointer>')
    got      ('AccessDenied', 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/cdk-qc598551eb-deploy-role-000000000000-us-west-2')

  code:     'AccessDenied' (correct), HTTP 403 (correct)
  expected: '<deny sentence>. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id>' — the same <auth-id> in both places
  actual:   the deny sentence only; the message ends at the role ARN with no trailer at all.

The account id, user name, role name, qualifier and region above are per-run values filling the template, not requirements; `<authorization-details pointer>` is the placeholder the check substitutes precisely because the emulator's message contained no pointer to read a region and id back from. The divergence is the complete absence of the second sentence.

## Steps to Reproduce
1. Create (or `cdk bootstrap`) a CDK bootstrap deploy role whose trust policy Allows sts:AssumeRole to the account root/calling user with Condition {"Null": {"sts:ExternalId": "true"}}.
2. With a long-term user access key, call sts:AssumeRole with RoleArn = that deploy role, RoleSessionName = any valid value, and ExternalId = any value (e.g. 'sim2real-not-allowed').
3. Read Error.Code, the HTTP status and Error.Message from the resulting ClientError. Code is 'AccessDenied' and the status is 403 (both correct), but Message stops at '...on resource: <role-arn>'.
4. Expected: the message continues '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id>', with the same per-request <auth-id> rendered in both positions.
