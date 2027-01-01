Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__payment-cryptography.alias-create-get-delete-audited-with-each-read-only-flag cloudtrail__payment-cryptography.create-alias-for-absent-key-rejected-and-recorded-with-error-code cloudtrail__payment-cryptography.import-key-denied-to-a-role-without-the-permission-audited-under-the-role-session cloudtrail__payment-cryptography.import-key-naming-an-alias-without-a-key-rejected-and-audited-with-its-error-code cloudtrail__payment-cryptography.import-key-with-an-unknown-wrapping-key-rejected-and-audited-with-its-error-code
Issue-Key: cloudtrail__payment-cryptography|CreateAlias|ValidationException
Issue-Finder-Service: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# cloudtrail__payment-cryptography: every Payment Cryptography audit check is blocked because CreateAlias refuses a keyless alias

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAlias

## Description
Cause 1 of 1: CreateAlias refuses a request that carries no KeyArn, so no CloudTrail audit check for Payment Cryptography can set up its subject.

AWS: Smithy CreateAliasInput — `AliasName` (AliasName, len 7..256, pattern ^alias/[a-zA-Z0-9/_-]+$) is @required; `KeyArn` (KeyArn, len 70..150) is OPTIONAL. AWS accepts CreateAlias with AliasName alone, answers HTTP 200 with `{"Alias": {"AliasName": "<name>"}}` (no KeyArn), and records a CloudTrail management event with eventSource `payment-cryptography.amazonaws.com`, readOnly false and responseElements `{"alias": {"aliasName": "<name>"}}`. CreateAlias's modeled errors are AccessDeniedException(403), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), ValidationException(400).

Emulator: every CreateAlias that omits KeyArn is refused with HTTP 400 `ValidationException` and the message `KeyArn is required: an alias cannot be created without a key`. The guard is in services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane/src/ops/create_alias.rs:209-220, which treats the doc sentence "You can't create an alias without a key" as an input constraint the model does not state.

Why: a client gets a 400 on a request AWS answers 200. For this service pairing the consequence is that the whole Payment Cryptography audit surface is unverifiable: all five checks create a keyless alias as their first or control call, so nothing downstream — the CreateAlias/GetAlias/DeleteAlias audit records, the readOnly flags, the errorCode recorded for a refused CreateAlias or ImportKey, the requestParameters/responseElements shapes, the redaction of `wrappedKeyBlock`, and the resources entry naming the wrapping key — is exercised at all. Fixing the guard is necessary before any of those can be judged, and further audit divergences may surface behind it.

Fix: the CreateAlias handler's validation in the payment-cryptography control-plane crate (src/ops/create_alias.rs) — accept a request with no KeyArn and store the alias unbound, keeping ConflictException for a duplicate name and ResourceNotFoundException (ResourceId = the request's KeyArn, empty message) when a named key does not exist. This is the same root cause as Cause 1 of the issue filed under service `payment-cryptography`; this issue records the CloudTrail checks it blocks, which that one does not carry.

Traces: the five failing checks listed in trace_ids, each stopping on the same CreateAlias call.

## Evidence
Replay of suite simparity-behavioral-aws-v1: cloudtrail__payment-cryptography 0/5 passed (0%), 5 failed — all five with the identical error:

`botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateAlias operation: KeyArn is required: an alias cannot be created without a key`

Expected (AWS): HTTP 200 and `{"Alias": {"AliasName": "alias/<name>"}}`. Smithy model (com-amazonaws-paymentcryptography-paymentcryptographycontrolplane.json) marks only `AliasName` @required on CreateAliasInput; `KeyArn` has no @required trait.

Emulator source: src/ops/create_alias.rs:213-220 — `let Some(key_arn) = input.key_arn.clone() else { return Err(ValidationException { message: "KeyArn is required: an alias cannot be created without a key" }) }`.

Because the refusal happens before the audited calls, the recorded expectations these checks assert (eventSource `payment-cryptography.amazonaws.com`, eventCategory `Management`, managementEvent true, readOnly true for GetAlias / false for CreateAlias, DeleteAlias and ImportKey, errorCode `ResourceNotFoundException` or `AccessDenied` with no errorMessage, responseElements null on a refusal, and a redacted `wrappedKeyBlock`) were never reached.

## Steps to Reproduce
1. Against the emulator run `aws payment-cryptography create-alias --alias-name alias/sim2real-audit-1` with no --key-arn.
   Emulator: HTTP 400 ValidationException 'KeyArn is required: an alias cannot be created without a key'.
   AWS: HTTP 200, {"Alias":{"AliasName":"alias/sim2real-audit-1"}}.
2. With the guard removed, re-replay the five checks in trace_ids to judge the audit records themselves (readOnly flags, errorCode without errorMessage, requestParameters/responseElements, wrappedKeyBlock redaction, resources naming the wrapping key).
