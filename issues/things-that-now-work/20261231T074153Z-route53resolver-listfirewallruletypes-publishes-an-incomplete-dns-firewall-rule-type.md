Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-catalog-list-firewall-rule-types
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-catalog-list-firewall-rule-types route53resolver-dns-firewall-rule-group-and-rules
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|ListFirewallRuleTypes|2xx->2xx|$.FirewallRuleTypes[*]
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 8dc5e53ee1adb31cd49d4ee36943d98eabadbdb7

# ListFirewallRuleTypes publishes an incomplete DNS Firewall rule-type catalog

> _Note: this issue was identified against the code base at commit `8dc5e53ee1adb31cd49d4ee36943d98eabadbdb7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFirewallRuleTypes

## Description
ListFirewallRuleTypes serves a published rule-type catalog that is MISSING entries AWS publishes. Because the catalog is a fixed, positionally-paged collection, every omission shifts every later position, so a single missing definition diverges the whole tail of the list (and, with MaxResults, the contents of every page after it). The catalog is also the vocabulary CreateFirewallRule/UpdateFirewallRule validate a rule's FirewallRuleType value against, so a value AWS publishes but the emulator omits is additionally refused on write.

Two causes, both on this one service and operation.

Cause 1 of 4 — the PartnerThreatProtection variant omits a published Infoblox feed (fixture route53resolver-catalog-list-firewall-rule-types, step task#1).
AWS: Smithy ListFirewallRuleTypes -> ListFirewallRuleTypesResponse.FirewallRuleTypes (FirewallRuleTypeDefinitions, list of FirewallRuleTypeDefinition{RuleType, Value, DisplayName, Description, SubscriptionInfo}); @paginated{items: FirewallRuleTypes, pageSize: MaxResults, inputToken/outputToken: NextToken}. The model enumerates no values for PartnerValue, so the published feed set is recorded behavior only: the recording returns, among the PartnerThreatProtection definitions, {RuleType: PartnerThreatProtection, Value: INFOBLOX_CRITICAL_RISK, DisplayName: 'Infoblox - Critical Risk', Description: 'Threat protection powered by Infoblox', SubscriptionInfo: {VendorName: 'Infoblox', ProductId: 'prod-hj7btqc2xlacw'}}. Note the shape of the strings rather than the one recorded id: DisplayName is '<VendorName> - <product name>' and Description is the fixed text 'Threat protection powered by' followed by the seller's VendorName; the ProductId is the seller's Marketplace product, a value of service state and not a per-run value.
Emulator: the Infoblox seller publishes only four feeds, so the critical-risk definition never appears and the position it occupies in AWS carries the next seller's first feed instead — at that index the replay reports expected Value INFOBLOX_CRITICAL_RISK, got Value PANW_DYNAMIC_DNS_HOSTED_DOMAINS (HTTP 200 both sides; the divergence is wholly in the body).
Why: a client that enumerates the catalog to offer subscribable partner feeds never sees that feed, and a client that creates a rule naming INFOBLOX_CRITICAL_RISK is refused as an unpublished value even though AWS accepts it. Any client that indexes or pages the list by position reads the wrong definition from the first omission onward.
Fix: the published partner catalog in the route53resolver service's state (the PartnerThreatProtection seller/feed table ListFirewallRuleTypes pages and the rule-write validation checks values against), not the operation handler, which only pages what the catalog hands it.
Traces: route53resolver-catalog-list-firewall-rule-types#task#1.

Cause 2 of 4 — the FirewallAdvancedContentCategory variant omits published content categories (same fixture/step as cause 1 reports them at $.FirewallRuleTypes[18..22]).
AWS: recorded behavior only — FirewallAdvancedContentCategoryValue is a plain string in the model, and the operation's own doc states that this listing is the only place the service publishes the category set ('to retrieve the list of available content categories, call ListFirewallRuleTypes with RuleType set to FirewallAdvancedContentCategory'). The recording returns content-category definitions the emulator has no entry for at all, each shaped {RuleType: FirewallAdvancedContentCategory, Value: <IDENTIFIER>, DisplayName: <identifier as a title>, Description: 'Content category: ' + DisplayName} with no SubscriptionInfo: SCIENCE/'Science', FAMILY_AND_PARENTING/'Family and Parenting', PETS/'Pets', CAREER_AND_JOB_SEARCH/'Career and Job Search', RELIGION/'Religion'. The fixed text is 'Content category:'; the variable part is the category's display name derived from its identifier.
Emulator: at those positions it serves the categories that follow in its own shorter list — expected SCIENCE, got ALCOHOL_AND_TOBACCO; expected FAMILY_AND_PARENTING, got CRIMINAL_ACTIVITY; expected PETS, got DATING; expected CAREER_AND_JOB_SEARCH, got GAMBLING — and the missing categories appear nowhere in the response.
Why: a console or client that renders the available content categories is missing several, and CreateFirewallRule/UpdateFirewallRule reject a FirewallAdvancedContentCategory rule naming one of them as unpublished, so a workflow AWS supports cannot be performed at all.
Fix: the published content-category catalog in the route53resolver service's state (the same table the listing pages and rule-write validation reads).
Traces: route53resolver-catalog-list-firewall-rule-types#task#1.

Cause 3 of 4 — the same omissions corrupt a mid-workflow listing in the rule-group fixture (fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12).
AWS: same operation and output shape as above. At this step the recording's definitions at the diverging positions are the content categories SCIENCE, FAMILY_AND_PARENTING, PETS, CAREER_AND_JOB_SEARCH and RELIGION, in the catalog order the service publishes.
Emulator: those positions carry PartnerThreatProtection definitions and other content categories instead — expected SCIENCE, got PANW_PHISHING_DOMAINS; expected FAMILY_AND_PARENTING, got PANW_COMMAND_AND_CONTROL_DOMAINS; expected PETS, got VIOLENCE_AND_HATE_SPEECH; expected CAREER_AND_JOB_SEARCH, got FOR_KIDS (HTTP 200 both sides). The boundary between the partner section and the managed-category section lands at a different index than AWS's because the partner section is short by one feed and the category section is short by five, so this step's slice of the catalog straddles the shift differently from cause 1's.
Why: a caller that lists rule types in the middle of a rule-group workflow — to pick a FirewallRuleType for a rule it is about to create — reads definitions of the wrong variant at the positions AWS defines, and a NextToken resumed against this catalog resumes at a different definition than it would against AWS.
Fix: the published rule-type catalog in the route53resolver service's state; the catalog's ORDER and section boundaries (partner variant first, then the AWS-managed variants) must be driven by a catalog that holds every published entry.
Traces: route53resolver-dns-firewall-rule-group-and-rules#task#12.

Cause 4 of 4 — positional paging over the short catalog (both steps above, every diverging index past the first omission).
AWS: @paginated over FirewallRuleTypes with MaxResults/NextToken means an offset into the published collection; the definition at a given offset is stable and is the same for every account, since the catalog belongs to the service.
Emulator: the cursor is an offset into the emulator's SHORTER collection, so the replay reports divergence at roughly every index from the first omission to the end of the list (the clusters' keys run into the $.FirewallRuleTypes[60s]) even for definitions the emulator does hold — they are simply at the wrong offsets.
Why: a client that pages the catalog, or stores an offset/NextToken and resumes, lands on a different definition than it would against AWS, and the total count it reports is short.
Fix: once the state catalog is complete and in the published order, the existing offset cursor is correct; no change is needed in the handler's paging itself.
Traces: route53resolver-catalog-list-firewall-rule-types#task#1, route53resolver-dns-firewall-rule-group-and-rules#task#12.

No open issue covers this: the other open route53resolver issues are the CloudFormation Route53Resolver resource-type gaps and the AssociateResolverQueryLogConfig not-found Message divergence (20261123T174035Z-route53resolver-...), none of which touch the rule-type catalog.

## Evidence
Cause 1 & 2 — fixture route53resolver-catalog-list-firewall-rule-types, step task#1, ListFirewallRuleTypes, expected HTTP 200 / actual HTTP 200, body mismatch:
  $.FirewallRuleTypes[4]: expected {'RuleType': 'PartnerThreatProtection', 'Value': 'INFOBLOX_CRITICAL_RISK', 'DisplayName': 'Infoblox - Critical Risk', 'Description': 'Threat protection powered by Infoblox', 'SubscriptionInfo': {'VendorName': 'Infoblox', 'ProductId': 'prod-hj7btqc2xlacw'}}, got {'RuleType': 'PartnerThreatProtection', 'Value': 'PANW_DYNAMIC_DNS_HOSTED_DOMAINS', 'DisplayName': 'Palo Alto Networks - Dynamic DNS Hosted Domains', ...}
  $.FirewallRuleTypes[18]: expected Value 'SCIENCE' (DisplayName 'Science', Description 'Content category: Science'), got Value 'ALCOHOL_AND_TOBACCO'
  $.FirewallRuleTypes[19]: expected 'FAMILY_AND_PARENTING', got 'CRIMINAL_ACTIVITY'
  $.FirewallRuleTypes[20]: expected 'PETS', got 'DATING'
  $.FirewallRuleTypes[21]: expected 'CAREER_AND_JOB_SEARCH', got 'GAMBLING'
  divergence key lists ~46 diverging indices, from $.FirewallRuleTypes[4] through $.FirewallRuleTypes[65].

Cause 3 & 4 — fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12, ListFirewallRuleTypes, expected HTTP 200 / actual HTTP 200, body mismatch:
  $.FirewallRuleTypes[12]: expected Value 'SCIENCE', got 'PANW_PHISHING_DOMAINS'
  $.FirewallRuleTypes[13]: expected 'FAMILY_AND_PARENTING', got 'PANW_COMMAND_AND_CONTROL_DOMAINS'
  $.FirewallRuleTypes[14]: expected 'PETS', got 'VIOLENCE_AND_HATE_SPEECH'
  $.FirewallRuleTypes[15]: expected 'CAREER_AND_JOB_SEARCH', got 'FOR_KIDS'
  $.FirewallRuleTypes[16]: expected 'RELIGION', got an online-ads/other category
  divergence key lists ~44 diverging indices, from $.FirewallRuleTypes[12] through $.FirewallRuleTypes[59].

Emulator source backing the diagnosis (for orientation only):
  services/service-com-amazonaws-route53resolver-route53resolver/src/state/firewall_rule_types.rs:96-115 — PUBLISHED_CONTENT_CATEGORIES holds 18 categories and has no SCIENCE / FAMILY_AND_PARENTING / PETS / CAREER_AND_JOB_SEARCH / RELIGION entry.
  services/service-com-amazonaws-route53resolver-route53resolver/src/state/firewall_rule_types.rs:214-250 — PUBLISHED_PARTNER_VENDORS gives Infoblox four feeds (INFORMATIONAL, LOW_RISK, MEDIUM_RISK, HIGH_RISK) and no CRITICAL_RISK.
  services/service-com-amazonaws-route53resolver-route53resolver/src/state/firewall_rule_types.rs:275-307 — published_rule_type_values is the same table CreateFirewallRule/UpdateFirewallRule validate a rule's value against, so an omitted catalog entry is also an unwritable rule value.
  services/service-com-amazonaws-route53resolver-route53resolver/src/ops/list_firewall_rule_types.rs:189-215 — the handler only filters and pages that catalog by offset.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1/2/4: replay fixture route53resolver-catalog-list-firewall-rule-types, step task#1 — call ListFirewallRuleTypes with no RuleType filter and compare FirewallRuleTypes element-by-element with the recorded response. Index 4 should be the Infoblox critical-risk PartnerThreatProtection definition; indices 18-22 should be the SCIENCE, FAMILY_AND_PARENTING, PETS, CAREER_AND_JOB_SEARCH and RELIGION content categories. Observe the emulator's list is short and every position from index 4 on is offset.
3. Cause 3/4: replay fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12 — the same listing inside the rule-group workflow; indices 12-16 should be those same content categories and instead carry PartnerThreatProtection and other content-category definitions.
4. Cross-check the write path: CreateFirewallRule with FirewallRuleType FirewallAdvancedContentCategory and Category SCIENCE (or PartnerThreatProtection / INFOBLOX_CRITICAL_RISK) is refused as an unpublished value, because the same catalog is the validation vocabulary.
5. A fix is confirmed when both steps replay clean: the catalog contains every published definition, in the published order (PartnerThreatProtection seller-grouped first, then the AWS-managed variants), and offset paging therefore lands on the recorded definition at every index.
