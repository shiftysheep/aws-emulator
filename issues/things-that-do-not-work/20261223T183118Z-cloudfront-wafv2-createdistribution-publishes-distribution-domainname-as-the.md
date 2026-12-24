Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__wafv2.known-bad-inputs-rule-group-passes-plain-get-to-default-action
Issue-Key: cloudfront__wafv2.known-bad-inputs-rule-group-passes-plain-get-to-default-action|run#31|AssertionError|assert domain and not re.search(r"[/:\s]", domain), (
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e9d66d1202865f1c59a8562552d482bb07c5e081

# cloudfront__wafv2: CreateDistribution publishes Distribution.DomainName as the emulator's '127.0.0.1:<port>' authority instead of a CloudFront DNS host, so the web-ACL-at-the-edge check never reaches the edge

> _Note: this issue was identified against the code base at commit `e9d66d1202865f1c59a8562552d482bb07c5e081`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Cause 1 of 1: the DomainName a created distribution publishes is not a DNS host name at all — it is the emulator's serving authority (host plus port), so it carries no per-distribution CloudFront host label and cannot be used as a name.

AWS: Smithy (com.amazonaws.cloudfront#Cloudfront2020_05_31) documents Distribution$DomainName as "The distribution's CloudFront domain name. For example: d111111abcdef8.cloudfront.net." The value is a bare DNS host name — no scheme, no path, no port, no whitespace — whose first label is the per-distribution d-led label (a leading 'd' followed by lowercase letters and digits). CreateDistribution, CreateDistributionWithTags and GetDistribution all publish that same member, and it is the name a viewer resolves to reach the edge.

Emulator: CreateDistribution answered a Distribution whose DomainName is a host:port authority ('127.0.0.1:38883' in this replay). The check asserts the published value is a bare host — `assert domain and not re.search(r"[/:\s]", domain)` — and fails with "DomainName must be a bare host, got '127.0.0.1:38883'". The loopback address and the port number are per-environment values and are not themselves the defect; the defect is that the published value is a serving authority containing a port rather than a per-distribution DNS host name.

Why: a client that does what the contract says — resolve the published name, point a CNAME/alias record or a Host header at it, derive the edge host for SNI or for signing, or parse the distribution's identity out of its first label — gets a value that is not a DNS name and identifies no distribution. In this scenario the whole data-plane verdict is unreachable: the check cannot build the viewer URL, so the plain GET through a CLOUDFRONT-scope web ACL running AWSManagedRulesKnownBadInputsRuleSet, the blocked twin GET of an exploitable path, and the GetSampledRequests default-action/rule-group attribution are never exercised at all. The emulator's published-URL contract allows a per-resource listener host, so a d-led per-distribution host label that the emulator also answers on satisfies both AWS's form and reachability.

Note for the fixer: open issue 20261221T182558Z-cloudfront-lambda-createdistribution-publishes-distribution-domainname-as-the.md reports the same construction from a Lambda-origin check, and 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md and 20261126T004507Z-cloudfront-ec2-elbv2-a-vpc-origin-distribution-announces.md describe neighbouring symptoms. None of them carries this check's replay key, so this issue exists to gate the cloudfront__wafv2 check; the requirement is both halves at once — a d-led per-distribution host label that the emulator also serves.

Fix: the distribution domain-name construction in the CloudFront CreateDistribution/CreateDistributionWithTags handlers and the distribution state that stores and re-publishes it through GetDistribution, plus the edge listener/Host admission that must answer on the name it publishes.

Traces: cloudfront__wafv2.known-bad-inputs-rule-group-passes-plain-get-to-default-action.

## Evidence
Expected (AWS): Distribution$DomainName is the distribution's CloudFront domain name — a bare DNS host (no ':', '/', or whitespace) whose first label is the per-distribution d-led label, e.g. d111111abcdef8.cloudfront.net.

Actual (emulator): CreateDistribution returned DomainName '127.0.0.1:38883'.
  check_cloudfront__wafv2_known_bad_inputs_rule_group_passes_plain_get_to_default_action.py, line 217:
    domain = created["DomainName"]
    assert domain and not re.search(r"[/:\s]", domain), (
        f"DomainName must be a bare host, got {domain!r}")
    AssertionError: DomainName must be a bare host, got '127.0.0.1:38883'

The IP and the port are per-run/per-environment values; the divergence is the published value's form — a serving authority with a port instead of a per-distribution DNS host name. Because the check aborts at creation, the downstream data-plane assertions (HTTP 200 serving the S3 object's bytes with its Content-Type, a 403 with the web ACL's custom response body for the ExploitablePaths_URIPATH twin, and GetSampledRequests attributing the plain GET to the ACL metric as ALLOW with no RuleNameWithinRuleGroup and the twin to the rule-group metric as BLOCK with RuleNameWithinRuleGroup 'AWS#AWSManagedRulesKnownBadInputsRuleSet#ExploitablePaths_URIPATH') were never exercised.

## Steps to Reproduce
1. Create an S3 bucket, put a text object in it, and create an OriginAccessControl with OriginAccessControlOriginType='s3', SigningProtocol='sigv4', SigningBehavior='always'.
2. CreateWebACL in Scope='CLOUDFRONT' (us-east-1 endpoint) with DefaultAction Allow and one ManagedRuleGroupStatement for AWS/AWSManagedRulesKnownBadInputsRuleSet.
3. CreateDistribution with that web ACL ARN as WebACLId and one S3 origin bound to the OAC.
4. Read Distribution.DomainName from the response (GetDistribution returns the same value): it must be a bare DNS host — no ':', '/' or whitespace — and its first label must match d[a-z0-9]+.
5. Observe '127.0.0.1:<port>': a host:port authority, so no viewer URL can be formed and no request can be sent through the edge.
