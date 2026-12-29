Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected|run#16|AssertionError|assert message == "The specified CloudFront public key does not exist.", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 636420932b62908ba2ea8bbca1cdb8d7a44c185b

# GetPublicKey rejects a well-formed non-public-key id with the wrong NoSuchPublicKey message ('Id format is invalid')

> _Note: this issue was identified against the code base at commit `636420932b62908ba2ea8bbca1cdb8d7a44c185b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPublicKey

## Description
Cause 1 of 1: GetPublicKey, given a syntactically valid CloudFront resource id that belongs to a DIFFERENT resource type (a key-group id from CreateKeyGroup), returns the right error code but the wrong error message. Failing check: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected.

AWS: Smithy (com.amazonaws.cloudfront#GetPublicKey) models exactly two errors, AccessDenied (403) and NoSuchPublicKey (404) — httpError 404, errorKind client, documented '<p>The specified public key doesn't exist.</p>'. There is no modeled error for a malformed/ill-typed id on this operation, and CloudFront's resource-id namespaces are not interchangeable across resource types: a key-group id is simply not a public key, so the lookup MISSES. AWS answers 404 NoSuchPublicKey with the fixed message text 'The specified CloudFront public key does not exist.' That message is entirely fixed text for this error class — it interpolates nothing from the request (not the Id, not the resource type), so there is no per-run value in it.

Emulator: the replay shows the emulator does return error code NoSuchPublicKey (the code assertion passed), but with the message 'Id format is invalid'. The check's positive control in the same run — GetPublicKey on the id CreatePublicKey just returned — succeeds and round-trips its own Id, so this is not 'GetPublicKey rejects everything'; it is specifically the not-found path for an id that does not match the emulator's public-key id shape/namespace. Hypothesis (not stated by the model or the recording): the handler validates the Id's format against a public-key-id pattern before looking it up, and reuses the NoSuchPublicKey code while emitting a format-validation message instead of the not-found message.

Why: a client that distinguishes AWS failure modes by message, logs the message, or surfaces it to an operator is told its input was syntactically malformed when in fact the id was well formed and merely names another resource type. The two conditions call for different remediation (fix the string vs. pass the right resource's id), so the operator is pointed at the wrong fix. Message text is part of the error contract, and tools that assert on AWS's documented wording (and the fixtures recorded against real AWS) do not match.

Fix: the GetPublicKey handler in the cloudfront service crate — specifically its Id-validation/lookup path. A non-matching or cross-resource-type Id must fall through to the ordinary not-found result rather than short-circuit as a format error, and the NoSuchPublicKey response must carry AWS's fixed message 'The specified CloudFront public key does not exist.' with HTTP status 404. Audit the sibling get-by-id operations (GetKeyGroup, GetPublicKey, GetOriginAccessControl) for the same reused 'Id format is invalid' message.

Traces: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected.

## Evidence
Check cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected, assertion at check_cloudfront_op_contract_get_public_key_wrong_resource_type_id_rejected.py line 42:

  assert message == "The specified CloudFront public key does not exist."
  AssertionError: expected AWS's exact not-found message for a key-group id, got 'Id format is invalid'

Expected (AWS): HTTP 404, Error.Code = 'NoSuchPublicKey', Error.Message = 'The specified CloudFront public key does not exist.' (fixed text, no request- or state-derived parts).
Actual (emulator): Error.Code = 'NoSuchPublicKey' (correct), Error.Message = 'Id format is invalid' (diverges).

Positive control in the same check passed: cf.get_public_key(Id=<id returned by CreatePublicKey>) resolved and echoed its own Id, so the operation is not failing wholesale.

Smithy: GetPublicKey errors = {AccessDenied 403, NoSuchPublicKey 404}; NoSuchPublicKey is a client error with httpError 404 and doc 'The specified public key doesn't exist.' No format-validation error is modeled for GetPublicKey.

## Steps to Reproduce
1. cloudfront.create_public_key(PublicKeyConfig={CallerReference, Name, EncodedKey: <PEM RSA public key>}) -> note PublicKey.Id (call it KEY_ID).
2. cloudfront.create_key_group(KeyGroupConfig={Name, Items: [KEY_ID]}) -> note KeyGroup.Id (call it GROUP_ID); assert GROUP_ID != KEY_ID.
3. cloudfront.get_public_key(Id=KEY_ID) -> succeeds, PublicKey.Id == KEY_ID (positive control).
4. cloudfront.get_public_key(Id=GROUP_ID) -> observe the ClientError.
   Expected: HTTP 404, Code 'NoSuchPublicKey', Message 'The specified CloudFront public key does not exist.'
   Observed: Code 'NoSuchPublicKey', Message 'Id format is invalid'.
