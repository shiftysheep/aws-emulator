Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms.sign-verify-ed25519-raw-and-prehash
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms.sign-verify-ed25519-raw-and-prehash|_err#28|AssertionError|raise AssertionError(f"expected a ClientError, but the call succeeded and returned {result!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: 2d69199d3d4668643cf7796be21fe6d1f02eb13b

# KMS Sign accepts MessageType=RAW with SigningAlgorithm=ED25519_PH_SHA_512 and returns a 200 signature instead of refusing it

> _Note: this issue was identified against the code base at commit `2d69199d3d4668643cf7796be21fe6d1f02eb13b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Sign

## Description
One net-new root cause in the kms Sign MessageType/SigningAlgorithm cross-check.

Cause 1 of 1: Sign does not refuse the pairing MessageType=RAW with SigningAlgorithm=ED25519_PH_SHA_512 on an ECC_NIST_EDWARDS25519 key.

AWS: Smithy (services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): Sign input carries MessageType (enum MessageType: RAW | DIGEST | EXTERNAL_MU | PRE_HASH) and the required SigningAlgorithm (enum SigningAlgorithmSpec, which includes ED25519_SHA_512 and ED25519_PH_SHA_512); the two members are cross-checked against each other, not validated in isolation. The recorded behavior for an Ed25519 key is that each of the two Ed25519 algorithms takes exactly ONE MessageType and refuses the other one with HTTP 400, error code ValidationException and the message "Message type <MessageType> is incompatible with algorithm <SigningAlgorithm>." — the fixed text is "Message type ", " is incompatible with algorithm " and the trailing period, and the two variable parts are the MessageType and the SigningAlgorithm exactly as the REQUEST named them. So Sign(MessageType=DIGEST, SigningAlgorithm=ED25519_SHA_512) is refused with "Message type DIGEST is incompatible with algorithm ED25519_SHA_512." (the emulator already does this correctly), and symmetrically Sign(MessageType=RAW, SigningAlgorithm=ED25519_PH_SHA_512) is refused with "Message type RAW is incompatible with algorithm ED25519_PH_SHA_512.". Note for the fixer: this model snapshot's PROSE for SignRequest.MessageType says "The ED25519_PH_SHA_512 signing algorithm accepts MessageType:RAW for a full message and MessageType:PRE_HASH for the 64-byte SHA-512 digest" — that prose is what the emulator was built from, but the recorded service behavior this suite replays refuses RAW for ED25519_PH_SHA_512, and the recording is the requirement here. The DIGEST form for ED25519_PH_SHA_512 IS accepted (the check signs and verifies with it successfully), so only the RAW pairing needs to be refused; do not widen the fix into the DIGEST or PRE_HASH paths.

Emulator: answers HTTP 200 with a full SignResponse — KeyId (the key ARN), a 64-byte Signature and SigningAlgorithm ED25519_PH_SHA_512 — i.e. it signs the full message under HashEdDSA instead of refusing the request. The cross-check itself exists in services/service-com-amazonaws-kms-trentservice/src/ops/sign.rs (the signs_message_type / incompatible_message_type_message branch), but the compatibility table it consults lists RAW as an accepted MessageType for ED25519_PH_SHA_512.

Why: a client probing which MessageType an Ed25519 pre-hash key accepts is told RAW is legal and is handed a signature; code written against the emulator sends MessageType=RAW with ED25519_PH_SHA_512 and breaks with a 400 ValidationException the first time it runs against real KMS. Worse, the emulator's own negative-path test of the pairing rule never fires, so an application that relies on KMS to catch the mis-paired message type ships with that check unexercised.

Fix: the Sign handler's MessageType/SigningAlgorithm compatibility table — the set of MessageType values ED25519_PH_SHA_512 accepts must not contain RAW, so the existing refusal branch (ValidationException with the shared "Message type ... is incompatible with algorithm ..." wording) fires for that pairing. The same table is shared with Verify, so keep the two consistent.

Traces: behavioral check kms.sign-verify-ed25519-raw-and-prehash (service heading `### kms`), which fails at the second of the two cross-check assertions after the key creation, GetPublicKey, both Sign calls, both Verify calls, the tampered-digest KMSInvalidSignatureException and the DIGEST/ED25519_SHA_512 refusal all passed. File/line citations: services/service-com-amazonaws-kms-trentservice/src/ops/sign.rs lines 429-447 (the refusal branch) and services/service-com-amazonaws-kms-trentservice/src/state/signatures.rs lines 91-106 (signed_message_types, which returns [RAW, DIGEST, PRE_HASH] for ED25519_PH_SHA_512).

