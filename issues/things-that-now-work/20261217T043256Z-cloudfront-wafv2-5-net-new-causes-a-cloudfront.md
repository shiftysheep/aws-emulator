Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__wafv2.cloudfront-web-acl-body-inspection-limit-follows-the-cloudfront-association-entry cloudfront__wafv2.distribution-regional-web-acl-rejected cloudfront__wafv2.ja3-ja4-fingerprint-rules-and-ja3-rate-key-on-viewer-requests cloudfront__wafv2.known-bad-inputs-rule-group-passes-plain-get-to-default-action cloudfront__wafv2.monetize-rule-answers-unpaid-bot-with-402-while-other-viewers-reach-the-origin
Issue-Key: cloudfront__wafv2.cloudfront-web-acl-body-inspection-limit-follows-the-cloudfront-association-entry|_refused_create#18|AssertionError|raise AssertionError(f"CreateWebACL was expected to be refused but created {made['Name']!r}")
Issue-Key: cloudfront__wafv2.distribution-regional-web-acl-rejected|run#24|AssertionError|assert message.startswith(prefix) and message.endswith(f"/{regional_id}") and re.fullmatch(
Issue-Key: cloudfront__wafv2.ja3-ja4-fingerprint-rules-and-ja3-rate-key-on-viewer-requests|_poll#48|AssertionError|raise AssertionError(f"{what}: not reached in time; last answer {last!r}"[:2000])
Issue-Key: cloudfront__wafv2.known-bad-inputs-rule-group-passes-plain-get-to-default-action|run#31|AssertionError|assert domain and not re.search(r"[/:\s]", domain), (
Issue-Key: cloudfront__wafv2.monetize-rule-answers-unpaid-bot-with-402-while-other-viewers-reach-the-origin|_poll#44|AssertionError|raise AssertionError(f"{what}: not reached within {budget_s:.0f}s, last saw {last!r}")
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e35d31dd1af54e4bb84b0d2c968d4d6806306a1e

# cloudfront__wafv2: 5 net-new causes — a CLOUDFRONT web ACL accepts an API_GATEWAY body limit, the regional-ARN refusal is misworded, a JA3 rule matches every viewer, DomainName carries a port, and a Monetize rule never answers 402

