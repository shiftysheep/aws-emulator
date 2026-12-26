Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected|run#16|AssertionError|assert message == "The specified CloudFront public key does not exist.", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 13c45ef7bba9ac3610331366f30972021c096b60

# CloudFront GetPublicKey's NoSuchPublicKey message is "Id format is invalid" instead of AWS's "The specified CloudFront public key does not exist."

> _Note: this issue was identified against the code base at commit `13c45ef7bba9ac3610331366f30972021c096b60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPublicKey

## Description
Cause 1 of 1: GetPublicKey, called with the Id of an existing resource of a DIFFERENT CloudFront resource type (a key group), is refused with the correct error code but the wrong error message.

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31): GetPublicKey input is a single required @httpLabel member `Id` targeting `string` with NO length or pattern constraint, and the operation's only modelled client errors are AccessDenied (403) and NoSuchPublicKey (404), http GET /2020-05-31/public-key/{Id}. Because `Id` carries no format constraint, an id that is well-formed but names another resource type is NOT a format error: CloudFront resolves it in the public-key namespace, does not find it there, and answers 404 NoSuchPublicKey with the fixed sentence "The specified CloudFront public key does not exist." That sentence is entirely fixed text — it interpolates nothing from the request, so it is identical for every unresolved Id (recorded behavior confirms this exact wording for a key-group id passed to GetPublicKey).

Emulator: the error code is right (NoSuchPublicKey) but the message is 'Id format is invalid' — a format-validation sentence, not the resource-not-found sentence. The emulator is evidently gating GetPublicKey on an id-shape check and building the message from that check rather than from the public-key lookup miss. The positive control in the same check passes (GetPublicKey resolves its own Id), so this is specifically the refusal path's message.

Why: a client that surfaces or matches on the service message sees a request-formatting complaint for what is really a missing resource, so operator-facing output and any message-based branching (log triage, retry/create-on-missing logic, test assertions pinned to AWS's documented sentence) is wrong even though the code matches. It also mis-teaches that CloudFront validates id syntax per resource type, when in fact ids of different resource types are simply not interchangeable across namespaces.

Fix: the GetPublicKey handler's not-found path in the CloudFront service crate — the NoSuchPublicKey error must be constructed with AWS's fixed message "The specified CloudFront public key does not exist." when the Id does not resolve in the public-key store, instead of falling through an id-format precondition that supplies its own sentence. Keep the 404 status and NoSuchPublicKey code as they are.

Traces: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected — creates a public key and a key group, confirms GetPublicKey resolves the public key's own Id, then calls GetPublicKey with the key-group Id; the code assertion (NoSuchPublicKey) passes and the message assertion fails.

## Evidence
Failing check: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected [mismatch]

    assert message == "The specified CloudFront public key does not exist.", (
    AssertionError: expected AWS's exact not-found message for a key-group id, got 'Id format is invalid'

Expected (AWS): HTTP 404, Error.Code = "NoSuchPublicKey", Error.Message = "The specified CloudFront public key does not exist." (fixed text in full; no variable parts).
Actual (emulator): Error.Code = "NoSuchPublicKey" (correct), Error.Message = "Id format is invalid".

The check's preceding assertions pass, so the divergence is isolated to the refusal message: GetPublicKey(Id=<public key's own Id>) returns that key (positive control), and the cross-type call is refused with the right code.

## Steps to Reproduce
1. cf = client("cloudfront")
2. cf.create_public_key(PublicKeyConfig={CallerReference: <name>, Name: <name>, EncodedKey: <RSA public key PEM>}) -> key_id = PublicKey.Id
3. cf.create_key_group(KeyGroupConfig={Name: <name>, Items: [key_id]}) -> group_id = KeyGroup.Id (assert group_id != key_id)
4. cf.get_public_key(Id=key_id) succeeds and returns PublicKey.Id == key_id (positive control)
5. cf.get_public_key(Id=group_id) -> inspect the ClientError: Error.Code is NoSuchPublicKey as expected, but Error.Message is 'Id format is invalid' rather than AWS's 'The specified CloudFront public key does not exist.'
