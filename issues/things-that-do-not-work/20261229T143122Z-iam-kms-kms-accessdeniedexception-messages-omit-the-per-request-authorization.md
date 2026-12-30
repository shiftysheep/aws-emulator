Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kms.create-key-and-generate-random-under-key-scoped-policy-denied
Issue-Key: iam__kms.create-key-and-generate-random-under-key-scoped-policy-denied|_auth_id#26|AssertionError|assert re.fullmatch(r"[0-9a-z]{16,64}", auth_id), f"authorization id shaped {auth_id!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kms#TrentService
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# KMS AccessDeniedException messages omit the per-request authorization-details pointer

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKey

## Description
Cause 1 of 1: a KMS denial ends at the policy clause, without the authorization-details pointer and authorization id AWS appends, so a client cannot recover the per-request authorization id from the refusal.

AWS: recorded behavior only for the trailer. A KMS AccessDeniedException for a call a key-scoped policy does not cover reads 'User: <caller-arn> is not authorized to perform: kms:CreateKey on resource: <resource> because no identity-based policy allows the kms:CreateKey action. Go to <https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id>> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id>' — the sentence frame is fixed and the authorization id (16-64 lowercase alphanumerics) is minted per request, so the message always ends ': <auth-id>'.

Emulator: the message stops after '... because no identity-based policy allows the kms:CreateKey action', so the last ': '-delimited segment is the resource ARN rather than an authorization id.

Why: tooling that extracts the authorization id to call GetRequestAuthorizationDetails (or to correlate a denial with its details record) has nothing to extract; the same trailer is already tracked for EC2 in 20261225T073115Z-ec2-iam-sts-… and 20261217T010516Z-ec2-iam-…, which do not cover KMS.

Fix: the KMS denial-message builder — append the authorization-details pointer and the request's authorization id.

Traces: iam__kms.create-key-and-generate-random-under-key-scoped-policy-denied.

## Evidence
"authorization id shaped 'arn:aws:kms:us-west-2:000000000000:* because no identity-based policy allows the kms:CreateKey action'" — the check takes the text after the final ': ' and finds the resource clause, because the trailing '... authorization id: <id>' sentence is missing.

## Steps to Reproduce
1. Assume a role whose KMS grant is scoped to specific key ARNs.
2. Call CreateKey (and GenerateRandom) with those credentials.
3. Read the AccessDeniedException message — it ends at the policy clause, with no authorization-details pointer or authorization id.