> _Note: this issue was identified against the code base at commit `e35d31dd1af54e4bb84b0d2c968d4d6806306a1e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
Five net-new root causes in the CloudFront-at-the-edge WAFv2 surface, each grounded in a failing behavioral check of cloudfront__wafv2. Related open issues which do NOT carry these replay keys: 20261125T052443Z-cloudfront-s3-wafv2-the-web-acl-at-the.md (the edge address serving nothing) and 20261117T151821Z-cloudfront-wafv2-2-net-new-causes-createdistribution-accepts.md.

Cause 1 of 5: CreateWebACL in the CLOUDFRONT scope accepts an AssociationConfig.RequestBody entry keyed for a regional resource type.
AWS: AssociationConfig.RequestBody keys the body-inspection limit by resource type, and a web ACL may only name the types its own scope covers; a CLOUDFRONT-scope web ACL whose only RequestBody entry is API_GATEWAY is refused with WAFInvalidParameterException (a modelled 400 on CreateWebACL), whose message starts with `Error reason: ` and ends with `, field: SCOPE_VALUE, parameter: CLOUDFRONT` — the reason sentence is free text, the fixed tail names the field SCOPE_VALUE and echoes the request's Scope. No web ACL is created. (Smithy: CreateWebACL input AssociationConfig; errors WAFInvalidParameterException / WAFInvalidOperationException, modelled 400s. Docs: API_AssociationConfig.)
Emulator: the request is accepted — CreateWebACL returns 200 and the web ACL exists under the requested name.
Why: a client gets a web ACL whose body-inspection limit is keyed for a resource type the ACL can never protect, so the limit silently does not apply: CloudFront keeps its 16 KB default while the template says 64 KB, and an oversize-body rule misses the payload it was written for. The misconfiguration is only discoverable from traffic.
Fix: CreateWebACL/UpdateWebACL input validation for AssociationConfig — the scope/resource-type cross-check, before the web ACL is written to state.
Traces: cloudfront__wafv2.cloudfront-web-acl-body-inspection-limit-follows-the-cloudfront-association-entry.

Cause 2 of 5: CreateDistribution's refusal of a REGIONAL web ACL ARN carries the wrong message.
AWS: CreateDistribution with WebACLId set to a REGIONAL-scope wafv2 ARN is refused, and the message reads `Only global scoped ARNs are supported ` followed by the refused ARN itself — fixed text, then the ARN taken from the request. No distribution is created.
Emulator: the refusal message is `Web ACL is not accessible by the requester.` — a different sentence that neither names the rule nor echoes the ARN (the error class and the no-distribution-left part are correct).
Why: the message is the only thing that tells a client WHY the ARN was rejected. 'not accessible by the requester' reads as an authorization problem, sending the operator to IAM instead of to the web ACL's scope, which is the actual fix.
Fix: the CreateDistribution/UpdateDistribution WebACLId validation in the cloudfront handler — the scope-mismatch branch's message text.
Traces: cloudfront__wafv2.distribution-regional-web-acl-rejected.

Cause 3 of 5: a JA3Fingerprint exact-match rule matches every viewer request, so a fingerprint no TLS client produces blocks all traffic.
AWS: a ByteMatchStatement over FieldToMatch JA3Fingerprint with FallbackBehavior MATCH and a SearchString of 32 zero hex digits — a JA3 hash no real TLS client produces — matches nothing, so a viewer request carrying the allow rule's header is served 200 by the origin, and the WAF log records the real ja3Fingerprint (32 hex) and ja4Fingerprint for it. (Docs: waf-rule-statement-fields-list, logging-fields.)
Emulator: every request through the distribution is terminated by that JA3 rule — the keyed request is answered with the rule's custom status 406 and an empty body rather than 200 with the object, repeatedly until the budget runs out. The JA3 field evidently compares as equal to the never-produced value (an absent/zeroed fingerprint, or the MATCH fallback applied unconditionally), so no JA3/JA4 assertion downstream can be reached.
Why: TLS-fingerprint rules are inverted at the edge: a rule written to catch one specific client blocks every client. A web ACL carrying any JA3/JA4 exact rule takes a protected distribution completely offline.
Fix: the data-plane evaluation of the JA3Fingerprint/JA4Fingerprint FieldToMatch — deriving the viewer's actual fingerprint from the TLS handshake and applying FallbackBehavior only when it is genuinely unavailable.
Traces: cloudfront__wafv2.ja3-ja4-fingerprint-rules-and-ja3-rate-key-on-viewer-requests.

Cause 4 of 5: CreateDistribution publishes a DomainName that is not a bare host.
AWS: Distribution.DomainName is a bare DNS hostname with no scheme, no path and no port (AWS's is `<id>.cloudfront.net`); a client composes a URL by prefixing a scheme, and the same value is what the viewer sends as Host and what GetSampledRequests reports in the sampled request's Host header.
Emulator: DomainName is published as an authority carrying a port — `127.0.0.1:37739` — so it contains a `:` and is not a host at all. Any client that builds `https://<DomainName>/<key>` or compares the sampled Host header against it is wrong; the port digits are a per-run value, the defect is that a port (and therefore a non-host authority) is published in the field at all.
Why: DomainName is the distribution's published identity. A client that treats it as a hostname — in a DNS record, a CNAME, a Host-header assertion or a URL built from it — cannot use the value, and the sampled-request Host check that compares the two can never agree.
Fix: the cloudfront distribution projection that fills DomainName — publish a bare host and carry any port the emulator is reached on out of band (the same decision the already-filed edge-address issues name).
Traces: cloudfront__wafv2.known-bad-inputs-rule-group-passes-plain-get-to-default-action.

