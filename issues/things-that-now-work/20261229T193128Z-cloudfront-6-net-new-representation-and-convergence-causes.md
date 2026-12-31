Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.origin-request-policy-all-except-withholds-only-listed-query-strings cloudfront.origin-request-policy-query-string-all-forwards-every-parameter cloudfront.oai-list-summary-carries-the-created-s3-canonical-user-id cloudfront.key-group-sixth-public-key-rejected cloudfront.managed-security-headers-policy-sends-hsts-max-age-without-include-subdomains cloudfront.distribution-tenant-allow-takeover-moves-active-domain cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused cloudfront.custom-error-page-replaces-the-origin-403-for-a-uri-a-viewer-request-function-rewrote
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.origin-request-policy-all-except-withholds-only-listed-query-strings|run#32|AssertionError|assert _EDGE_LABEL.fullmatch(label) and dot and parent, (
Issue-Key: cloudfront.origin-request-policy-query-string-all-forwards-every-parameter|_scenario#1|AssertionError|assert re.fullmatch(r"[A-Z0-9]{8,32}", dist_id) and re.fullmatch(r"[a-z0-9][a-z0-9.-]+", domain), (
Issue-Key: cloudfront.oai-list-summary-carries-the-created-s3-canonical-user-id|run#8|AssertionError|assert isinstance(canonical, str) and re.fullmatch(r"[0-9a-f]{96}", canonical), (
Issue-Key: cloudfront.key-group-sixth-public-key-rejected|run#16|AssertionError|assert got == ("TooManyPublicKeysInKeyGroup", _TOO_MANY_MSG), (
Issue-Key: cloudfront.managed-security-headers-policy-sends-hsts-max-age-without-include-subdomains|run#14|AssertionError|assert got == {
Issue-Key: cloudfront.distribution-tenant-allow-takeover-moves-active-domain|_until#30|Timeout|time.sleep(pause_s)
Issue-Key: cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused|_until#32|Timeout|time.sleep(pause_s)
Issue-Key: cloudfront.custom-error-page-replaces-the-origin-403-for-a-uri-a-viewer-request-function-rewrote|_poll_until#22|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e44cf815bbfe87374e9078f60f42665f8d71ef77

# cloudfront: 6 net-new representation and convergence causes — Distribution.DomainName is a host:port authority, the OAI S3CanonicalUserId is half-length, the key-group quota message is reworded, the managed SecurityHeadersPolicy adds includeSubDomains, and the tenant-takeover and custom-error-page scenarios reach no verdict

