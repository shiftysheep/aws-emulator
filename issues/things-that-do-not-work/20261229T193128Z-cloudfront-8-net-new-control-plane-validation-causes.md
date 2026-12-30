Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.cache-tag-invalidation-completes-on-a-distribution-without-cache-tag-config cloudfront.cache-tag-invalidation-item-past-256-characters-rejected cloudfront.connection-group-viewer-fallback-without-anycast-ip-list-rejected cloudfront.origin-request-policy-all-except-cookies-without-names-rejected cloudfront.origin-request-policy-all-except-headers-without-names-rejected cloudfront.origin-request-policy-comment-over-128-characters-rejected cloudfront.response-headers-policy-comment-over-128-characters-rejected cloudfront.legacy-cookie-allowlist-name-bytes-over-limit-rejected cloudfront.legacy-query-string-cache-key-names-total-over-limit-rejected cloudfront.legacy-query-string-cache-key-over-128-characters-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateInvalidation|InvalidArgument
Issue-Key: cloudfront.cache-tag-invalidation-item-past-256-characters-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {got!r}")
Issue-Key: cloudfront.connection-group-viewer-fallback-without-anycast-ip-list-rejected|_refusal_of#9|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {answer!r}")
Issue-Key: cloudfront.origin-request-policy-all-except-cookies-without-names-rejected|_refused_create#11|AssertionError|raise AssertionError(f"expected a refusal, but the policy was created: {made['OriginRequestPolicy']!r}")
Issue-Key: cloudfront.origin-request-policy-all-except-headers-without-names-rejected|_refused_create#11|AssertionError|raise AssertionError(f"expected a refusal, but the policy was created: {made['OriginRequestPolicy']!r}")
Issue-Key: cloudfront.origin-request-policy-comment-over-128-characters-rejected|_refusal#16|AssertionError|raise AssertionError(f"the over-long comment was accepted: {answered!r}")
Issue-Key: cloudfront.response-headers-policy-comment-over-128-characters-rejected|_refused_with#15|AssertionError|raise AssertionError(f"a comment longer than {_BOUND} characters was accepted: {reply!r}")
Issue-Key: cloudfront.legacy-cookie-allowlist-name-bytes-over-limit-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: cloudfront.legacy-query-string-cache-key-names-total-over-limit-rejected|_error_of#7|AssertionError|raise AssertionError(f"expected a refusal; the call returned {reply!r}")
Issue-Key: cloudfront.legacy-query-string-cache-key-over-128-characters-rejected|_refused#7|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e44cf815bbfe87374e9078f60f42665f8d71ef77

# cloudfront: 8 net-new control-plane validation causes — cache-tag invalidation paths are judged by the wrong rule, ViewerFallback is accepted without an anycast list, allExcept policies accept empty name lists, and four length limits (Comment x2, cookie names, query-string keys) are unenforced