Cause 5 of 5: a Monetize-action rule never charges a matching viewer — the request is served the origin's bytes with 200 instead of 402.
AWS: when a rule whose action is Monetize matches an unpaid request, WAF terminates it at the edge with HTTP 402, a `payment-required` header carrying the base64 x402 payment requirements (x402Version 2, one `accepts` offer with amount = base price x multiplier in the asset's base units, payTo = the configured wallet, network, scheme `exact`, maxTimeoutSeconds, asset and extra), a JSON body `{"error": "payment_required", "protocol": "x402"}` and none of the origin's bytes, while viewers the rule does not match still reach the origin with 200.
Emulator: the matching unpaid viewer request is answered 200 with the origin object — the Monetize action does not act at the edge, so no 402, no payment-required header and no payment requirements are ever produced.
Why: AI-traffic monetization is unobservable and unenforceable: content a client charges for is served for free to exactly the agents the rule was configured to charge, and no x402 client can ever be exercised against the emulator.
Fix: the data-plane rule-action handling for the Monetize action in the wafv2 edge evaluator — producing the 402 response, the payment-required requirements document from the web ACL's MonetizationConfig, and suppressing the origin fetch.
Traces: cloudfront__wafv2.monetize-rule-answers-unpaid-bot-with-402-while-other-viewers-reach-the-origin.

## Evidence
Cause 1 — check cloudfront__wafv2.cloudfront-web-acl-body-inspection-limit-follows-the-cloudfront-association-entry, verdict [mismatch]:
  AssertionError: CreateWebACL was expected to be refused but created 'sim2real-xsvc-bodylim-<run>'
Expected: WAFInvalidParameterException whose message starts 'Error reason: ' and ends ', field: SCOPE_VALUE, parameter: CLOUDFRONT'; no web ACL in ListWebACLs.
Actual: 200 and the web ACL exists.

Cause 2 — check cloudfront__wafv2.distribution-regional-web-acl-rejected, verdict [mismatch]:
  AssertionError: the refusal message must read 'Only global scoped ARNs are supported ' and then the REGIONAL ARN, got 'Web ACL is not accessible by the requester.'

Cause 3 — check cloudfront__wafv2.ja3-ja4-fingerprint-rules-and-ja3-rate-key-on-viewer-requests, verdict [mismatch]:
  AssertionError: the keyed request through the distribution answering 200: not reached in time; last answer ('probe=served-16', 406, b'')
(406 is the custom ResponseCode of the 'ja3-exact' rule whose SearchString is 32 zero hex digits.)
Expected: 200 with the origin object, and the WAF log record naming action ALLOW / terminatingRuleId 'viewer-key' with real ja3Fingerprint and ja4Fingerprint values.
Actual: the JA3 rule terminates every request with 406 and an empty body.

Cause 4 — check cloudfront__wafv2.known-bad-inputs-rule-group-passes-plain-get-to-default-action, verdict [mismatch]:
  AssertionError: DomainName must be a bare host, got '127.0.0.1:37739'
(The port digits are per-run; the requirement is that DomainName contains no ':', '/' or whitespace.)

Cause 5 — check cloudfront__wafv2.monetize-rule-answers-unpaid-bot-with-402-while-other-viewers-reach-the-origin, verdict [mismatch]:
  AssertionError: a matching viewer being charged: not reached within 30s, last saw <Response [200]>
Expected: status 402, a payment-required header decoding to one x402 offer, body {'error': 'payment_required', 'protocol': 'x402'} and none of the origin's bytes.
Actual: 200 with the origin content.

## Steps to Reproduce
Cause 1:
1. CreateWebACL(Scope='CLOUDFRONT', AssociationConfig={'RequestBody': {'API_GATEWAY': {'DefaultSizeInspectionLimit': 'KB_64'}}}, DefaultAction, VisibilityConfig) against the us-east-1 endpoint.
2. It returns 200 instead of WAFInvalidParameterException '... , field: SCOPE_VALUE, parameter: CLOUDFRONT'.

Cause 2:
1. CreateWebACL(Scope='REGIONAL') in a region, then CreateDistribution with WebACLId set to that regional ARN.
2. The refusal message reads 'Web ACL is not accessible by the requester.' instead of 'Only global scoped ARNs are supported <arn>'.

Cause 3:
1. Create a CLOUDFRONT web ACL with DefaultAction Block, an allow rule on a viewer-key header, and a ByteMatchStatement on FieldToMatch JA3Fingerprint (FallbackBehavior MATCH, SearchString '0'*32, Block with CustomResponse 406); attach it to a distribution with CachingDisabled.
2. GET the object with the viewer-key header over HTTPS: the answer is 406 with an empty body instead of 200 with the object.

Cause 4:
1. CreateDistribution and read Distribution.DomainName: it is an authority with a port, not a bare host.

Cause 5:
1. Create a CLOUDFRONT web ACL with a MonetizationConfig (wallet, base price, multiplier, TEST/BASE_SEPOLIA) and a rule whose action is Monetize matching an x-agent: bot header; attach it to a distribution and wait for Deployed.
2. GET the object with the origin key and x-agent: bot: it answers 200 with the origin bytes instead of 402 with a payment-required header.
3. Or replay the named checks.

## Resolution

Causes 1, 2, 3 and 5 are fixed, and their replay keys pass.

Cause 4 (DomainName published as `host:port`) is NOT fixed and its key still fails:

    cloudfront__wafv2.known-bad-inputs-rule-group-passes-plain-get-to-default-action|run#31|AssertionError|assert domain and not re.search(r"[/:\s]", domain), (

The core owns every data-plane listener and chooses its interface and port
(`vendor/server/src/listeners.rs`, read-only here), so the `host:port` that listener answers on
is the only value a client of this emulator can dial: publishing a bare host instead makes the
distribution's edge unreachable (its published name is refused as "not one of the emulator's own
hosts"), and publishing the emulator's own bare loopback host makes the edge claim the
control-plane traffic that arrives at the same name. The requirement — a bare DNS host the
emulator also serves — needs the core to lend a listener on a chosen port or interface. It is
carried with its own replay key by
`issues/things-that-do-not-work/20261221T182558Z-cloudfront-lambda-createdistribution-publishes-distribution-domainname-as-the.md`.
