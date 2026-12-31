Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__lambda__s3.sse-kms-object-unreadable-when-key-policy-denies-role
Issue-Key: kms__lambda__s3.sse-kms-object-unreadable-when-key-policy-denies-role|run#20|AssertionError|assert after["denied.txt"]["message"] == expected_message, after["denied.txt"]
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: ce459e0900ae840a5c233e2f4bc74f3fe40391a1

# kms__lambda__s3: the KMS explicit-deny AccessDenied a function's SSE-KMS GetObject returns ends the denial sentence with a full stop AWS does not emit

> _Note: this issue was identified against the code base at commit `ce459e0900ae840a5c233e2f4bc74f3fe40391a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1: when a Lambda function's execution role is explicitly denied kms:Decrypt by the key policy of the CMK that sealed an S3 object, the AccessDenied the in-function GetObject returns carries one extra character — a terminating full stop at the end of the KMS denial sentence.

AWS: recorded behavior only for the exact punctuation (the message member is modeled without a pattern). The recorded sentence is
`User: <assumed-role session ARN> is not authorized to perform: kms:Decrypt on resource: <key ARN> with an explicit deny in a resource-based policy`
and it ends there. Fixed text: `User: `, ` is not authorized to perform: kms:Decrypt on resource: `, ` with an explicit deny in a resource-based policy`. Variable parts from the request and state: the role-session ARN `arn:aws:sts::<account>:assumed-role/<execution role name>/<function name>` and the ARN of the denied key. Status 403, code `AccessDenied` — both correct in the emulator.

Emulator: appends a trailing `.` to that sentence; it is the only difference the check reports.

Why: a client inside the function (or a test harness grading it) that matches on AWS's denial wording does not match the emulator's string, so an authorization failure that should be recognised and classified by message is seen as an unknown denial.

Fix: the KMS authorization-denial message formatter used on the SSE-KMS read path (and whatever relays it into S3's GetObject error) must not terminate the sentence with a period. The same punctuation defect is filed for other services (20261230T143004Z-kms-secretsmanager-..., 20261230T210158Z-iam-kms-...); neither carries this check's replay key.

Traces: kms__lambda__s3.sse-kms-object-unreadable-when-key-policy-denies-role.

## Evidence
AssertionError at check line 460 comparing after['denied.txt']['message'] with the expected sentence:
  expected: 'User: arn:aws:sts::<account>:assumed-role/<role>/<function> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy'
  actual:   same string + '.'
Code is AccessDenied in both; no plaintext body was returned, as required.

## Steps to Reproduce
1. Create a CMK, an S3 bucket, and a Lambda function whose execution role may read the bucket.
2. Write an object with ServerSideEncryption=aws:kms under that CMK.
3. Put a key policy on the CMK with an explicit Deny of kms:Decrypt for the function's execution role.
4. Invoke the function so it calls GetObject on the sealed key and returns Error.Code/Error.Message.
Expected: AccessDenied with the message ending '... with an explicit deny in a resource-based policy' (no period).
Actual: the same message with a trailing '.'.
