Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__kms.ml-transform-kms-key-id-that-does-not-exist-rejected glue__kms.ml-transform-sse-kms-key-the-role-cannot-describe-rejected
Issue-Key: glue__kms.ml-transform-kms-key-id-that-does-not-exist-rejected|_refusal#27|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: glue__kms.ml-transform-sse-kms-key-the-role-cannot-describe-rejected|_refused#29|AssertionError|raise AssertionError(f"the request was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# glue: CreateMLTransform never resolves or authorizes its KmsKeyId — an unknown key, a non-key string and a key the role cannot DescribeKey are all accepted (2 causes)

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMLTransform

## Description
Cause 1 of 2: a TransformEncryption KmsKeyId that names no key, or is not a key identifier at all, is accepted.
AWS: recorded behavior only — CreateMLTransform resolves KmsKeyId through KMS before anything else and refuses both a well-formed key ARN KMS does not hold and a string that is no key identifier with HTTP 400, Error.Code "InvalidInputException" and the fixed message "KmsKeyId does not exist or user does not have access to it.", creating no transform. The control in the same check shows that a resolvable key passes the key check and the request then stops on the next rule ("Number of columns in schema exceeded the maximum allowed number").
Emulator: HTTP 200 with a TransformId ('tfm-7ed037b3ff...'), so the transform is created under a key that does not exist.
Why: a typo'd or deleted key is only discovered when the transform runs; the client's error handling for InvalidInputException never fires.
Fix: KmsKeyId resolution in the CreateMLTransform handler, ahead of the schema/column validation.
Traces: glue__kms.ml-transform-kms-key-id-that-does-not-exist-rejected

Cause 2 of 2: a KmsKeyId the transform's role may not kms:DescribeKey is accepted.
AWS: recorded behavior only — Glue calls kms:DescribeKey as the transform's role and relays KMS's denial: HTTP 400, Error.Code "AccessDeniedException" with the message "User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: kms:DescribeKey on resource: arn:aws:kms:<region>:<account>:key/<key id> because no identity-based policy allows the kms:DescribeKey action (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)" — the role, key and request id are values, the rest is fixed — and no transform is created. Once kms:DescribeKey is granted the identical request passes the key check and stops on the column bound.
Emulator: HTTP 200 with a TransformId; the denial never happens.
Why: the key-policy/identity-policy requirement Glue documents for SSE-KMS transforms is unenforced, so a transform is created that cannot read its own encrypted data.
Fix: the CreateMLTransform handler's role-scoped kms:DescribeKey authorization check.
Traces: glue__kms.ml-transform-sse-kms-key-the-role-cannot-describe-rejected

## Evidence
Cause 1 expected ('InvalidInputException', 'KmsKeyId does not exist or user does not have access to it.'); actual 200 {'TransformId': 'tfm-7ed037b3ff0e8b7593a3f8bf9189bf9fea980ad6'} — harness: "expected a refusal, the call succeeded".
Cause 2 expected ('AccessDeniedException', 'User: <assumed role> is not authorized to perform: kms:DescribeKey on resource: <key arn> because no identity-based policy allows the kms:DescribeKey action (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)'); actual 200 {'TransformId': 'tfm-2bb3de5ee6e3f87bd24c11a439ca8b8b244c0a4e'}.

## Steps to Reproduce
1. Create a Glue database and table, and a role trusted by glue.amazonaws.com with catalog permissions.
2. glue:CreateMLTransform with TransformEncryption.MLUserDataEncryption.KmsKeyId = arn:aws:kms:<region>:<account>:key/<random uuid> (and again with a non-ARN string) — both return 200 with a TransformId instead of 400 InvalidInputException.
3. kms:CreateKey and give the role no kms:DescribeKey; CreateMLTransform naming that key — 200 instead of the relayed KMS AccessDeniedException.
