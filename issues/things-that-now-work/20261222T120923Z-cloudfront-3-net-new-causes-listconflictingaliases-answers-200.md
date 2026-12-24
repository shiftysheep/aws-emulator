Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.list-conflicting-aliases-nonexistent-distribution-rejected cloudfront.op-contract-listConflictingAliases cloudfront.managed-cache-policy-amplify-family-settings cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.list-conflicting-aliases-nonexistent-distribution-rejected|_error_code_and_message#7|AssertionError|raise AssertionError(f"expected a rejection, but the call SUCCEEDED and returned {result!r}")
Issue-Key: cloudfront.op-contract-listConflictingAliases|_error#7|AssertionError|raise AssertionError(f"expected a rejection, but the call SUCCEEDED and returned {result!r}")
Issue-Key: cloudfront.managed-cache-policy-amplify-family-settings|run#7|AssertionError|assert headers == expected["headers"], (
Issue-Key: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected|run#16|AssertionError|assert message == "The specified CloudFront public key does not exist.", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 8a1c15c9cde1784b7aaf966db361296546f33855

# cloudfront: 3 net-new causes — ListConflictingAliases answers 200 for an alias the caller does not control, managed Amplify cache policies report lowercased cache-key headers, and GetPublicKey's NoSuchPublicKey message is emulator-worded

> _Note: this issue was identified against the code base at commit `8a1c15c9cde1784b7aaf966db361296546f33855`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConflictingAliases, GetCachePolicy, GetPublicKey

## Description
Three independent CloudFront control-plane defects, found by replaying the behavioral suite against this checkout. Each cause is numbered and carries its own failing check ids; all three must be closed before this issue is submitted.

