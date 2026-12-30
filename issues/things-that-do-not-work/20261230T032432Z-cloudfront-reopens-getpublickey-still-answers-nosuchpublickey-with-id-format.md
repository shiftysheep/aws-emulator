Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected|run#16|AssertionError|assert message == "The specified CloudFront public key does not exist.", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 50259ecb41579669d9f749649fa38e23c2651277

# REOPENS: GetPublicKey still answers NoSuchPublicKey with 'Id format is invalid' instead of AWS's fixed not-found message

> _Note: this issue was identified against the code base at commit `50259ecb41579669d9f749649fa38e23c2651277`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPublicKey

## Description
REOPENS 20261228T205610Z-cloudfront-getpublickey-rejects-a-well-formed-non-public-key.md: its fix left the call refused. That issue is marked fixed, but the same check still fails on the same refusal with the identical message, so the not-found path of GetPublicKey is unchanged. This is not a new defect.

Cause 1 of 1: GetPublicKey, given a syntactically valid CloudFront resource id that belongs to a DIFFERENT resource type (a key-group id minted by CreateKeyGroup in the same run), returns the correct error code but the wrong error message. Failing check: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected.

AWS: Smithy (com.amazonaws.cloudfront#GetPublicKey) binds GET /2020-05-31/public-key/{Id} with exactly two modeled errors — AccessDenied (errorKind client, httpError 403) and NoSuchPublicKey (errorKind client, httpError 404, documented 'The specified public key doesn't exist.'). No format-validation error is modeled on this operation at all, and CloudFront's resource-id namespaces are not interchangeable across resource types: a key-group id is simply not a public key, so the lookup MISSES. AWS answers HTTP 404 with Error.Code 'NoSuchPublicKey' and Error.Message 'The specified CloudFront public key does not exist.' — that message is ENTIRELY fixed text for this error class; it interpolates nothing from the request or from state (not the Id, not the resource type), so no part of it is a per-run value.

Emulator: the replay shows the emulator does return Error.Code 'NoSuchPublicKey' (the code assertion passes) but with Error.Message 'Id format is invalid'. The positive control in the same check — GetPublicKey on the Id that CreatePublicKey just returned — succeeds and round-trips its own Id, so this is not 'GetPublicKey refuses everything'; it is specifically the not-found path for an id that does not match the emulator's public-key id shape. Hypothesis (stated by neither the model nor the recording): the handler pattern-checks the Id against a public-key-id shape before looking it up, and reuses the NoSuchPublicKey code while emitting its format-validation message instead of the not-found message.

Why: a client that distinguishes AWS failure modes by message, logs it, or surfaces it to an operator is told its input was syntactically malformed when the id was well formed and merely named another resource type. The two conditions call for opposite remediation (fix the string vs. pass the right resource's id), so the operator is pointed at the wrong fix, and tooling asserting on AWS's documented wording does not match. The error message is part of the error contract.

Fix: the GetPublicKey handler in the cloudfront service crate — its Id-validation/lookup path. A non-matching or cross-resource-type Id must fall through to the ordinary not-found result instead of short-circuiting as a format error, and the NoSuchPublicKey response must carry AWS's fixed message with HTTP status 404. Audit the sibling get-by-id operations (GetKeyGroup, GetOriginAccessControl, GetCloudFrontOriginAccessIdentity) for the same reused 'Id format is invalid' text, since the previous fix did not take.

Traces: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected.

## Evidence
Check cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected, assertion at check_cloudfront_op_contract_get_public_key_wrong_resource_type_id_rejected.py line 42:

  assert message == "The specified CloudFront public key does not exist.", (
  AssertionError: expected AWS's exact not-found message for a key-group id, got 'Id format is invalid'

Expected (AWS): HTTP 404; Error.Code = 'NoSuchPublicKey'; Error.Message = 'The specified CloudFront public key does not exist.' — wholly fixed text, no request- or state-derived parts.
Actual (emulator): Error.Code = 'NoSuchPublicKey' (correct); Error.Message = 'Id format is invalid' (diverges).

Positive control in the same check PASSED: cf.get_public_key(Id=<Id returned by CreatePublicKey>) resolved and echoed its own Id, so the operation is not failing wholesale and the divergence is isolated to the miss path.

Smithy (com.amazonaws.cloudfront#GetPublicKey): input {Id: string, httpLabel, required}; http GET /2020-05-31/public-key/{Id}, success 200; errors = AccessDenied (client, httpError 403), NoSuchPublicKey (client, httpError 404). No malformed-id error is modeled.

Prior filing: 20261228T205610Z-cloudfront-getpublickey-rejects-a-well-formed-non-public-key.md (status fixed) carries Issue-Trace-Ids cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected and the identical observed message, so the behavior is unchanged since it was closed.

## Steps to Reproduce
1. cloudfront.create_public_key(PublicKeyConfig={CallerReference, Name, EncodedKey: <PEM RSA 2048 public key>}) -> note PublicKey.Id (KEY_ID).
2. cloudfront.create_key_group(KeyGroupConfig={Name, Items: [KEY_ID]}) -> note KeyGroup.Id (GROUP_ID); assert GROUP_ID != KEY_ID.
3. cloudfront.get_public_key(Id=KEY_ID) -> succeeds, PublicKey.Id == KEY_ID (positive control).
4. cloudfront.get_public_key(Id=GROUP_ID) -> inspect the ClientError.
   Expected: HTTP 404, Error.Code 'NoSuchPublicKey', Error.Message 'The specified CloudFront public key does not exist.'
   Observed: Error.Code 'NoSuchPublicKey', Error.Message 'Id format is invalid'.
