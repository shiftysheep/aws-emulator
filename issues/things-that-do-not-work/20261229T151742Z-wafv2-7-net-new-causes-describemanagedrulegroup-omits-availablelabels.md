Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.acfp-rule-group-publishes-its-labels-in-available-labels wafv2.anti-ddos-available-labels-name-each-rule-and-the-documented-signals wafv2.versioned-aws-managed-rule-groups-share-one-notification-topic wafv2.data-protection-hash-masks-a-header-consistently-in-sampled-requests wafv2.listed-managed-rule-group-versions-all-accepted-by-check-capacity wafv2.integration-url-published-while-targeted-bot-control-is-in-the-acl-and-serves-the-challenge-script wafv2.captcha-integration-url-from-list-api-keys-serves-the-captcha-script wafv2.appsync-api-body-inspection-is-fixed-at-8-kb
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.acfp-rule-group-publishes-its-labels-in-available-labels|run#3|KeyError|available = [lbl["Name"] for lbl in described["AvailableLabels"]]
Issue-Key: wafv2.anti-ddos-available-labels-name-each-rule-and-the-documented-signals|run#5|KeyError|labels = [lbl["Name"] for lbl in group["AvailableLabels"]]
Issue-Key: wafv2.versioned-aws-managed-rule-groups-share-one-notification-topic|run#19|AssertionError|assert with_topic == [], f"group(s) without versioning still name a topic: {with_topic!r}"
Issue-Key: wafv2.data-protection-hash-masks-a-header-consistently-in-sampled-requests|run#22|AssertionError|assert _SHA256_B64.fullmatch(digest), (
Issue-Key: wafv2.listed-managed-rule-group-versions-all-accepted-by-check-capacity|_listed#2|AssertionError|assert (ctx.time_left() or 900.0) >= 60, "the time budget ran out before the listing ended"
Issue-Key: wafv2.integration-url-published-while-targeted-bot-control-is-in-the-acl-and-serves-the-challenge-script|run#11|AssertionError|assert "ApplicationIntegrationURL" not in common, (
Issue-Key: wafv2.captcha-integration-url-from-list-api-keys-serves-the-captcha-script|run#16|PublishedUrlRejected|status, headers, body = _fetch_until_answered(ctx.endpoint_url(published) + "jsapi.js", ctx)
Issue-Key: wafv2.appsync-api-body-inspection-is-fixed-at-8-kb|_wait#38|AssertionError|raise AssertionError(f"{label} did not happen within {budget:.0f}s; last {value!r}")
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 18be1bd45226ffc1234c0651c33b2683fba1ab31

# wafv2: 7 net-new causes — DescribeManagedRuleGroup omits AvailableLabels and over-reports SnsTopicArn, version paging never ends, HASH masking is hex, the integration URL is published at the wrong level/host, and an associated web ACL is not enforced on AppSync