Cause 1 of 3 — ListConflictingAliases answers HTTP 200 with an empty ConflictingAliasesList for an alias the caller has proven no control of, instead of refusing it. Failing checks: cloudfront.list-conflicting-aliases-nonexistent-distribution-rejected, cloudfront.op-contract-listConflictingAliases.
AWS: conflicts may only be listed for an alias the caller controls — an alias that no certificate attached to the named distribution (and no distribution of the caller's account) covers is refused with HTTP 400 and a REST-XML ErrorResponse whose Error.Code is 'InvalidArgument' and whose Error.Message is the fixed sentence 'The parameter CNAME contains one or more parameters that are not valid.' (that whole sentence is fixed text for this error class; it interpolates nothing from the request, so there is no per-run variable part). Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31): ListConflictingAliases input DistributionId -> distributionIdString @required @httpQuery, Alias -> aliasString @required @httpQuery @length max 253; bound errors InvalidArgument (client, httpError 400) and NoSuchDistribution (client, httpError 404); http GET /2020-05-31/conflicting-alias with success code 200.
Emulator: the call succeeds. Both checks recorded HTTP 200 with body {'ConflictingAliasesList': {'MaxItems': 100, 'Quantity': 0}} for a well-formed, freshly generated alias (<unique>.example.com) against a distribution the check itself just created and whose configuration names no certificate covering that alias. The unknown-DistributionId leg (NoSuchDistribution) passes, so only the alias-coverage refusal is missing.
Why: a client probing whether a domain may be associated reads 200 + Quantity 0 as 'this alias is unclaimed and safe to associate', and proceeds to AssociateAlias/CreateDistributionTenant with a value AWS would have refused up front; the SDK error path for InvalidArgument is never exercised.
Related but not the same as open issue 20261222T070413Z-cloudfront-listconflictingaliases-accepts-an-invalid-alias-and-answers.md, which covers SYNTAX validation of a malformed Alias. These checks pass a syntactically valid alias; the missing check is the caller's control/coverage of the alias, which AWS refuses with the same code and message. Fixing only the syntax check leaves these two checks failing.
Fix: the ListConflictingAliases handler in the cloudfront service crate — after resolving DistributionId, verify the requested alias is covered by a certificate/alias the caller owns and refuse with the service's standard REST-XML ErrorResponse (Code 'InvalidArgument', the fixed message above) at HTTP 400 instead of returning an empty success list.

Cause 2 of 3 — the managed cache-policy catalog reports cache-key header names lowercased. Failing check: cloudfront.managed-cache-policy-amplify-family-settings.
AWS: managed cache policies are a fixed catalog whose bodies are returned verbatim; the Amplify-family policies list their cache-key headers in canonical HTTP header casing. For Managed-Amplify (id 2e54312d-136d-493c-8eb9-b001f22f67d2) ParametersInCacheKeyAndForwardedToOrigin.HeadersConfig.Headers.Items is {'Authorization', 'CloudFront-Viewer-Country', 'Host'} (HeaderBehavior 'whitelist'), and the same canonical casing is used across the rest of the family (for example 'Accept', 'RSC', 'X-Amplify-Dpl'). Smithy: ParametersInCacheKeyAndForwardedToOrigin.HeadersConfig -> CachePolicyHeadersConfig {HeaderBehavior @required, Headers}; the model constrains no casing, so the header spellings are recorded/documented catalog behavior.
Emulator: GetCachePolicy(Id=2e54312d-136d-493c-8eb9-b001f22f67d2) returns the same three headers lowercased — frozenset({'host', 'authorization', 'cloudfront-viewer-country'}) where AWS returns frozenset({'Host', 'Authorization', 'CloudFront-Viewer-Country'}). The check fails at the very first family member, so the whole family is suspect (the ids and TTLs that were compared before this assertion matched).
Why: a client that compares a managed policy body to the documented catalog (or that copies a managed policy's Headers into a custom policy, or keys cache behavior on those names) sees values AWS never returns; header names are echoed back to callers verbatim, so a round-trip through the emulator silently rewrites them.
Fix: the managed cache-policy catalog/seed data and its projection in the cloudfront crate (GetCachePolicy, GetCachePolicyConfig and ListCachePolicies all read it) — store and serialize the catalog's header names in their canonical casing instead of normalizing them to lower case.

Cause 3 of 3 — GetPublicKey's NoSuchPublicKey refusal carries the emulator's own wording for an id of another resource type. Failing check: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected.
AWS: CloudFront resource-id namespaces are not interchangeable; GetPublicKey given a key-group id answers HTTP 404 NoSuchPublicKey with the message 'The specified CloudFront public key does not exist.' — that whole sentence is fixed text for this error class, with no variable part taken from the request. Smithy: GetPublicKey http GET /2020-05-31/public-key/{Id}, errors AccessDenied (403) and NoSuchPublicKey (client, httpError 404, doc 'The specified public key doesn't exist.').
Emulator: the error code is right (NoSuchPublicKey) but the message is 'Id format is invalid' — the emulator refuses the id on a format test of its own with its own wording rather than answering the not-found message AWS serves for an id it cannot resolve.
Why: clients and tooling match on refusal text (and users read it); 'Id format is invalid' tells a caller its argument is malformed when AWS says the resource does not exist, which points debugging at the wrong thing.
Fix: the GetPublicKey handler / its id-resolution path in the cloudfront crate — any Id that does not name an existing public key, including a well-formed id belonging to another resource type, must be answered with 404 NoSuchPublicKey and AWS's fixed message above.

## Evidence
Replayed against this checkout by the behavioral suite (simparity-behavioral-aws-v1).

Cause 1 — cloudfront.list-conflicting-aliases-nonexistent-distribution-rejected and cloudfront.op-contract-listConflictingAliases both end in:
  AssertionError: expected a rejection, but the call SUCCEEDED and returned {'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}, 'ConflictingAliasesList': {'MaxItems': 100, 'Quantity': 0}}
for cf.list_conflicting_aliases(DistributionId=<a distribution the check created>, Alias=<a freshly generated '<unique>.example.com'>).
Expected: ClientError with Error.Code == 'InvalidArgument' and Error.Message == 'The parameter CNAME contains one or more parameters that are not valid.' at HTTP 400. Fixed text: the entire message; variable parts: none.
The preceding leg — list_conflicting_aliases(DistributionId='EDFAKE0000001', ...) -> NoSuchDistribution 'The specified distribution does not exist.' — passes in both checks.

Cause 2 — cloudfront.managed-cache-policy-amplify-family-settings:
  AssertionError: Managed-Amplify: expected headers-in-cache-key frozenset({'Host', 'CloudFront-Viewer-Country', 'Authorization'}), got frozenset({'host', 'authorization', 'cloudfront-viewer-country'})
from GetCachePolicy(Id='2e54312d-136d-493c-8eb9-b001f22f67d2').CachePolicyConfig.ParametersInCacheKeyAndForwardedToOrigin.HeadersConfig. Only the casing diverges; the member set itself matches.

Cause 3 — cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected:
  AssertionError: expected AWS's exact not-found message for a key-group id, got 'Id format is invalid'
after CreatePublicKey + CreateKeyGroup, where GetPublicKey(Id=<the key-group id>) is expected to answer code 'NoSuchPublicKey' (it does) with message 'The specified CloudFront public key does not exist.' (it does not). The positive control GetPublicKey(Id=<the public key id>) succeeds.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay the behavioral suite.
2. Cause 1: create a distribution, then call ListConflictingAliases with that DistributionId and a freshly generated alias no certificate of the caller covers (for example '<unique>.example.com'). The emulator answers 200 with an empty ConflictingAliasesList; AWS answers 400 InvalidArgument 'The parameter CNAME contains one or more parameters that are not valid.'. Re-replay cloudfront.list-conflicting-aliases-nonexistent-distribution-rejected and cloudfront.op-contract-listConflictingAliases.
3. Cause 2: call GetCachePolicy(Id='2e54312d-136d-493c-8eb9-b001f22f67d2') (Managed-Amplify) and read ParametersInCacheKeyAndForwardedToOrigin.HeadersConfig.Headers.Items. The emulator returns lowercased names; AWS returns 'Authorization', 'CloudFront-Viewer-Country', 'Host'. Check the rest of the Amplify family the same way. Re-replay cloudfront.managed-cache-policy-amplify-family-settings.
4. Cause 3: CreatePublicKey, then CreateKeyGroup naming that key, then call GetPublicKey with the key-group id. The emulator answers NoSuchPublicKey with 'Id format is invalid'; AWS answers 404 NoSuchPublicKey with 'The specified CloudFront public key does not exist.'. Re-replay cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected.