> _Note: this issue was identified against the code base at commit `e44cf815bbfe87374e9078f60f42665f8d71ef77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Six independent causes in what the CloudFront control plane publishes and in two scenarios that never converge.

Cause 1 of 6: CreateDistribution publishes Distribution.DomainName as the emulator's '<ip>:<port>' authority.
AWS: recorded behavior only. Distribution.DomainName is a DNS host name — a 'd' plus alphanumerics label under a parent domain (d<alphanumerics>.cloudfront.net) — never an authority with a port; the distribution Id is of the form E + uppercase alphanumerics.
Emulator: DomainName reads '127.0.0.1:<port>' (a loopback host plus port), so it has no 'd' label and no parent domain; the Id itself is well formed.
Why: the published DomainName is what a client puts in a CNAME/alias, in a Host header or in a signed URL — a host:port authority is not a resolvable name, so nothing built from GetDistribution's output can address the edge. NOTE: the open issues 20261221T182558Z-cloudfront-lambda-createdistribution-publishes-distribution-domainname-as-the.md and 20261223T183118Z-cloudfront-wafv2-createdistribution-publishes-distribution-domainname-as-the.md report the same shape under OTHER service groups; the two checks here are listed by the suite under 'cloudfront' and are not marked as owned by either.
Fix: the CreateDistribution/GetDistribution response serializer (and whatever the edge listener registers as its served name) — publish a DNS host label and serve the edge on it.
Traces: cloudfront.origin-request-policy-all-except-withholds-only-listed-query-strings, cloudfront.origin-request-policy-query-string-all-forwards-every-parameter

Cause 2 of 6: the origin access identity's S3CanonicalUserId is 64 hex characters, not 96.
AWS: Smithy: CreateCloudFrontOriginAccessIdentity returns CloudFrontOriginAccessIdentity{Id, S3CanonicalUserId, ...}; recorded behavior: S3CanonicalUserId is a 96-character lowercase-hex canonical user id (the same value ListCloudFrontOriginAccessIdentities reports in the identity's summary).
Emulator: it returns a 64-character lowercase-hex string.
Why: that value is written verbatim into an S3 bucket policy / ACL grant (Grantee CanonicalUser), so anything that validates the canonical-user form — S3 itself, IaC, policy linters — rejects the grant the emulator's OAI produces.
Fix: the origin-access-identity state/serializer — generate and echo a 96-hex-character canonical user id.
Traces: cloudfront.oai-list-summary-carries-the-created-s3-canonical-user-id

Cause 3 of 6: the key-group public-key quota refusal is reworded.
AWS: Smithy: CreateKeyGroup/UpdateKeyGroup model TooManyPublicKeysInKeyGroup (400). Recorded behavior: a sixth key is refused with that code and the fixed message 'Your request contains more public keys in the Key Group than are allowed.'
Emulator: the code is right but the message is 'The number of public keys in this key group is more than the maximum allowed. For more information, see Quotas (formerly known as limits) in the Amazon CloudFront Developer Guide.' — emulator-authored prose.
Why: callers and test suites that assert on (code, message) pairs — and operators reading logs — see text AWS never sends for this error class.
Fix: the key-group quota check's error construction in CreateKeyGroup and UpdateKeyGroup — serve AWS's message text.
Traces: cloudfront.key-group-sixth-public-key-rejected

Cause 4 of 6: the managed SecurityHeadersPolicy sends Strict-Transport-Security with includeSubDomains.
AWS: recorded behavior only. With the AWS-managed SecurityHeadersPolicy attached, the edge answers strict-transport-security: 'max-age=31536000' — the managed policy sets a max-age only, with no includeSubDomains and no preload — alongside x-content-type-options: nosniff, x-frame-options: SAMEORIGIN, referrer-policy: strict-origin-when-cross-origin and x-xss-protection: '1; mode=block'.
Emulator: the same request is answered strict-transport-security: 'max-age=31536000; includeSubDomains' (the other four headers match).
Why: includeSubDomains is a stronger, sticky commitment than the managed policy makes — a viewer that caches it pins every subdomain to HTTPS for a year, which is exactly the effect a customer chose the managed policy to avoid.
Fix: the managed response-headers-policy definition / its edge serializer — emit the managed policy's StrictTransportSecurity exactly (max-age only).
Traces: cloudfront.managed-security-headers-policy-sends-hsts-max-age-without-include-subdomains

Cause 5 of 6: the distribution-tenant domain-takeover scenarios never reach a verdict.
AWS: recorded behavior only. CreateDistributionTenant with OnDomainTakeover 'allow' moves an active domain from the holding tenant to the new one (the old tenant loses it, the new one serves it); with 'reject' the same claim is refused 409 CNAMEAlreadyExists 'One or more of the CNAMEs you provided are already associated with a different resource.' and the holder keeps the domain. Both settle well within the suite's per-check budget.
Emulator: neither check reaches any assertion — both end 'Check timed out after 60.0s', so the takeover path never converges (the tenant/connection-group/distribution sequence they build does not reach a state the check can read) while the suite's other tenant checks complete.
Why: a core multi-tenant behavior — moving or protecting an active domain — produces no observable outcome, so neither the allow nor the reject contract can be relied on.
Fix: the distribution-tenant create/update path and the state transitions it waits on (tenant Status, domain association, connection-group routing) — converge them so the takeover decision is observable.
Traces: cloudfront.distribution-tenant-allow-takeover-moves-active-domain, cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused

Cause 6 of 6: the custom-error-page-over-a-rewritten-URI scenario never reaches a verdict.
AWS: recorded behavior only. With a CustomErrorResponse mapping 403 to an error document and a viewer-request function rewriting the URI, the edge fetches the rewritten URI, gets the origin's 403 and serves the configured error page (with the configured response code) instead of the origin body.
Emulator: the check ends 'Check timed out after 60.0s' without reaching its assertions — the distribution never becomes serveable for this combination, so custom error responses over a function-rewritten URI are unobservable.
Why: a client cannot verify that custom error pages replace origin errors at all, which is the whole point of CustomErrorResponses.
Fix: the edge's error-response path combined with viewer-request function rewriting (and whatever keeps this distribution from reaching a serving state).
Traces: cloudfront.custom-error-page-replaces-the-origin-403-for-a-uri-a-viewer-request-function-rewrote

## Evidence
Replay output, one line per cause:
1. origin-request-policy-all-except-withholds-only-listed-query-strings: "distribution DomainName is not a d<alphanumerics> host label under a parent domain: '127.0.0.1:41879'". origin-request-policy-query-string-all-forwards-every-parameter: "distribution id 'E18B0AYGFFG9X1' or domain '127.0.0.1:34927' is not of the documented form" (the id matches; the domain does not).
2. oai-list-summary-carries-the-created-s3-canonical-user-id: "create returned S3CanonicalUserId '8b51b3563c007eb98fc9e8ee86c3716e7db21901c2514d819323b3f71e397b8d', not 96 lowercase hex characters" (64 characters).
3. key-group-sixth-public-key-rejected: "a six-key create was refused with ('TooManyPublicKeysInKeyGroup', 'The number of public keys in this key group is more than the maximum allowed. For more information, see Quotas (formerly known as limits) in the Amazon CloudFront Developer Guide.')"; expected ('TooManyPublicKeysInKeyGroup', 'Your request contains more public keys in the Key Group than are allowed.').
4. managed-security-headers-policy-sends-hsts-max-age-without-include-subdomains: "the managed SecurityHeadersPolicy's headers at the edge: {'strict-transport-security': 'max-age=31536000; includeSubDomains', 'x-content-type-options': 'nosniff', 'x-frame-options': 'SAMEORIGIN', 'referrer-policy': 'strict-origin-when-cross-origin', 'x-xss-protection': '1; mode=block'}"; expected strict-transport-security 'max-age=31536000'.
5. distribution-tenant-allow-takeover-moves-active-domain and distribution-tenant-reject-takeover-of-active-domain-refused: "Error: Check timed out after 60.0s" — no assertion reached; the reject case expects 409 CNAMEAlreadyExists 'One or more of the CNAMEs you provided are already associated with a different resource.'
6. custom-error-page-replaces-the-origin-403-for-a-uri-a-viewer-request-function-rewrote: "Error: Check timed out after 60.0s".

## Steps to Reproduce
Replay the checks in trace_ids. Per cause: (1) CreateDistribution and read Distribution.DomainName. (2) CreateCloudFrontOriginAccessIdentity and read S3CanonicalUserId (and the ListCloudFrontOriginAccessIdentities summary). (3) CreatePublicKey five times, CreateKeyGroup with five keys, then CreateKeyGroup/UpdateKeyGroup with six. (4) Attach the managed SecurityHeadersPolicy to a behavior and GET an object through the edge, inspecting the response headers. (5) Create a distribution tenant holding an active domain, then CreateDistributionTenant claiming the same domain with OnDomainTakeover 'allow' and, separately, 'reject'. (6) Configure CustomErrorResponses 403 -> an error document plus a viewer-request function that rewrites the URI, and request the rewritten path through the edge.