## Evidence
Check kms.sign-verify-ed25519-raw-and-prehash, verdict mismatch.

Expected (AWS): the call
  kms.sign(KeyId=<ECC_NIST_EDWARDS25519 SIGN_VERIFY key>, Message=<full message>, MessageType='RAW', SigningAlgorithm='ED25519_PH_SHA_512')
is refused with HTTP 400, Error.Code 'ValidationException' and Error.Message 'Message type RAW is incompatible with algorithm ED25519_PH_SHA_512.' — fixed text plus the request's own MessageType ('RAW') and SigningAlgorithm ('ED25519_PH_SHA_512').

Actual (emulator): HTTP 200 and a signature. The replay reports:
  AssertionError: expected a ClientError, but the call succeeded and returned {'KeyId': 'arn:aws:kms:<region>:<account>:key/<key-id>', 'Signature': b'<64 bytes>', 'SigningAlgorithm': 'ED25519_PH_SHA_512', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
(the ARN, key id, signature bytes, request id and date in the replay output are per-run values, not part of the requirement.)

The symmetric case in the same check passes: kms.sign(..., Message=<sha512 digest>, MessageType='DIGEST', SigningAlgorithm='ED25519_SHA_512') is correctly refused with ValidationException 'Message type DIGEST is incompatible with algorithm ED25519_SHA_512.', so only one direction of the pairing rule is missing.

Model facts used (smithy_query, services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): Sign input {KeyId required, Message required (PlaintextType, blob, len 1..4096, sensitive), MessageType (enum MessageType: RAW|DIGEST|EXTERNAL_MU|PRE_HASH), SigningAlgorithm required (enum SigningAlgorithmSpec incl. ED25519_SHA_512, ED25519_PH_SHA_512), GrantTokens, DryRun}; Sign output {KeyId, Signature, SigningAlgorithm}; modeled errors include InvalidKeyUsageException (400), DisabledException (409), KMSInvalidStateException (409), NotFoundException (404). doc(SignRequest.MessageType) states the Ed25519 pairing rules in prose (see the note in the description about the prose/recording conflict).

No open issue covers this: the nearest kms issues — 20261218T221715Z-kms-accepts-eight-request-classes-aws-refuses-and.md (CreateAlias/CreateKey/ListRetirableGrants/ListAliases accept-vs-refuse), 20261030T064057Z-kms-5-net-new-root-causes-decrypt-s.md and 20261209T161030Z-kms-validation-messages-mis-render-the-offending-value.md — name neither Sign nor the MessageType/SigningAlgorithm cross-check, and the replay report did not mark this check as owned or already filed.

## Steps to Reproduce
1. kms:CreateKey(KeyUsage='SIGN_VERIFY', KeySpec='ECC_NIST_EDWARDS25519') and take KeyMetadata.KeyId.
2. kms:Sign(KeyId=<that key>, Message=b'message to sign', MessageType='RAW', SigningAlgorithm='ED25519_PH_SHA_512').
   Observed: HTTP 200 with KeyId, a 64-byte Signature and SigningAlgorithm 'ED25519_PH_SHA_512'.
   Expected: HTTP 400, Error.Code 'ValidationException', Error.Message 'Message type RAW is incompatible with algorithm ED25519_PH_SHA_512.'
3. For contrast, kms:Sign(KeyId=<that key>, Message=sha512(b'message to sign'), MessageType='DIGEST', SigningAlgorithm='ED25519_SHA_512') — already refused correctly with ValidationException 'Message type DIGEST is incompatible with algorithm ED25519_SHA_512.'
4. Confirm the accepted pairings still work after the fix: Sign/Verify with (MessageType='RAW', ED25519_SHA_512) and with (MessageType='DIGEST', ED25519_PH_SHA_512), and a one-bit-tampered digest must still raise KMSInvalidSignatureException.
Re-replay: kms.sign-verify-ed25519-raw-and-prehash.
