Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__sqs.send-to-a-queue-whose-key-policy-denies-generate-data-key-rejected-until-allowed
Issue-Key: kms__sqs.send-to-a-queue-whose-key-policy-denies-generate-data-key-rejected-until-allowed|run#19|AssertionError|assert ids, f"refused send gave message {message!r} with no authorization or request id"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 21b5ee04752c1c61ac384eda50036e7caee6638d

# KMS's explicit-deny AccessDeniedException drops the authorization-details sentence AWS appends

> _Note: this issue was identified against the code base at commit `21b5ee04752c1c61ac384eda50036e7caee6638d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateDataKey

## Description
One cause.

Cause 1 of 1: when a queue's SSE-KMS send is refused because the key policy explicitly denies kms:GenerateDataKey, the surfaced KMS message is missing the console/authorization-id sentence.

AWS: KMS answers HTTP 400 AccessDeniedException whose message is 'User: <caller arn> is not authorized to perform: kms:GenerateDataKey on resource: <key arn> with an explicit deny in a resource-based policy. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id> (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)'. Fixed text: everything but the caller ARN, key ARN, region, authorization id and request id; variable text: those five, taken from the request and the emulator's state (the authorization id and request id are per-request). Note the sentence ends "...resource-based policy." WITH a period before "Go to". Recorded behavior for the sentence; code and status are already correct.

Emulator: answers the right code (KMS.AccessDeniedException surfaced through SQS) but the message stops at '...with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)' — no period after "policy", and no "Go to .../authorization-details/<id> ... authorization id: <id>" clause at all.

Why: a caller that parses the authorization id out of the refusal (to call GetRequestAuthorizationDetails, as the message itself instructs) finds nothing; support tooling and runbooks keyed on AWS's wording break on an otherwise correct denial.

Fix: the KMS authorization-failure message builder (explicit-deny branch) — emit the authorization-id clause and the terminating period.

Traces: kms__sqs.send-to-a-queue-whose-key-policy-denies-generate-data-key-rejected-until-allowed.

## Evidence
Expected (AWS): 'User: <caller> is not authorized to perform: kms:GenerateDataKey on resource: <key arn> with an explicit deny in a resource-based policy. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id> (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)'.
Actual (emulator): 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: kms:GenerateDataKey on resource: arn:aws:kms:us-west-2:000000000000:key/<id> with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)'.

## Steps to Reproduce
1. Create a KMS key whose policy explicitly denies kms:GenerateDataKey to the account root.
2. Create a queue with KmsMasterKeyId set to that key.
3. SendMessage to the queue and read the refusal message: the authorization-details clause is absent.
