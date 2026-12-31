Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected
Issue-Key: config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected|run#15|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.s3#AmazonS3
Issue-Commit: 4523b3c80102976847cbb5646732df1d617752a1

# Config PutDeliveryChannel's InsufficientDeliveryPolicyException message omits the trailing "provided kms key is '<key>'." clause

> _Note: this issue was identified against the code base at commit `4523b3c80102976847cbb5646732df1d617752a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutDeliveryChannel

## Description
ONE cause.

Cause 1 of 1: PutDeliveryChannel refuses a delivery channel whose s3KeyPrefix lies outside the recorder role's s3:PutObject grant with the right status and the right error code, but with a message that is missing its final clause. Failing check: config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected.

AWS: PutDeliveryChannel models InsufficientDeliveryPolicyException as a client error with httpError 400 (Smithy: PutDeliveryChannel.errors — InsufficientDeliveryPolicyException, InvalidS3KeyPrefixException, InvalidS3KmsKeyArnException, NoSuchBucketException, ... ; the model does not state the message text, so the message is recorded behavior only). When Config's writability probe cannot write under the requested key prefix, the recorded refusal message is a single sentence built from the request and the channel's own fields, with this fixed text and these variable parts: fixed text "Insufficient delivery policy to s3 bucket: ", then the request's s3BucketName; fixed text ", unable to write to bucket, provided s3 key prefix is '", then the request's s3KeyPrefix; fixed text "', provided kms key is '", then the request's s3KmsKeyArn — rendered as the literal null when the request carries no KMS key — and a closing fixed "'.". The kms-key clause is always present, including when no KMS key was supplied; the bucket name, prefix and key value are the only parts taken from the request.

Emulator: same HTTP 400 and the same InsufficientDeliveryPolicyException code, but it stops after the key-prefix clause and closes the sentence there, dropping the ", provided kms key is '<key>'." clause entirely — e.g. it answered "Insufficient delivery policy to s3 bucket: <bucket>, unable to write to bucket, provided s3 key prefix is 'ungranted'." where AWS answers "Insufficient delivery policy to s3 bucket: <bucket>, unable to write to bucket, provided s3 key prefix is 'ungranted', provided kms key is 'null'." (bucket name and prefix are request values; the check compares the whole message).

Why: the error message is a requirement of this error class. A client (or a test suite, or an operator reading the refusal) that matches Config's documented delivery-policy refusal, or that parses the reported KMS key out of it to tell a prefix fault from a KMS-grant fault, sees a shorter message against the emulator than against AWS: the match fails, or the KMS part of the diagnosis is simply unavailable, so the same refusal is classified differently in the two environments.

Fix: the PutDeliveryChannel handler's delivery-policy validation, where the InsufficientDeliveryPolicyException message is formatted — append the kms-key clause to the message template, rendering the channel's s3KmsKeyArn and the literal null when absent, instead of terminating the sentence after the key-prefix clause. Note the already-open issue 20261022T170950Z-config-error-paths-unenforced-delivery-channel-validation-and.md covers PutDeliveryChannel answering 200 where AWS refuses with this error; it does NOT cover the message text of the refusal once it is raised, which is this cause.

Traces: config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected (PutDeliveryChannel with s3KeyPrefix outside the recorder role's grant).

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this branch (221/249 passed; config__s3 4/5).

[mismatch] config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected
check_config__s3_delivery_channel_key_prefix_outside_the_role_grant_rejected.py, line 239, in run
  assert got == (...)
AssertionError: a key prefix outside the role's grant was answered ('InsufficientDeliveryPolicyException', "Insufficient delivery policy to s3 bucket: sim2real-6c5cb59764d5, unable to write to bucket, provided s3 key prefix is 'ungranted'.")

Expected (code, message):
  ('InsufficientDeliveryPolicyException',
   "Insufficient delivery policy to s3 bucket: <bucket>, unable to write to bucket, provided s3 key prefix is '<s3KeyPrefix>', provided kms key is '<s3KmsKeyArn or null>'.")
Actual (code, message):
  ('InsufficientDeliveryPolicyException',
   "Insufficient delivery policy to s3 bucket: <bucket>, unable to write to bucket, provided s3 key prefix is '<s3KeyPrefix>'.")

Status and error code agree; the sole divergence is the missing fixed clause ", provided kms key is '" + <value> + "'" before the closing period. The bucket name shown by the replay (sim2real-6c5cb59764d5) and the prefix ('ungranted') are per-run request values filling the template, not part of it.

Model grounding (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): PutDeliveryChannel errors include InsufficientDeliveryPolicyException (client, httpError 400, defaulted) and InvalidS3KmsKeyArnException; DeliveryChannel carries s3BucketName, s3KeyPrefix and s3KmsKeyArn.

## Steps to Reproduce
1. Clone the repo and build/boot the emulator from this branch.
2. Replay the behavioral suite simparity-behavioral-aws-v1 (or just the check below).
3. Check config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected: create an S3 bucket; create a recorder role granting s3:GetBucketAcl/s3:ListBucket on the bucket and s3:PutObject only on arn:aws:s3:::<bucket>/granted/AWSLogs/<account>/*; PutConfigurationRecorder with that role; PutDeliveryChannel with s3KeyPrefix 'granted' (accepted) and wait for Config's writability probe object under granted/.
4. Call PutDeliveryChannel again on the same channel with s3KeyPrefix 'ungranted' and no s3KmsKeyArn.
5. Observe the refusal: HTTP 400 / InsufficientDeliveryPolicyException (correct) with message "...provided s3 key prefix is 'ungranted'." — AWS answers "...provided s3 key prefix is 'ungranted', provided kms key is 'null'."
6. Re-replay config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected to confirm the fix.
