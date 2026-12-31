Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.origin-request-policy-all-except-withholds-only-listed-query-strings cloudfront.origin-request-policy-query-string-all-forwards-every-parameter
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.origin-request-policy-all-except-withholds-only-listed-query-strings|run#32|AssertionError|assert _EDGE_LABEL.fullmatch(label) and dot and parent, (
Issue-Key: cloudfront.origin-request-policy-query-string-all-forwards-every-parameter|_scenario#1|AssertionError|assert re.fullmatch(r"[A-Z0-9]{8,32}", dist_id) and re.fullmatch(r"[a-z0-9][a-z0-9.-]+", domain), (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 14b99ed21c875a714452f034cf9e239fba030140

# cloudfront: CreateDistributionWithTags publishes Distribution.DomainName as the emulator's '127.0.0.1:<port>' authority instead of a d<alphanumerics>.cloudfront.net domain name

> _Note: this issue was identified against the code base at commit `14b99ed21c875a714452f034cf9e239fba030140`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistributionWithTags

## Description
Cause 1 of 1: CreateDistributionWithTags (and the Distribution shape it returns) publishes Distribution.DomainName as the emulator listener's bare host:port authority rather than a CloudFront DNS host name, so no client can derive the distribution's edge domain from the create response. Failing check ids for this cause: cloudfront.origin-request-policy-all-except-withholds-only-listed-query-strings, cloudfront.origin-request-policy-query-string-all-forwards-every-parameter.

AWS: Smithy (com-amazonaws-cloudfront-cloudfront2020-05-31), shape Distribution, member DomainName: "The distribution's CloudFront domain name. For example: d111111abcdef8.cloudfront.net." The value is therefore always a DNS host name whose first label is `d` followed by lowercase alphanumerics, under a parent domain (AWS's production parent being cloudfront.net); it carries no scheme, no port and no path. The distribution Id is a separate member and is an uppercase alphanumeric `E...` id — the emulator gets that part right (e.g. a returned Id of the form E<A-Z0-9>{8,20} satisfies the checks).

Emulator: the Distribution returned by CreateDistributionWithTags carries DomainName set to the emulator's listener authority — an `<ip>:<port>` string with no dot-separated parent domain and no `d` label. Replay output: "distribution DomainName is not a d<alphanumerics> host label under a parent domain: '127.0.0.1:45755'" (origin-request-policy-all-except-withholds-only-listed-query-strings) and "distribution id 'EPTIREEH0ZXV02' or domain '127.0.0.1:38907' is not of the documented form" (origin-request-policy-query-string-all-forwards-every-parameter). The host and port digits differ per run and are not part of the requirement; the defect is that the member holds an authority (host plus port) instead of a DNS name.

Why: a client that reads Distribution.DomainName to address the edge — to issue a viewer request, to build a signed-cookie/signed-URL policy Resource, to publish a Route 53 alias or CNAME target, or simply to split the `d<label>` from its parent zone — gets a value that is not a domain name at all. String handling that assumes a hostname breaks (a port is parsed as part of the host, or the colon makes the value invalid in DNS and in a signed policy Resource), and the whole origin-request-policy data-plane surface (QueryStringBehavior all / allExcept forwarding to the origin) cannot be exercised at all: both checks abort at the create response, before any viewer request is sent, so query-string forwarding fidelity is unverified behind this one defect.

Fix: belongs in the CloudFront distribution handler's response serialization/state for the Distribution shape — the member that fills Distribution.DomainName (shared by CreateDistribution, CreateDistributionWithTags, GetDistribution and the distribution summaries) must be a synthesized CloudFront-style DNS name (`d<lowercase alphanumerics>` under a parent domain the emulator actually serves), with the listener host:port kept only in the endpoint the harness dials, never in the published member.

Related open issues name the same symptom for other service groupings and do not cover this one: 20261221T182558Z-cloudfront-lambda-createdistribution-publishes-distribution-domainname-as-the.md (cloudfront__lambda), 20261223T183118Z-cloudfront-wafv2-createdistribution-publishes-distribution-domainname-as-the.md (cloudfront__wafv2), 20261125T174119Z-cloudfront-elbv2-the-alb-origin-distribution-publishes-an.md (cloudfront__elbv2) and 20261221T141814Z-cloudformation-cloudfront-s3-a-cloudformation-provisioned-distribution-publishes-61ae4f.md (cloudformation__cloudfront__s3). Neither failing check here was marked OWNED by any of them.

Traces: cloudfront.origin-request-policy-all-except-withholds-only-listed-query-strings (assertion at check line 215/356), cloudfront.origin-request-policy-query-string-all-forwards-every-parameter (assertion at check line 293/11872 of the replay listing).

## Evidence
Expected (Smithy Distribution.DomainName): a CloudFront DNS host name of the documented form, e.g. d111111abcdef8.cloudfront.net — first label `d` + lowercase alphanumerics, followed by a dot and a parent domain; matches ^[a-z0-9][a-z0-9.-]+$ and contains no ':' and no port.

Actual (emulator, CreateDistributionWithTags response):
  check cloudfront.origin-request-policy-all-except-withholds-only-listed-query-strings ->
    AssertionError: distribution DomainName is not a d<alphanumerics> host label under a parent domain: '127.0.0.1:45755'
  check cloudfront.origin-request-policy-query-string-all-forwards-every-parameter ->
    AssertionError: distribution id 'EPTIREEH0ZXV02' or domain '127.0.0.1:38907' is not of the documented form

In both, the Id member is well formed (E + uppercase alphanumerics) and only DomainName diverges. The literal address and port vary per run and are environment values, not requirements; the requirement violated is that DomainName must be a DNS name, not a host:port authority.

## Steps to Reproduce
1. Boot the emulator and point a botocore cloudfront client at it.
2. Create a cache policy with zero TTLs, an origin request policy (QueryStringBehavior 'all', and a second with 'allExcept' + QueryStrings), and an origin access control.
3. Call CreateDistributionWithTags with one origin and a default plus one additional cache behavior referencing those policies.
4. Read Distribution.DomainName from the response.
   Expected: a host name such as d111111abcdef8.cloudfront.net (a 'd'+alphanumerics label under a parent domain, no port).
   Actual: the emulator's listener authority, e.g. '127.0.0.1:45755' — no 'd' label, no parent domain, and a port appended.
5. Both replayed checks abort at this assertion, so the downstream query-string forwarding behavior (allExcept withholding exactly the listed parameter; 'all' forwarding repeats/empty values/order verbatim; a behavior with no origin request policy forwarding none) is never exercised.
