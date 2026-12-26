Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.ipset-forwarded-ip-reads-the-source-address-the-edge-forwards-when-the-client-sends-no-header
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.ipset-forwarded-ip-reads-the-source-address-the-edge-forwards-when-the-client-sends-no-header|run#33|AssertionError|assert first and any(ipaddress.ip_address(first) in net for net in sources), (
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 76d3c2488826224f22abb51153560538454eb659

# GetSampledRequests reports no x-forwarded-for header for a request the client sent without one: the stage edge never adds the source address to the forwarded chain

> _Note: this issue was identified against the code base at commit `76d3c2488826224f22abb51153560538454eb659`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSampledRequests

## Description
Cause 1 of 1: a request that arrives at an associated API Gateway stage with no X-Forwarded-For header is inspected, and sampled, without any X-Forwarded-For header, because the emulator's stage front end never adds the viewer's source address to the forwarded chain before WAF inspects the request.

AWS: an API Gateway REGIONAL stage, like every AWS edge in front of WAF, appends the viewer's source address to the request's `X-Forwarded-For` header before WAF inspects it, so a request a client sends with NO `X-Forwarded-For` is nevertheless inspected with one whose first element is that client's source address (https://docs.aws.amazon.com/waf/latest/developerguide/waf-rule-statement-forwarded-ip-address.html — the forwarded-IP rule statements read exactly that header, and this is why a header-less request from a listed source still matches an IPSetReferenceStatement whose IPSetForwardedIPConfig names X-Forwarded-For at Position FIRST). GetSampledRequests returns the headers of the request AS INSPECTED: Smithy `HTTPRequest.Headers` (target `HTTPHeaders`) is documented as "A complex type that contains the name and value for each header in the sampled web request", alongside `HTTPRequest.ClientIP`, "The IP address that the request originated from". So the sampled request for a header-less viewer request carries an `x-forwarded-for` header leading with the source address, and that address is also `Request.ClientIP`.

Emulator: the sample returned by GetSampledRequests for such a request carries only the headers the client itself sent plus connection management — `accept-encoding`, `host`, `user-agent`, `x-sample-tag`, `connection` — and no `x-forwarded-for` at all. The replay shows the full inspected header map: {'accept-encoding': 'identity', 'host': ..., 'user-agent': 'Python-urllib/3.12', 'x-sample-tag': ..., 'connection': 'close'}. (The `host` value in that map is a per-environment address and is NOT part of this finding; the finding is the absent `x-forwarded-for`.) Because the header is absent from the sample, the forwarded chain a client reads back is empty and cannot be correlated with `Request.ClientIP`. Everything the check asserts before this point passed, including the header-less request being blocked once the runner's own source CIDR is added to the IP set, so the match itself is reached — only the inspected/sampled header set does not show the forwarded header that made it possible.

Why: a client relying on AWS's behavior uses GetSampledRequests to confirm what WAF actually inspected. With no `x-forwarded-for` in the sample, an operator debugging an IPSetForwardedIPConfig / forwarded-IP rule concludes the edge is not forwarding the source address at all and that the rule cannot work, and any tooling that parses the forwarded chain out of a sample (to attribute a block to a hop, or to cross-check it against `Request.ClientIP`) gets an empty value instead of the source address. The same missing header also means a rule whose Position is FIRST/LAST/ANY has nothing to read on a header-less request, which is behaviour a client can observe only through this field.

Fix: two components, both on the data-plane path behind this one cause — the API Gateway stage front end, which must append the viewer's source address to `X-Forwarded-For` (creating the header when the viewer sent none) BEFORE the associated web ACL inspects the request, and the sampled-request recorder behind GetSampledRequests, which must report the header set as inspected (including that synthesized header) in `Request.Headers` rather than only the headers the viewer sent.

Traces: the failing check below is the example; the general requirement is that an edge-forwarded source address appears in the inspected and sampled X-Forwarded-For of every request, whether or not the viewer sent the header.

## Evidence
Check: wafv2.ipset-forwarded-ip-reads-the-source-address-the-edge-forwards-when-the-client-sends-no-header (mismatch)

Assertion that failed (check line 275 / source line 12169):
    first = hdrs.get("x-forwarded-for", "").split(",")[0].strip()
    assert first and any(ipaddress.ip_address(first) in net for net in sources), (
        f"the inspected X-Forwarded-For does not lead with the source address: {hdrs!r}")

AssertionError: the inspected X-Forwarded-For does not lead with the source address:
{'accept-encoding': 'identity', 'host': '127.0.0.1:35385', 'user-agent': 'Python-urllib/3.12',
 'x-sample-tag': 'tggak2ga1hu1w', 'connection': 'close'}

Expected (AWS): GetSampledRequests returns the matching sample with a header named
X-Forwarded-For whose first comma-separated element is the viewer's source address (fixed text:
the header name; variable part: the address, taken from the connection), and Request.ClientIP
equal to that same source address.

Actual (emulator): the sample's Request.Headers contains no x-forwarded-for entry whatsoever, so
the forwarded chain reads as the empty string. The sample itself was found under the rule's
metric and carried the request's own x-sample-tag header, so sampling works and this header
specifically is never recorded/added. The prior step — _settle(url, {}, 403, ...) after
UpDateIPSet added the runner's source CIDRs — had already succeeded, i.e. the header-less request
IS blocked by the forwarded-IP rule, which only AWS's edge-added X-Forwarded-For can explain.

## Steps to Reproduce
1. Create a REGIONAL API Gateway REST API with a MOCK GET / integration returning 200, and deploy
   it to a stage named live; confirm the stage serves the MOCK body.
2. CreateIPSet (Scope REGIONAL, IPAddressVersion IPV4) with Addresses [198.51.100.7/32].
3. CreateWebACL (Scope REGIONAL, DefaultAction Allow) with one Block rule whose Statement is
   {IPSetReferenceStatement: {ARN: <ip set ARN>, IPSetForwardedIPConfig: {HeaderName:
   X-Forwarded-For, Position: FIRST, FallbackBehavior: MATCH}}} and VisibilityConfig with
   SampledRequestsEnabled true and a known MetricName.
4. AssociateWebACL that web ACL with arn:aws:apigateway:<region>::/restapis/<api>/stages/live.
5. UpdateIPSet to add the caller's own source CIDR to Addresses, and poll the stage URL with NO
   X-Forwarded-For header until it answers 403 (the header-less request now matches).
6. Send one more header-less GET carrying a unique x-sample-tag header; it answers 403.
7. Call GetSampledRequests (WebAclArn, RuleMetricName = the rule's metric, Scope REGIONAL, a
   TimeWindow covering the request) and find the sample carrying that x-sample-tag.
8. Read Request.Headers: AWS includes X-Forwarded-For leading with the caller's source address;
   the emulator's sample has no x-forwarded-for header at all.
