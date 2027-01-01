Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr.security-configuration-rejects-illegal-encryption-semantics
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr.security-configuration-rejects-illegal-encryption-semantics|run#6|AssertionError|assert message == expected_message, (
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: e1bab1fab8db587d4b04b67c93c7a3cd950e1987

# EMR CreateSecurityConfiguration: wrong message text when SSE-KMS/CSE-KMS EncryptionMode omits AwsKmsKey

> _Note: this issue was identified against the code base at commit `e1bab1fab8db587d4b04b67c93c7a3cd950e1987`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSecurityConfiguration

## Description
Cause 1 of 1: CreateSecurityConfiguration correctly refuses a security configuration whose S3EncryptionConfiguration selects a KMS-based EncryptionMode without an AwsKmsKey, but it words the rejection message differently from AWS.

AWS: Smithy (com-amazonaws-emr-elasticmapreduce) models CreateSecurityConfiguration with input members Name (required) and SecurityConfiguration (required, a JSON document) and errors InvalidRequestException (client, HTTP 400) and InternalServerException. The model does not constrain the JSON document's contents, so the message text is recorded behavior only: AWS rejects a document whose AtRestEncryptionConfiguration.S3EncryptionConfiguration.EncryptionMode is a KMS-based mode with no AwsKmsKey with HTTP 400, error code InvalidRequestException and the message "Invalid security configuration; AwsKmsKey are required for 'SSE-KMS' or 'CSE-KMS' EncryptionMode." That message is entirely fixed text for this error class — it has no variable parts taken from the request or from state; in particular it names BOTH KMS modes ('SSE-KMS' or 'CSE-KMS') regardless of which one the request used, and uses the (ungrammatical, but real) verb form "are required". The sibling rejection in the same operation — an EncryptionMode outside the allowed set — is already produced correctly by the emulator ("Invalid security configuration; instance value (<submitted mode>) is not allowed; allowed values: [SSE-S3, SSE-KMS, CSE-KMS, CSE-Custom].", where only the parenthesised mode is taken from the request), which shows the refusal path exists and only this one message string diverges.

Emulator: the refusal happens with the right status and the right code (InvalidRequestException), but the message is "Invalid security configuration; AwsKmsKey is required for 'SSE-KMS' EncryptionMode." — it says "is required" instead of "are required", and names only 'SSE-KMS' instead of the fixed "'SSE-KMS' or 'CSE-KMS'" pair. Byte-for-byte, the emulator's message is not AWS's message for this error class.

Why: a client that classifies EMR security-configuration rejections cannot do so on code alone, because EMR reuses InvalidRequestException for every security-configuration failure (malformed JSON, duplicate name, missing name, unknown enum value, missing key). Callers, CLI wrappers and IaC tools therefore match on the message to tell "you forgot the KMS key" from "that name already exists", and surface the message verbatim to users. Against the emulator those matchers do not fire and the human-facing guidance omits that CSE-KMS has the same requirement, so a configuration that would be rejected identically on AWS is diagnosed differently or not at all.

Fix: the validation step for CreateSecurityConfiguration's SecurityConfiguration document (the handler's encryption-semantics validator, where the allowed-EncryptionMode check that already emits AWS's exact text lives) must emit AWS's fixed text for the missing-AwsKmsKey case, covering both KMS modes in one message, rather than a per-mode paraphrase.

Traces: emr.security-configuration-rejects-illegal-encryption-semantics (the check asserts the exact message after asserting the code; the enum-value break in the same check passes).

## Evidence
Check emr.security-configuration-rejects-illegal-encryption-semantics, assertion at check_emr_security_configuration_rejects_illegal_encryption_semantics.py:165.

Request: CreateSecurityConfiguration(Name=<unique name>, SecurityConfiguration={"EncryptionConfiguration":{"EnableInTransitEncryption":false,"EnableAtRestEncryption":true,"AtRestEncryptionConfiguration":{"S3EncryptionConfiguration":{"EncryptionMode":"SSE-KMS"}}}}) — i.e. the accepted SSE-S3 payload with the single leaf EncryptionMode mutated to SSE-KMS and no AwsKmsKey supplied.

Expected (AWS): HTTP 400, Error.Code = "InvalidRequestException", Error.Message = "Invalid security configuration; AwsKmsKey are required for 'SSE-KMS' or 'CSE-KMS' EncryptionMode."
Actual (emulator): HTTP 400, Error.Code = "InvalidRequestException" (correct), Error.Message = "Invalid security configuration; AwsKmsKey is required for 'SSE-KMS' EncryptionMode."

Harness message: AssertionError: the rejection of SSE-KMS with no AwsKmsKey must carry the message "Invalid security configuration; AwsKmsKey are required for 'SSE-KMS' or 'CSE-KMS' EncryptionMode.", got "Invalid security configuration; AwsKmsKey is required for 'SSE-KMS' EncryptionMode."

Message anatomy: the whole string is fixed text for this error class; no part of it is derived from the request, the generated configuration name, or emulator state. Divergences: "is required" vs "are required"; "'SSE-KMS'" vs "'SSE-KMS' or 'CSE-KMS'".

Control evidence that only the message diverges: the preceding break in the same check (EncryptionMode "SSE-XYZ") is accepted as matching AWS, so status, code, and the non-persistence of the rejected payload are all already right.

## Steps to Reproduce
1. Point an EMR client at the emulator.
2. Call CreateSecurityConfiguration with Name=<any unused name> and SecurityConfiguration set to the JSON document {"EncryptionConfiguration":{"EnableInTransitEncryption":false,"EnableAtRestEncryption":true,"AtRestEncryptionConfiguration":{"S3EncryptionConfiguration":{"EncryptionMode":"SSE-KMS"}}}} (no AwsKmsKey member).
3. Observe the ClientError: Error.Code is InvalidRequestException (correct) but Error.Message reads "Invalid security configuration; AwsKmsKey is required for 'SSE-KMS' EncryptionMode." instead of AWS's "Invalid security configuration; AwsKmsKey are required for 'SSE-KMS' or 'CSE-KMS' EncryptionMode."
4. Repeat with EncryptionMode "CSE-KMS" and no AwsKmsKey: AWS returns the same fixed message naming both modes.
5. Replay the whole check with: emr.security-configuration-rejects-illegal-encryption-semantics