> _Note: this issue was identified against the code base at commit `e44cf815bbfe87374e9078f60f42665f8d71ef77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Eight independent request-validation causes in the CloudFront control plane. Every call below reached a real handler and was answered 2xx (or refused on the wrong rule), so these are validation defects, not missing operations.

Cause 1 of 8: a '#' cache-tag invalidation item is refused on a distribution that has no CacheTagConfig.
AWS: Smithy: CreateInvalidation (POST /2020-05-31/distribution/{DistributionId}/invalidation) models InvalidArgument (400) for a bad batch. Recorded behavior: a batch mixing a cache-tag item ('#<tag>') with an ordinary path ('/catalog/index.html') is ACCEPTED 201 on a distribution created without CacheTagConfig; the batch reads back unchanged from GetInvalidation and ListInvalidations and runs to Completed.
Emulator: the call is refused 400 InvalidArgument 'Your request contains one or more invalid invalidation paths.' — the emulator makes a '#' item legal only when the distribution declares a CacheTagConfig.
Why: tag-based invalidation cannot be issued at all on a distribution that has not opted into a cache-tag header, and a caller sees a path-validity error for a path AWS accepts.
Fix: CreateInvalidation's path validation — accept '#'-prefixed cache-tag items independently of the distribution's CacheTagConfig.
Traces: cloudfront.cache-tag-invalidation-completes-on-a-distribution-without-cache-tag-config

Cause 2 of 8: an invalidation item naming a cache tag longer than 256 characters is accepted.
AWS: Smithy: CreateInvalidation → InvalidArgument (400). Recorded behavior (documented at invalidation-by-tags): a tag of exactly 256 characters is accepted; one character more is refused 400 InvalidArgument with the fixed message 'Your request contains one or more invalid invalidation paths.', and no invalidation is recorded for the distribution.
Emulator: the 257-character item is accepted 201 and an Invalidation (Status InProgress) is created and listed.
Why: the per-tag length bound is unenforced, so a batch AWS rejects is recorded, and the distribution's invalidation list diverges from what a caller that handled the refusal expects.
Fix: CreateInvalidation's path validation — bound a cache-tag item at 256 characters and refuse with AWS's code and message.
Traces: cloudfront.cache-tag-invalidation-item-past-256-characters-rejected

Cause 3 of 8: UpdateConnectionGroup accepts a ViewerFallback on a connection group that has no AnycastIpListId.
AWS: Smithy: UpdateConnectionGroup (PUT /2020-05-31/connection-group/{Id}) takes AnycastIpListId and ViewerFallback and models InvalidArgument (400). Recorded behavior: setting ViewerFallback on a group with no anycast IP list is refused 400 InvalidArgument 'ViewerFallback requires a connection group with an AnycastIpListId.' (fixed text), and the refused update leaves the group's ETag and config untouched (no ViewerFallback member).
Emulator: the update is accepted 200, returns a new ETag and stores ViewerFallback {DistributionId: ...} on the group.
Why: a client can build a viewer-fallback topology the service does not support, and the ETag/precondition story around a refused update is inverted (the emulator moves the ETag where AWS does not).
Fix: UpdateConnectionGroup's validation — require AnycastIpListId before accepting ViewerFallback.
Traces: cloudfront.connection-group-viewer-fallback-without-anycast-ip-list-rejected

Cause 4 of 8: CreateOriginRequestPolicy accepts an 'allExcept' behavior with an empty name list.
AWS: Smithy: CreateOriginRequestPolicy models InvalidArgument (400) (and InconsistentQuantities). Recorded behavior: CookieBehavior 'allExcept' with Cookies {Quantity 0, Items []}, and likewise HeaderBehavior 'allExcept' with Headers {Quantity 0, Items []}, are refused 400 InvalidArgument — an exclusion behavior must name at least one cookie/header.
Emulator: both are created 201, returning a policy whose config echoes the empty allExcept list.
Why: a policy that is semantically 'exclude nothing' is persisted and later attached to behaviors, so origin-request forwarding is configured in a state AWS never allows.
Fix: CreateOriginRequestPolicy's (and UpdateOriginRequestPolicy's) config validation — reject allExcept with an empty Items list.
Traces: cloudfront.origin-request-policy-all-except-cookies-without-names-rejected, cloudfront.origin-request-policy-all-except-headers-without-names-rejected

Cause 5 of 8: a Comment longer than 128 characters is accepted by BOTH CreateOriginRequestPolicy and CreateResponseHeadersPolicy.
AWS: Smithy: both operations model InvalidArgument (400). Recorded behavior: a Comment of 129 characters is refused 400 InvalidArgument 'The parameter Comment is too big.' — fixed text naming the member; the 128-character comment is accepted.
Emulator: both creates answer 201 and echo the 129-character Comment in the stored config.
Why: the comment bound is unenforced on two policy types, so configurations that fail in production are persisted; both operations must be fixed before this cause is closed.
Fix: the shared policy-config validation used by CreateOriginRequestPolicy and CreateResponseHeadersPolicy (and their Update counterparts) — bound Comment at 128 characters with AWS's code and message.
Traces: cloudfront.origin-request-policy-comment-over-128-characters-rejected, cloudfront.response-headers-policy-comment-over-128-characters-rejected

Cause 6 of 8: the legacy ForwardedValues cookie allowlist byte budget is unenforced.
AWS: Smithy: CreateDistribution models InvalidArgument (400). Recorded behavior: the WhitelistedNames allowlist may hold 512 bytes of cookie names minus one byte per listed name; one byte more is refused 400 InvalidArgument 'The parameter Cookie Names are too long.' (fixed text), and no distribution is created.
Emulator: CreateDistribution answers 201 and returns a distribution (Status InProgress) with the over-budget allowlist stored.
Why: a distribution AWS refuses exists in the emulator, and the caller never sees the quota error it must handle.
Fix: CreateDistribution/UpdateDistribution legacy ForwardedValues validation — enforce the cookie-name byte budget.
Traces: cloudfront.legacy-cookie-allowlist-name-bytes-over-limit-rejected

Cause 7 of 8: the legacy QueryStringCacheKeys total-length budget is unenforced.
AWS: Smithy: CreateDistribution → InvalidArgument (400). Recorded behavior: the listed query-string cache-key names may total 512 characters minus one character per listed name; one more is refused 400 InvalidArgument 'The parameter Querystring Params are too long.' (fixed text).
Emulator: CreateDistribution answers 201 with the over-budget key list stored.
Why: same as Cause 6 — an unsupported cache-key configuration is accepted and the quota refusal is unreachable.
Fix: the same legacy ForwardedValues validator — enforce the aggregate QueryStringCacheKeys budget.
Traces: cloudfront.legacy-query-string-cache-key-names-total-over-limit-rejected

Cause 8 of 8: a single QueryStringCacheKeys name longer than 128 characters is accepted.
AWS: Smithy: CreateDistribution → InvalidArgument (400). Recorded behavior: one cache-key name over 128 characters is refused 400 InvalidArgument 'The parameter QueryStringCacheKeys settings are invalid.' (fixed text) — a per-name bound distinct from the aggregate of Cause 7.
Emulator: CreateDistribution answers 201 with the 129-character key stored.
Why: the per-name bound is unenforced, so the cache key AWS rejects is used for caching decisions.
Fix: the same legacy ForwardedValues validator — enforce the per-name 128-character bound with its own message.
Traces: cloudfront.legacy-query-string-cache-key-over-128-characters-rejected

## Evidence
Replay output, one line per cause:
1. cache-tag-invalidation-completes-on-a-distribution-without-cache-tag-config: "botocore.errorfactory.InvalidArgument: An error occurred (InvalidArgument) when calling the CreateInvalidation operation: Your request contains one or more invalid invalidation paths." for Items ['#<tag>', '/catalog/index.html'] on a distribution with no CacheTagConfig (AWS accepts it and runs it to Completed).
2. cache-tag-invalidation-item-past-256-characters-rejected: "expected a refusal, the call succeeded: {... 'HTTPStatusCode': 201, ... 'Invalidation': {'Id': ..., 'Status': 'InProgress', 'InvalidationBatch': {'Paths': {'Quantity': 1, 'Items': ['#kkk…' (257 chars)]}}}}"; expected InvalidArgument / 'Your request contains one or more invalid invalidation paths.'.
3. connection-group-viewer-fallback-without-anycast-ip-list-rejected: "the call was accepted where a refusal was expected: {... 'HTTPStatusCode': 200, 'ETag': ..., 'ConnectionGroup': {... 'ViewerFallback': {'DistributionId': 'E…'}}}"; expected InvalidArgument / 'ViewerFallback requires a connection group with an AnycastIpListId.'.
4. origin-request-policy-all-except-cookies-without-names-rejected: "expected a refusal, but the policy was created: {... 'CookiesConfig': {'CookieBehavior': 'allExcept', 'Cookies': {'Quantity': 0, 'Items': []}} ...}"; headers variant: "'HeadersConfig': {'HeaderBehavior': 'allExcept', 'Headers': {'Quantity': 0, 'Items': []}}".
5. origin-request-policy-comment-over-128-characters-rejected: "the over-long comment was accepted: {... 201 ... 'Comment': 'bbbb…' (129 chars)}"; response-headers-policy-comment-over-128-characters-rejected: "a comment longer than 128 characters was accepted: {... 201 ... 'Comment': 'ffff…' (129 chars)}". Both expected ('InvalidArgument', 'The parameter Comment is too big.').
6. legacy-cookie-allowlist-name-bytes-over-limit-rejected: "expected a refusal, but the call succeeded: {... 'HTTPStatusCode': 201 ... 'Status': 'InProgress' ...}"; expected 'The parameter Cookie Names are too long.'.
7. legacy-query-string-cache-key-names-total-over-limit-rejected: "expected a refusal; the call returned {... 'HTTPStatusCode': 201 ...}"; expected ('InvalidArgument', 'The parameter Querystring Params are too long.').
8. legacy-query-string-cache-key-over-128-characters-rejected: "the call was expected to be refused but was accepted: {... 'HTTPStatusCode': 201 ...}"; expected 'The parameter QueryStringCacheKeys settings are invalid.'.

## Steps to Reproduce
Replay the checks in trace_ids. Per cause: (1) CreateDistribution with no CacheTagConfig, then CreateInvalidation with Items ['#<tag>', '/path.html']. (2) CreateDistribution with CacheTagConfig, then CreateInvalidation with a single item '#' + 257 characters. (3) CreateConnectionGroup without AnycastIpListId, then UpdateConnectionGroup with ViewerFallback {DistributionId}. (4) CreateOriginRequestPolicy with CookieBehavior/HeaderBehavior 'allExcept' and an empty Items list. (5) CreateOriginRequestPolicy and CreateResponseHeadersPolicy with a 129-character Comment. (6) CreateDistribution whose default behavior's ForwardedValues cookie allowlist exceeds the 512-byte name budget. (7) CreateDistribution whose QueryStringCacheKeys names total more than the 512-character budget. (8) CreateDistribution with one QueryStringCacheKeys name of 129 characters.
