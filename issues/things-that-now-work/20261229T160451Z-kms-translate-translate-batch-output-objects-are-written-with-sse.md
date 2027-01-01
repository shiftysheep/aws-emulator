Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__translate.batch-output-customer-key-encrypts-every-written-object kms__translate.import-terminology-with-disabled-customer-key-rejected
Issue-Key: kms__translate.batch-output-customer-key-encrypts-every-written-object|run#32|AssertionError|assert got == ("aws:kms", key_arn), f"object {key!r} is encrypted as {got!r}"
Issue-Key: kms__translate.import-terminology-with-disabled-customer-key-rejected|run#15|AssertionError|raise AssertionError("ImportTerminology still accepted a disabled key after its propagation window")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# translate: batch output objects are written with SSE-S3 (AES256) instead of the job's customer key, and ImportTerminology accepts a disabled key (2 causes)

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTextTranslationJob

## Description
Cause 1 of 2: a batch translation job whose OutputDataConfig names a customer managed key writes its objects under SSE-S3.
AWS: recorded behavior only — when StartTextTranslationJob is given OutputDataConfig.EncryptionKey {"Type": "KMS", "Id": <key arn>}, every object the job writes under the output prefix answers HeadObject with ServerSideEncryption "aws:kms" and SSEKMSKeyId equal to that key ARN (the job also echoes the key in DescribeTextTranslationJob's OutputDataConfig.EncryptionKey).
Emulator: the written objects answer ('AES256', None) — SSE-S3 with no SSEKMSKeyId — so the customer key is recorded on the job but never used to seal the output.
Why: the whole point of the job's EncryptionKey is that the translated text is wrapped by the customer's CMK; a client verifying its outputs' encryption (compliance scans, bucket policies that require aws:kms) sees AES256 and cannot revoke access by disabling the key.
Fix: the batch translation job's output writer (apply the job's EncryptionKey as SSE-KMS on each PutObject).
Traces: kms__translate.batch-output-customer-key-encrypts-every-written-object

Cause 2 of 2: ImportTerminology accepts a customer managed key while it is disabled.
AWS: recorded behavior only — ImportTerminology takes a grant on the named key, so while the key is Disabled the call is refused with HTTP 400, Error.Code "InvalidParameterValueException" and the message "Unable to create Grant for the KMS key <key arn>" — the fixed text is "Unable to create Grant for the KMS key " with the key ARN taken from the request — and no terminology exists (GetTerminology answers ResourceNotFoundException). Once the key is enabled the identical import succeeds and the terminology reports that EncryptionKey.
Emulator: the import keeps being accepted for the whole propagation window the check allows, so the disabled key never draws a refusal (harness: "ImportTerminology still accepted a disabled key after its propagation window").
Why: a disabled key is the documented kill switch for a terminology's data; here the resource is created regardless, and the client never sees the grant failure AWS reports.
Fix: the ImportTerminology handler's key validation / grant creation.
Traces: kms__translate.import-terminology-with-disabled-customer-key-rejected

## Evidence
Cause 1 expected HeadObject on every output object -> ('aws:kms', '<job key arn>'); actual object 'translated/<account>-TranslateText-<hash>/es.notice.txt' is ('AES256', None).
Cause 2 expected ('InvalidParameterValueException', 'Unable to create Grant for the KMS key <key arn>') while the key is Disabled, and GetTerminology -> ResourceNotFoundException; actual the import is accepted repeatedly until the window expires.

## Steps to Reproduce
Cause 1: 1. kms:CreateKey; create input/output S3 prefixes and a Translate job role. 2. translate:StartTextTranslationJob with OutputDataConfig.EncryptionKey {Type: KMS, Id: <key arn>}. 3. Wait for COMPLETED and s3:HeadObject each written object — ServerSideEncryption is 'AES256' with no SSEKMSKeyId instead of 'aws:kms' with the key ARN.
Cause 2: 1. kms:CreateKey then kms:DisableKey (DescribeKey reports Disabled). 2. translate:ImportTerminology with EncryptionKey {Type: KMS, Id: <key arn>} — accepted instead of refused with InvalidParameterValueException 'Unable to create Grant for the KMS key <arn>'.
