Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-response-headers-policy-custom-header-name-256-accepted-257-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-response-headers-policy-custom-header-name-256-accepted-257-refused cloudfront-response-headers-policy-custom-header-value-1783-accepted-1784-refused response-headers-policy-remove-header-count-bound cloudfront-legacy-query-string-cache-key-name-129-refused cloudfront-legacy-query-string-cache-keys-ten-accepted-eleven-refused cloudfront-get-public-key-wrong-resource-type-id-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateResponseHeadersPolicy|4xx->2xx|$.ErrorResponse
Issue-Key: cloudfront|CreateResponseHeadersPolicy|4xx->2xx|status
Issue-Key: cloudfront|CreateResponseHeadersPolicy|2xx->4xx|$.ResponseHeadersPolicy
Issue-Key: cloudfront|CreateResponseHeadersPolicy|2xx->4xx|$headers.etag
Issue-Key: cloudfront|CreateResponseHeadersPolicy|2xx->4xx|$headers.location
Issue-Key: cloudfront|CreateResponseHeadersPolicy|2xx->4xx|status
Issue-Key: cloudfront|CreateDistributionWithTags|4xx->2xx|$.ErrorResponse
Issue-Key: cloudfront|CreateDistributionWithTags|4xx->2xx|status
Issue-Key: cloudfront|CreateDistributionWithTags|2xx->4xx|$.Distribution
Issue-Key: cloudfront|CreateDistributionWithTags|2xx->4xx|$headers.etag
Issue-Key: cloudfront|CreateDistributionWithTags|2xx->4xx|$headers.location
Issue-Key: cloudfront|CreateDistributionWithTags|2xx->4xx|status
Issue-Key: cloudfront|CreateDistributionWithTags|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|UpdateDistribution|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|GetPublicKey|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# CloudFront refusals: unenforced input bounds and non-AWS refusal messages

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResponseHeadersPolicy

## Description
Seven causes, one shared fault: the CloudFront emulator's input validation does not reproduce AWS's refusals. Some over-limit configurations are ACCEPTED with a 2xx where AWS refuses them with 400 InvalidArgument (and the accepted-but-invalid resource then poisons the next step with a 409), and the refusals it does produce carry the Smithy error shape's DOC sentence as the Message instead of the sentence AWS actually puts on the wire for that error class.

