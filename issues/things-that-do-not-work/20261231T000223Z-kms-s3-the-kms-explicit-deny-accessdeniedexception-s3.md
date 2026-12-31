Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__s3.bucket-key-switches-the-kms-encryption-context-from-object-arn-to-bucket-arn kms__s3.key-policy-decrypt-deny-on-a-stored-context-value-rejects-get-object-until-lifted kms__s3.key-policy-encryption-context-condition-rejects-put-object-with-another-context-value kms__s3.kmsenvelope-deny-of-generate-data-key-blocks-the-default-encrypted-write-while-earlier-objects-stay-readable kms__s3.kmsenvelope-key-policy-deny-of-kms-decrypt-makes-the-sse-kms-object-unreadable-while-head-and-list-still-see-it
Issue-Key: kms__s3.bucket-key-switches-the-kms-encryption-context-from-object-arn-to-bucket-arn|run#40|AssertionError|assert message == expected_message, (
Issue-Key: kms__s3.key-policy-decrypt-deny-on-a-stored-context-value-rejects-get-object-until-lifted|run#21|AssertionError|assert got == want, f"GetObject of the sealed object answered {got!r}, expected {want!r}"
Issue-Key: kms__s3.key-policy-encryption-context-condition-rejects-put-object-with-another-context-value|run#25|AssertionError|assert refused == expected, f"the other-context write was refused with {refused!r}, expected {expected!r}"
Issue-Key: kms__s3.kmsenvelope-deny-of-generate-data-key-blocks-the-default-encrypted-write-while-earlier-objects-stay-readable|run#35|AssertionError|assert message == expected_message, (
Issue-Key: kms__s3.kmsenvelope-key-policy-deny-of-kms-decrypt-makes-the-sse-kms-object-unreadable-while-head-and-list-still-see-it|run#36|AssertionError|assert message == expected_message, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: ce459e0900ae840a5c233e2f4bc74f3fe40391a1

# kms__s3: the KMS explicit-deny AccessDeniedException S3 relays ends the denial sentence with a full stop AWS does not emit

> _Note: this issue was identified against the code base at commit `ce459e0900ae840a5c233e2f4bc74f3fe40391a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1: when a KMS key policy carries an explicit Deny, the AccessDenied that S3 returns for the SSE-KMS read or write it blocks carries one extra character — a terminating full stop — at the end of the KMS denial sentence.

AWS: recorded behavior only for the exact punctuation (the Smithy model types the member as `ErrorMessage`/`Message` with no pattern; `com.amazonaws.kms#AccessDeniedException` is the error class KMS raises for an explicit resource-policy Deny, and S3 surfaces it to the caller as its own `AccessDenied`). Across every recording in this group the message is the sentence
`User: <caller ARN> is not authorized to perform: <kms action> on resource: <key ARN> with an explicit deny in a resource-based policy`
and it ENDS THERE, with no terminating period. Fixed text: `User: `, ` is not authorized to perform: `, ` on resource: `, ` with an explicit deny in a resource-based policy`. Variable parts taken from the request and state: the caller's principal ARN (an IAM user ARN or an assumed-role session ARN), the KMS action actually denied (`kms:Decrypt`, `kms:Encrypt`, `kms:GenerateDataKey`), and the ARN of the key whose policy denied it. Status/code are correct in the emulator: HTTP 403, `AccessDenied`.

Emulator: emits the same sentence with a trailing `.` appended, e.g. `... with an explicit deny in a resource-based policy.` — the only difference between expected and actual in all five failing checks.

Why: a client that matches, logs, de-duplicates or asserts on the denial sentence (as every one of these checks does, and as AWS's own docs quote it) sees a string that is not byte-equal to AWS's. Tests and log-scrapers keyed on the AWS wording silently fail to match, and the extra period propagates into any message the caller re-wraps.

Fix: the component that renders the KMS explicit-deny AccessDenied message for S3's SSE-KMS code paths (the KMS authorization-denial message formatter, and whatever S3's GetObject/PutObject error relay does with it) must not append a sentence-terminating period. Note the same wording defect is already filed against OTHER services (20261230T143004Z-kms-secretsmanager-..., 20261230T210158Z-iam-kms-..., 20261230T172011Z-kms-ssm-..., 20261230T161437Z-codeartifact-kms-..., 20261230T142258Z-bedrock-agentcore-control-kms-...); none of those issues carries the kms__s3 replay keys, so this one must be closed on its own checks.

Traces: the five failing checks listed in trace_ids — the two encryption-context checks compare the full (code, message) tuple, the bucket-key and two kmsenvelope checks compare the message alone.

## Evidence
kms__s3.key-policy-decrypt-deny-on-a-stored-context-value-rejects-get-object-until-lifted:
  expected ('AccessDenied', 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy')
  actual   ('AccessDenied', 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy.')

kms__s3.key-policy-encryption-context-condition-rejects-put-object-with-another-context-value: same divergence with action kms:GenerateDataKey.
kms__s3.bucket-key-switches-the-kms-encryption-context-from-object-arn-to-bucket-arn: 'the refusal message must be KMS's explicit-deny verdict ... policy', got '... policy.' (kms:GenerateDataKey).
kms__s3.kmsenvelope-deny-of-generate-data-key-blocks-the-default-encrypted-write-while-earlier-objects-stay-readable: same, kms:GenerateDataKey.
kms__s3.kmsenvelope-key-policy-deny-of-kms-decrypt-makes-the-sse-kms-object-unreadable-while-head-and-list-still-see-it: same, kms:Decrypt.

Only the trailing '.' differs; status 403 and code AccessDenied match.

## Steps to Reproduce
1. CreateBucket and create a customer managed KMS key.
2. Put a key policy on that key with an explicit Deny of kms:Decrypt (or kms:GenerateDataKey / kms:Encrypt) for the calling principal.
3. PutObject with ServerSideEncryption=aws:kms and SSEKMSKeyId=<that key> (for the GenerateDataKey deny), or write first and then deny Decrypt and GetObject the object.
4. Read Error.Code and Error.Message off the ClientError.
Expected: 403 / AccessDenied with the message ending '... with an explicit deny in a resource-based policy' (no period).
Actual: the same message with a trailing '.' appended.