> _Note: this issue was identified against the code base at commit `18be1bd45226ffc1234c0651c33b2683fba1ab31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeManagedRuleGroup

## Description
7 net-new causes in what the wafv2 emulator *represents* (response members it omits, over-publishes or renders wrongly) and in what it *enforces* on the data plane. Each needs its own fix; a fixer must close all seven.

Cause 1 of 7: DescribeManagedRuleGroup omits AvailableLabels entirely.
AWS: Smithy: DescribeManagedRuleGroupResponse.AvailableLabels (LabelSummaries) and .ConsumedLabels — "The labels that one or more rules in this rule group add to matching web requests". For AWSManagedRulesACFPRuleSet AWS publishes its documented labels, all under the namespace awswaf:managed:aws:acfp: (e.g. risk_score:high, signal:credential_compromised, aggregate:volumetric:ip:creation:high), and for AWSManagedRulesAntiDDoSRuleSet the labels naming each rule and its documented signals. Status 200.
Emulator: answers 200 with no AvailableLabels member at all — the checks raise KeyError: 'AvailableLabels' on the parsed response.
Why: a client cannot discover which labels a managed group emits, so the whole label-match workflow (write a LabelMatchStatement against a managed group's label) cannot be built or verified against the emulator; code that reads the member crashes rather than degrading.
Fix: the DescribeManagedRuleGroup handler's response construction and the managed-rule-group catalog data it reads — populate AvailableLabels (and keep ConsumedLabels a subset of it) per group and per version.
Traces: wafv2.acfp-rule-group-publishes-its-labels-in-available-labels, wafv2.anti-ddos-available-labels-name-each-rule-and-the-documented-signals

Cause 2 of 7: DescribeManagedRuleGroup reports an SnsTopicArn for groups that do not support versioning.
AWS: Smithy: DescribeManagedRuleGroupResponse.SnsTopicArn — the managed-rule-group notification topic; ListAvailableManagedRuleGroups.ManagedRuleGroupSummary.VersioningSupported says whether a group is versioned. Recorded behavior: every versioned AWS group names one and the same us-east-1 SNS topic owned by an AWS account, and a group WITHOUT versioning names no topic at all (the member is absent).
Emulator: publishes an SnsTopicArn for AWSManagedRulesAmazonIpReputationList and AWSManagedRulesAnonymousIpList, both of which it lists as not VersioningSupported.
Why: a client that subscribes to the topic a group reports, or that uses the member's presence to decide whether a group is version-managed, is told these unversioned groups emit version notifications; they never will.
Fix: the DescribeManagedRuleGroup handler — emit SnsTopicArn only for groups whose catalog entry supports versioning, and keep it the one shared topic for those that do.
Traces: wafv2.versioned-aws-managed-rule-groups-share-one-notification-topic

Cause 3 of 7: ListAvailableManagedRuleGroupVersions paging never terminates.
AWS: Smithy: ListAvailableManagedRuleGroupVersions returns Versions, CurrentDefaultVersion and NextMarker; AWS returns the group's versions and stops sending a NextMarker on the last page, so a paging loop ends.
Emulator: the paging loop over AWSManagedRulesCommonRuleSet never reaches a page without a NextMarker — the check consumed its whole time budget inside the loop and failed with "the time budget ran out before the listing ended", never reaching its first assertion. Hypothesis: the handler echoes a NextMarker unconditionally (or re-serves the same page for the marker it just issued), so the listing is unbounded.
Why: any client that pages this operation — the normal way to discover which versions it may pin — loops forever or until its own timeout; it can never enumerate versions, and nothing downstream of the listing can run.
Fix: the ListAvailableManagedRuleGroupVersions handler's pagination — omit NextMarker on the final page and advance the marker per page.
Traces: wafv2.listed-managed-rule-group-versions-all-accepted-by-check-capacity

Cause 4 of 7: a HASH-masked field in sampled requests is rendered as hex, not Base64.
AWS: recorded behavior (the model constrains only that the sampled request carries the masked value): data protection with Action=HASH replaces the protected header's value with the 44-character Base64 of the 32-byte SHA-256 digest — 43 Base64 characters plus '=' — and the same input hashes to the same digest across samples.
Emulator: renders the digest as the 64-character lowercase hex of the same 32 bytes (e.g. a value of the form '98b292790e...e926731e7d' where AWS sends a 44-character Base64 string).
Why: a client that stores, compares or groups sampled requests by the masked value (the documented use of HASH: correlate a user across samples without seeing the value) gets a token of the wrong length and alphabet; anything decoding it as Base64 fails outright.
Fix: the digest encoding in the data-protection masking applied when the GetSampledRequests handler renders sampled request fields.
Traces: wafv2.data-protection-hash-masks-a-header-consistently-in-sampled-requests

Cause 5 of 7: GetWebACL publishes ApplicationIntegrationURL for Bot Control at the COMMON level, and in the CAPTCHA rather than the challenge-SDK form.
AWS: Smithy: GetWebACLResponse.ApplicationIntegrationURL — "The URL to use in SDK integrations with Amazon Web Services managed rule groups... This is only populated if you are using a rule group in your web ACL that integrates with your applications in this way." Recorded behavior: with no rules, and with AWSManagedRulesBotControlRuleSet at InspectionLevel=COMMON, the member is ABSENT; it appears only once the group runs at InspectionLevel=TARGETED, in the intelligent-threat SDK form https://<id>.<region>.sdk.<domain>/<id>/<id>/ , which serves challenge.js defining AwsWafIntegration.
Emulator: GetWebACL on a web ACL whose only rule is Bot Control at COMMON already returns ApplicationIntegrationURL, of the CAPTCHA form https://<id>.<region>.captcha-sdk.awswaf.com/<id>/ (two path segments short of the challenge-SDK form, and on a host the emulator does not serve).
Why: the member is the client's signal that the web ACL opted into SDK integration; publishing it at COMMON tells a client to ship the intelligent-threat SDK for a configuration that does not use it, and the URL it is handed is neither the right shape nor fetchable.
Fix: the GetWebACL handler's response construction — gate ApplicationIntegrationURL on a TARGETED-level Bot Control (or equivalently integrating) rule being present, and build the challenge-SDK URL form from the emulator's own serving authority.
Traces: wafv2.integration-url-published-while-targeted-bot-control-is-in-the-acl-and-serves-the-challenge-script

Cause 6 of 7: the ListAPIKeys integration URL is announced on a host the emulator does not serve, so the CAPTCHA script can never be fetched.
AWS: Smithy: ListAPIKeysResponse.ApplicationIntegrationURL — "The CAPTCHA application integration URL, for use in your JavaScript implementation." Recorded behavior: the URL is served by the announcing deployment and a GET of <url>jsapi.js returns 200 with a JavaScript content type and a body defining AwsWafCaptcha.
Emulator: publishes https://<id>.<region>.captcha-sdk.awswaf.com/<id>/ — an authority in the real awswaf.com zone that this emulator does not answer on; the check's endpoint resolution refuses it ("its host is not one of the emulator's own hosts"), so the jsapi.js fetch never happens. This is the behavioral manifestation of open issue 20261227T125036Z-wafv2-publishes-applicationintegrationurl-on-the-public-captcha-sdk (cause 1 there, filed from the wire corpus against ListAPIKeys); it is listed here because the behavioral check adds the second half of the requirement — the published URL must actually SERVE jsapi.js defining AwsWafCaptcha.
Why: a client that does what the member exists for — load the CAPTCHA JavaScript from the published URL — leaves the emulator entirely: name resolution fails in a sealed environment, or the request escapes to production AWS. The CAPTCHA integration path can never be exercised even though ListAPIKeys reports success.
Fix: the shared application-integration-URL builder used by the ListAPIKeys handler (compose from the request's own authority), plus a route on that path serving the jsapi.js script.
Traces: wafv2.captcha-integration-url-from-list-api-keys-serves-the-captcha-script

Cause 7 of 7: a web ACL associated with an AppSync GraphQL API is not enforced on the data plane.
AWS: recorded behavior (AWS WAF developer guide, web-ACL body inspection and oversize request components): once AssociateWebACL binds a web ACL to an AppSync API ARN and GetWebACLForResource confirms it, WAF evaluates every GraphQL request — a request matching the ByteMatchStatement on Body is allowed with the rule's inserted header, one that does not is blocked with the web ACL's default Block action and its CustomResponseBody; the match is over only the first 8 KB of the body.
Emulator: after AssociateWebACL succeeded and GetWebACLForResource reported the ACL, every GraphQL POST still reached the resolver unevaluated — the verdict stayed 'bare' (resolver ran, neither the rule's header nor the web ACL's Block response), for a short body that carries the search string and so should have matched, so the check could never reach the 8 KB boundary cases.
Why: the association is recorded in the control plane but means nothing at the data plane, so a client cannot test any WAF protection of an AppSync API: rules that should block requests let them through, and the emulator reports a protected API that is not protected.
Fix: web-ACL evaluation on the AppSync GraphQL request path — the data-plane handler must consult the associated web ACL, apply rule actions (including CustomRequestHandling inserted headers and the default action's CustomResponseBodies) and limit body inspection to the first 8 KB.
Traces: wafv2.appsync-api-body-inspection-is-fixed-at-8-kb

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 342/383 passed; wafv2 263/287 (92%). The eight checks below survived the already-filed/owned filter and cluster into seven causes.

Cause 1 — wafv2.acfp-rule-group-publishes-its-labels-in-available-labels: KeyError: 'AvailableLabels' at `available = [lbl["Name"] for lbl in described["AvailableLabels"]]` after describe_managed_rule_group(VendorName='AWS', Name='AWSManagedRulesACFPRuleSet', Scope='REGIONAL') answered 200. wafv2.anti-ddos-available-labels-name-each-rule-and-the-documented-signals: the identical KeyError for AWSManagedRulesAntiDDoSRuleSet.
Cause 2 — wafv2.versioned-aws-managed-rule-groups-share-one-notification-topic: "group(s) without versioning still name a topic: ['AWSManagedRulesAmazonIpReputationList', 'AWSManagedRulesAnonymousIpList']" — both are listed with VersioningSupported false yet DescribeManagedRuleGroup returns an SnsTopicArn for them.
Cause 3 — wafv2.listed-managed-rule-group-versions-all-accepted-by-check-capacity: AssertionError "the time budget ran out before the listing ended", raised inside the ListAvailableManagedRuleGroupVersions paging loop for AWSManagedRulesCommonRuleSet (the assertion only fires on a page that returned a NextMarker), before any version assertion ran.
Cause 4 — wafv2.data-protection-hash-masks-a-header-consistently-in-sampled-requests: "the digest of 'tally-<id>-a0' is not the 44-character Base64 of 32 bytes: '98b292790e442a9938bedb0e79646d3bb185d45224e54596ddb954e926731e7d'" — 64 hex characters where AWS sends 43 Base64 characters plus '='.
Cause 5 — wafv2.integration-url-published-while-targeted-bot-control-is-in-the-acl-and-serves-the-challenge-script: assertion `"ApplicationIntegrationURL" not in common` failed — "a web ACL with Bot Control at the common level published an integration URL of form 'https://<id>.us-west-2.captcha-sdk.awswaf.com/<id>/'" (expected form once TARGETED: https://<id>.<region>.sdk.<domain>/<id>/<id>/).
Cause 6 — wafv2.captcha-integration-url-from-list-api-keys-serves-the-captcha-script: simparity.published.PublishedUrlRejected — "endpoint_url was given https://<id>.us-west-2.captcha-sdk.awswaf.com/<id>/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts". The per-run hex id is an environment value and is not the finding; the authority is.
Cause 7 — wafv2.appsync-api-body-inspection-is-fixed-at-8-kb: after create_graphql_api + associate_web_acl + get_web_acl_for_resource all succeeded, "a short body with the mark to be matched did not happen within 5s; last 'bare'" — 'bare' means HTTP 200 from the resolver with neither the rule's inserted `verdict` header nor the web ACL's Block custom response.

All eight ran against a serving emulator (263 wafv2 checks passed in the same run), so none is a transport or bootstrap failure. Generated ids, hosts/ports and timestamps quoted above are per-environment values, not requirements.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point a botocore wafv2 client (Scope=REGIONAL) at it.
2. Cause 1: describe_managed_rule_group(VendorName='AWS', Name='AWSManagedRulesACFPRuleSet') and again for 'AWSManagedRulesAntiDDoSRuleSet' → the 200 response has no AvailableLabels member; AWS returns the group's labels under its awswaf:managed:aws:<group>: namespace, with ConsumedLabels a subset of them.
3. Cause 2: list_available_managed_rule_groups(Scope='REGIONAL'), split AWS groups by VersioningSupported, then describe each → AWSManagedRulesAmazonIpReputationList and AWSManagedRulesAnonymousIpList (unversioned) come back with an SnsTopicArn; AWS omits it for unversioned groups and gives every versioned group the same us-east-1 topic.
4. Cause 3: page list_available_managed_rule_group_versions(VendorName='AWS', Name='AWSManagedRulesCommonRuleSet', Scope='REGIONAL', Limit=100), following NextMarker → the loop never reaches a page without a NextMarker.
5. Cause 4: create a web ACL with a data protection on a header with Action=HASH, drive requests through an associated resource, then GetSampledRequests → the masked header value is 64 hex characters; AWS returns the 44-character Base64 SHA-256.
6. Cause 5: create a web ACL with no rules (GetWebACL has no ApplicationIntegrationURL — correct), then UpdateWebACL with one AWSManagedRulesBotControlRuleSet rule at InspectionLevel=COMMON and GetWebACL again → ApplicationIntegrationURL is present; AWS omits it until InspectionLevel=TARGETED, and then publishes the https://<id>.<region>.sdk.<domain>/<id>/<id>/ form whose challenge.js defines AwsWafIntegration.
7. Cause 6: create_api_key(Scope='REGIONAL', TokenDomains=[...]) then list_api_keys(Scope='REGIONAL') → ApplicationIntegrationURL is a captcha-sdk.awswaf.com host the emulator does not serve; a GET of <url>jsapi.js cannot reach the emulator. After the fix the authority is the emulator's own listener and that path serves 200 JavaScript defining AwsWafCaptcha.
8. Cause 7: create an AppSync GraphQL API with a schema and an echo resolver, create a web ACL whose default action is Block with a CustomResponseBody and whose single rule Allows bodies containing a marker (FieldToMatch Body, OversizeHandling CONTINUE) with CustomRequestHandling inserting a header, AssociateWebACL to the API ARN, confirm with GetWebACLForResource, then POST a short GraphQL body containing the marker and one without → both reach the resolver unchanged ('bare'); AWS allows the first with the inserted header and blocks the second with the custom response, inspecting only the first 8 KB.
9. Re-replay the eight check ids in trace_ids to confirm.