Related open issues that do NOT carry these replay keys: 20261022T025800Z-cloudfront-createdistribution-accepts-configurations-aws-rejects.md (CreateDistribution, not CreateDistributionWithTags/UpdateDistribution/CreateResponseHeadersPolicy), 20261228T130903Z-cloudfront-2-net-new-refusal-wording-causes-associatealias.md and 20261208T143102Z-cloudfront-reopens-field-level-encryption-forwarding-flag-profile.md (the FLE-profile 'Id format is invalid' key, not GetPublicKey's). The replay reports no owner for any of the seven clusters below.

Cause 1 of 7: CreateResponseHeadersPolicy accepts a custom header name/value and a RemoveHeaders count beyond AWS's bounds.
AWS: 400 with Error.Type 'Sender', Error.Code 'InvalidArgument' and the message 'The parameter CustomHeaders contains <header name> that is too big.' - the fixed text is 'The parameter CustomHeaders contains ' ... ' that is too big.' and the variable part is the offending header name taken from the request; the over-count RemoveHeaders variant is refused in the same 400 class (Smithy: CreateResponseHeadersPolicy errors InvalidArgument 400, TooManyCustomHeadersInResponseHeadersPolicy 400 'The number of custom headers in the response headers policy exceeds the maximum', TooManyRemoveHeadersInResponseHeadersPolicy 400). The corpus brackets the limits: the 256-char name, the 1783-char value and the at-limit remove-header count are accepted, 257/1784/over-count are refused.
Emulator: answers 201 Created and no ErrorResponse body at all - the policy is created with the over-limit header.
Why: a client that relies on AWS rejecting an oversize response header never sees the refusal, stores a policy AWS would never have created, and its negative-path handling is never exercised; the emulator's limits silently differ from the service quotas.
Fix: CreateResponseHeadersPolicy's input validation (custom-header name/value length bounds and the RemoveHeadersConfig count bound) before the policy is written to cloudfront state.
Traces: cloudfront-response-headers-policy-custom-header-name-256-accepted-257-refused#task#1 (3 affected steps, incl. cloudfront-response-headers-policy-custom-header-value-1783-accepted-1784-refused#task#1 and response-headers-policy-remove-header-count-bound#task#1).

Cause 2 of 7: the policy the unenforced bound created then makes the following create collide with 409.
AWS: the over-limit create having been refused, the next CreateResponseHeadersPolicy in the fixture - the at-limit, valid one, carrying the same policy Name - succeeds with 201, an ETag, a Location and the ResponseHeadersPolicy body.
Emulator: 409 (ResponseHeadersPolicyAlreadyExists, Smithy: CreateResponseHeadersPolicy error ResponseHeadersPolicyAlreadyExists 409) with no ResponseHeadersPolicy body, no ETag and no Location, because the request cause 1 should have rejected already occupies that Name.
Why: the unenforced bound does not just lose one refusal, it corrupts state and turns a VALID subsequent create into a conflict, so the boundary-accepted case cannot be tested at all.
Fix: downstream of cause 1 - no separate fix is expected once the over-limit create is refused, but it must be re-replayed to confirm the state is no longer polluted.
Traces: cloudfront-response-headers-policy-custom-header-name-256-accepted-257-refused#task#2 (3 affected steps).

Cause 3 of 7: CreateDistributionWithTags accepts a QueryStringCacheKeys name longer than AWS allows.
AWS: 400 with Error.Type 'Sender', Error.Code 'InvalidArgument' and the fixed message 'The parameter QueryStringCacheKeys settings are invalid.' for a legacy ForwardedValues.QueryStringCacheKeys entry over the per-name length bound (the corpus brackets it at 128 accepted / 129 refused) (Smithy: CreateDistributionWithTags errors include InvalidArgument 400 and InvalidQueryStringParameters 400; QueryStringCacheKeys is the deprecated ForwardedValues cache-key list).
Emulator: 201 Created, no ErrorResponse - the distribution is created with the 129-character cache-key name. Note the SAME input is refused correctly on CreateDistribution in this corpus only as a separate, already-owned cluster; the tagged-create route validates nothing.
Why: the two create routes disagree, so a client that creates with tags bypasses a validation the untagged route applies, and an invalid legacy cache-key configuration reaches state.
Fix: CreateDistributionWithTags' input validation - run the same DistributionConfig validation as CreateDistribution (share the validator rather than duplicating it).
Traces: cloudfront-legacy-query-string-cache-key-name-129-refused#task#2.

Cause 4 of 7: the distribution cause 3 should have refused then makes the valid at-limit create conflict with 409.
AWS: 201 with the Distribution body, ETag and Location for the following create, which carries the same CallerReference and a 128-character (at-limit) cache-key name.
Emulator: 409 (DistributionAlreadyExists, Smithy: CreateDistributionWithTags error DistributionAlreadyExists 409) with no Distribution body, no ETag and no Location, because the request cause 3 accepted already consumed that CallerReference.
Why/Fix: downstream of cause 3, same reasoning as cause 2; re-replay to confirm.
Traces: cloudfront-legacy-query-string-cache-key-name-129-refused#task#3.

Cause 5 of 7: CreateDistributionWithTags' too-many-cache-keys refusal uses the model's doc sentence as its message.
AWS: 400 whose Error.Message is 'Your request contains more Querystring Parameters in Cache Key Settings than are allowed per CacheBehavior.' - a fixed sentence with no variable parts, for a ForwardedValues.QueryStringCacheKeys list over the per-cache-behavior count limit (the corpus brackets it at ten accepted / eleven refused). Smithy: TooManyQueryStringParameters, httpError 400, bound to CreateDistributionWithTags.
Emulator: the correct status and error code but the message 'Your request contains too many query string parameters.', which is verbatim the documentation string of the TooManyQueryStringParameters shape in the model - a doc sentence, not AWS's wire message for this refusal.
Why: the message is part of the contract clients log, match and assert on; serving the doc string means every negative-path assertion on AWS's wording fails and an operator reading the log cannot tell WHICH quota was hit (the per-CacheBehavior cache-key-settings limit).
Fix: the error-message construction for the CloudFront TooManyQueryStringParameters refusal (the distribution-config validator), which must carry AWS's sentence rather than the Smithy doc text.
Traces: cloudfront-legacy-query-string-cache-keys-ten-accepted-eleven-refused#task#1.

Cause 6 of 7: UpdateDistribution serves the same doc-string message for the same refusal.
AWS: 400 with Error.Message 'Your request contains more Querystring Parameters in Cache Key Settings than are allowed per CacheBehavior.' (Smithy: UpdateDistribution also binds TooManyQueryStringParameters 400).
Emulator: the same 'Your request contains too many query string parameters.' doc sentence.
Why/Fix: as cause 5, on the update path - the pair shows the wrong text lives in one shared message source, not in a single handler.
Traces: cloudfront-legacy-query-string-cache-keys-ten-accepted-eleven-refused#task#4.

Cause 7 of 7: GetPublicKey reports a MALFORMED id as a missing key instead of a bad id.
AWS: 404 for an Id that is not a public-key id at all (the fixture passes an id of another resource type) whose Error.Message is the fixed sentence 'Id format is invalid' - AWS distinguishes a syntactically invalid identifier from a well-formed one that does not exist (Smithy: GetPublicKey errors NoSuchPublicKey 404 'The specified public key doesn't exist', http {GET, /2020-05-31/public-key/{Id}, 200}).
Emulator: the right status and code but the message 'The specified CloudFront public key does not exist.', i.e. it treats every unmatched id as absent and never produces the malformed-id wording.
Why: a client cannot tell a typo/wrong-resource-type id from a deleted key, so retry-vs-fail-fast logic and error-mapping tests take the wrong branch. The same malformed-id-vs-missing confusion is recorded for the field-level-encryption profile route in open issue 20261208T143102Z-cloudfront-reopens-field-level-encryption-forwarding-flag-profile.md, which does not carry this GetPublicKey key.
Fix: GetPublicKey's id handling - validate the Id's form before the state lookup and emit the invalid-id message for a malformed id.
Traces: cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3.

The specific header names, the 'nnn...' cache-key names, the ids and the policy/distribution names quoted here come from the recorded requests and fill the variable slots of the messages; the requirements are the bounds, the status/code pairs and the fixed message text described above.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200; 1942 steps, 1859 passed, 61 mismatched, score 95.7%). Seven unowned mismatch clusters (stub_path empty, owned_by empty on all seven):
1. CreateResponseHeadersPolicy 400->201 - cloudfront-response-headers-policy-custom-header-name-256-accepted-257-refused#task#1: 'status: expected 400, got 201' and '$.ErrorResponse: missing (expected {Error: {Type: Sender, Code: InvalidArgument, Message: "The parameter CustomHeaders contains X-Long-hhhh... that is too big."}, RequestId: <shaped-not-asserted>}, got None)' (3 affected steps).
2. CreateResponseHeadersPolicy 201->409 - same fixture #task#2: '$.ResponseHeadersPolicy: missing', '$headers.etag: missing', '$headers.location: missing' (3 affected steps).
3. CreateDistributionWithTags 400->201 - cloudfront-legacy-query-string-cache-key-name-129-refused#task#2: expected {Error: {Type: Sender, Code: InvalidArgument, Message: 'The parameter QueryStringCacheKeys settings are invalid.'}}, got a 201 with no ErrorResponse.
4. CreateDistributionWithTags 201->409 - same fixture #task#3: '$.Distribution: missing', '$headers.etag/location: missing', status 409.
5. CreateDistributionWithTags 400->400 - cloudfront-legacy-query-string-cache-keys-ten-accepted-eleven-refused#task#1: $.ErrorResponse.Error.Message value_mismatch, expected 'Your request contains more Querystring Parameters in Cache Key Settings than are allowed per CacheBehavior.', got 'Your request contains too many query string parameters.' (= the Smithy doc text of TooManyQueryStringParameters).
6. UpdateDistribution 400->400 - same fixture #task#4: identical expected/actual message pair.
7. GetPublicKey 404->404 - cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3: $.ErrorResponse.Error.Message value_mismatch, expected 'Id format is invalid', got 'The specified CloudFront public key does not exist.'

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cloudfront-response-headers-policy-custom-header-name-256-accepted-257-refused, step task#1 - POST /2020-05-31/response-headers-policy with a 257-character custom header name: the emulator answers 201 instead of 400 InvalidArgument 'The parameter CustomHeaders contains <header> that is too big.'. Step task#2 then re-creates the policy at the 256-character bound with the same Name and is answered 409 instead of 201.
3. cloudfront-legacy-query-string-cache-key-name-129-refused#task#2 - POST /2020-05-31/distribution?WithTags with a 129-character ForwardedValues.QueryStringCacheKeys name: answered 201 instead of 400 InvalidArgument 'The parameter QueryStringCacheKeys settings are invalid.'; #task#3 then collides 409 on the same CallerReference.
4. cloudfront-legacy-query-string-cache-keys-ten-accepted-eleven-refused#task#1 (CreateDistributionWithTags) and #task#4 (PUT /2020-05-31/distribution/<id>/config) with eleven QueryStringCacheKeys: the 400 carries the Smithy doc sentence instead of AWS's per-CacheBehavior cache-key-settings sentence.
5. cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3 - GET /2020-05-31/public-key/<id of another resource type>: the 404 message is the not-found sentence instead of 'Id format is invalid'.
