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
Issue-Commit: e78c7102fc0a191aea945864bc61cd06fdb7cd85

# route53resolver ListFirewallRuleTypes publishes an incomplete DNS Firewall rule-type catalog

> _Note: this issue was identified against the code base at commit `e78c7102fc0a191aea945864bc61cd06fdb7cd85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFirewallRuleTypes

## Description
ListFirewallRuleTypes serves a published, service-owned catalog of FirewallRuleTypeDefinition entries. The emulator's catalog is SHORT of the catalog AWS publishes, in both the PartnerThreatProtection variant and the FirewallAdvancedContentCategory variant. Because every definition after the first omission shifts up by one, each response diverges from the recorded one at a long run of indices (41 and 39 indices respectively in the two clusters below), but there are exactly TWO causes, and both are omissions/renames in the one static catalog.

This issue bundles 2 causes. Both must be closed before submitting.

=== Cause 1 of 2: the PartnerThreatProtection variant omits a published Infoblox feed; the whole catalog shifts (fixture route53resolver-catalog-list-firewall-rule-types, step task#1) ===

AWS: recorded behavior only — the Smithy model does not enumerate the catalog. ListFirewallRuleTypes' own doc says the response reports one variant+value combination per definition and that the PartnerThreatProtection variant carries a SubscriptionInfo naming the Marketplace product behind the feed; PartnerValue and SubscriptionInfo are plain strings with no modelled value list (smithy_query query="shape", shape="PartnerValue","SubscriptionInfo"). The recording shows the unfiltered listing leading with the PartnerThreatProtection variant, seller-grouped, and the Infoblox seller publishing a feed at the fifth position of the whole catalog whose Value is INFOBLOX_CRITICAL_RISK, DisplayName "Infoblox - Critical Risk", Description "Threat protection powered by Infoblox", SubscriptionInfo {VendorName "Infoblox", ProductId "prod-hj7btqc2xlacw"} — i.e. the seller publishes a risk-tier feed above the three the emulator knows. Status 200 in both.

Emulator: the Infoblox seller's feed list stops at the risk tiers it already holds, so position 5 of the catalog is already the FIRST feed of the NEXT seller — the replay reports $.FirewallRuleTypes[4] as PANW_DYNAMIC_DNS_HOSTED_DOMAINS / "Palo Alto Networks - Dynamic DNS Hosted Domains" / ProductId prod-mc6bdgaeu2tfm where the recording has the missing Infoblox feed. Every definition after it is off by one for the rest of the response.

Why: the catalog is the ONLY place the service publishes which FirewallRuleType values exist, and in this emulator it is also the gate on rule creation — a value the listing does not report is refused by the rule writers with ValidationException "[RSLVR-02610] Invalid FirewallRuleType value: <value>" (fixed text "[RSLVR-02610] Invalid FirewallRuleType value: ", variable part = the value taken from the request; no trailing period). So a client that discovers a partner feed from real AWS and then creates a rule for it against the emulator gets a wrongful 400 instead of a created rule, and a client that enumerates feeds to render a subscription picker is missing one.

Fix: the PartnerThreatProtection entry of the published rule-type catalog in this service's state — the seller's feed table that the ListFirewallRuleTypes handler pages over. Not the handler's pagination, which indexes correctly into whatever the catalog holds.

Traces: route53resolver-catalog-list-firewall-rule-types#task#1 (ListFirewallRuleTypes, expected 200 / actual 200, first diverging key $.FirewallRuleTypes[4]).

=== Cause 2 of 2: the FirewallAdvancedContentCategory variant omits several published content categories and renames one (fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12) ===

AWS: recorded behavior only — FirewallAdvancedContentCategoryValue is a plain string and the model enumerates no categories; FirewallAdvancedContentCategoryConfig$Category's doc says to call ListFirewallRuleTypes with RuleType=FirewallAdvancedContentCategory to retrieve the available categories, so the listing IS the published vocabulary. The recording reports content-category definitions the emulator does not publish at all — Value LIFESTYLE / DisplayName "Lifestyle", HOME_AND_GARDEN / "Home and Garden", SPORTS_AND_RECREATION / "Sports and Recreation", VEHICLES / "Vehicles", FINANCIAL_SERVICES / "Financial Services" — and reports the criminal-content category under the identifier CRIMINAL_AND_ILLEGAL_ACTIVITIES / "Criminal and Illegal Activities". Each definition's Description is the fixed text "Content category: " followed by that category's DisplayName; a content-category definition carries no SubscriptionInfo. Status 200 in both.

Emulator: the content-category table holds neither LIFESTYLE, HOME_AND_GARDEN, SPORTS_AND_RECREATION, VEHICLES nor FINANCIAL_SERVICES, and spells the criminal-content category CRIMINAL_ACTIVITY / "Criminal Activity" instead of CRIMINAL_AND_ILLEGAL_ACTIVITIES / "Criminal and Illegal Activities". The replay therefore reads the emulator's later categories at the recording's positions: $.FirewallRuleTypes[17] expected LIFESTYLE, got SCIENCE; [18] expected HOME_AND_GARDEN, got FAMILY_AND_PARENTING; [19] expected CRIMINAL_AND_ILLEGAL_ACTIVITIES, got PETS; [20] expected SPORTS_AND_RECREATION, got CAREER_AND_JOB_SEARCH; [21] expected VEHICLES, got RELIGION; [22] expected FINANCIAL_SERVICES, got the next category in the emulator's order — the same off-by-N shift running to the end of the page. (The equivalent run appears in cause 1's unfiltered listing from $.FirewallRuleTypes[23] on, where the recording has LIFESTYLE and the emulator serves ALCOHOL_AND_TOBACCO; it is the same table.)

Why: same knock-on as cause 1 and worse, because content categories are the common case — a client that creates a FirewallAdvancedContentCategory rule for a category AWS publishes (LIFESTYLE, HOME_AND_GARDEN, SPORTS_AND_RECREATION, VEHICLES, FINANCIAL_SERVICES) or that uses AWS's spelling CRIMINAL_AND_ILLEGAL_ACTIVITIES is refused 400 ValidationException "[RSLVR-02610] Invalid FirewallRuleType value: <value>" by this emulator for a value real DNS Firewall accepts, and anything that paginates or index-addresses the catalog reads the wrong definition at every position past the first gap.

Fix: the FirewallAdvancedContentCategory entry of the published rule-type catalog in this service's state — the content-category value table (and the single renamed identifier), which is also what the rule writers validate a value against, so correcting it fixes both the listing and the wrongful rule-create refusal. The DisplayName/Description derivations are correct and need no change.

Traces: route53resolver-dns-firewall-rule-group-and-rules#task#12 (ListFirewallRuleTypes, expected 200 / actual 200, first diverging key $.FirewallRuleTypes[17]); the same table also drives the tail of route53resolver-catalog-list-firewall-rule-types#task#1.

Neither cause is covered by any open issue. The open route53resolver issue 20261123T174035Z-route53resolver-route-53-resolver-associateresolverquerylogconfig-not-found-refusal-serves.md is about an AssociateResolverQueryLogConfig refusal message and owns the only other divergence in this corpus; the three open cloudformation__route53resolver issues are about CloudFormation provisioning of Resolver resources, not about this catalog.

## Evidence
Replay of simparity-wire-aws-v1 (594 steps, 590 passed, 3 mismatched; 2 net-new, the third owned by an existing issue).

Cause 1 — fixture route53resolver-catalog-list-firewall-rule-types, step task#1, ListFirewallRuleTypes, expected status 200, actual status 200, verdict mismatch. 41 diverging keys, starting at $.FirewallRuleTypes[4]:
  expected {'RuleType': 'PartnerThreatProtection', 'Value': 'INFOBLOX_CRITICAL_RISK', 'DisplayName': 'Infoblox - Critical Risk', 'Description': 'Threat protection powered by Infoblox', 'SubscriptionInfo': {'VendorName': 'Infoblox', 'ProductId': 'prod-hj7btqc2xlacw'}}
  actual   {'RuleType': 'PartnerThreatProtection', 'Value': 'PANW_DYNAMIC_DNS_HOSTED_DOMAINS', 'DisplayName': 'Palo Alto Networks - Dynamic DNS Hosted Domains', 'Description': 'Threat protection powered by Palo Alto Networks', 'SubscriptionInfo': {'VendorName': 'Palo Alto Networks', 'ProductId': 'prod-mc6bdgaeu2tfm'}}
and continuing into the content-category variant:
  $.FirewallRuleTypes[23] expected Value LIFESTYLE (DisplayName 'Lifestyle', Description 'Content category: Lifestyle'), got ALCOHOL_AND_TOBACCO
  $.FirewallRuleTypes[24] expected HOME_AND_GARDEN, got CRIMINAL_ACTIVITY
  $.FirewallRuleTypes[25] expected CRIMINAL_AND_ILLEGAL_ACTIVITIES, got DATING
  $.FirewallRuleTypes[26] expected SPORTS_AND_RECREATION, got the following emulator category

Cause 2 — fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12, ListFirewallRuleTypes, expected status 200, actual status 200, verdict mismatch. 39 diverging keys, starting at $.FirewallRuleTypes[17]:
  [17] expected {'RuleType': 'FirewallAdvancedContentCategory', 'Value': 'LIFESTYLE', 'DisplayName': 'Lifestyle', 'Description': 'Content category: Lifestyle'}, got Value 'SCIENCE'
  [18] expected HOME_AND_GARDEN ('Home and Garden'), got FAMILY_AND_PARENTING
  [19] expected CRIMINAL_AND_ILLEGAL_ACTIVITIES ('Criminal and Illegal Activities'), got PETS
  [20] expected SPORTS_AND_RECREATION ('Sports and Recreation'), got CAREER_AND_JOB_SEARCH
  [21] expected VEHICLES ('Vehicles'), got RELIGION
  [22] expected FINANCIAL_SERVICES ('Financial Services'), got the next emulator category

Both clusters are pure catalog-content divergences: the status, the envelope, the member names, the DisplayName titling and the 'Content category: ' / 'Threat protection powered by ' description prefixes all match; only WHICH definitions the catalog contains, and therefore which definition sits at each index, differs.

Knock-on, from the emulator's own source: the published catalog is also the gate on rule creation — a FirewallRuleType value the catalog does not carry is refused with 400 ValidationException message '[RSLVR-02610] Invalid FirewallRuleType value: <value>' (services/service-com-amazonaws-route53resolver-route53resolver/src/state/firewall_rule_types.rs:509-515). The catalog tables are PUBLISHED_PARTNER_VENDORS (same file, lines 219-255; Infoblox feeds at 223-228) and PUBLISHED_CONTENT_CATEGORIES (lines 96-120); the handler that pages them is services/service-com-amazonaws-route53resolver-route53resolver/src/ops/list_firewall_rule_types.rs:189-200.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture route53resolver-catalog-list-firewall-rule-types, step task#1 — an unfiltered ListFirewallRuleTypes (no RuleType filter). Compare $.FirewallRuleTypes[4] against the recording: the recorded definition is the Infoblox INFOBLOX_CRITICAL_RISK feed, the emulator serves the first Palo Alto Networks feed, and every later index is shifted by one.
4. Cause 2: replay fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12 — the ListFirewallRuleTypes call in the rule-group/rule flow. Compare from $.FirewallRuleTypes[17]: the recorded definitions LIFESTYLE, HOME_AND_GARDEN, CRIMINAL_AND_ILLEGAL_ACTIVITIES, SPORTS_AND_RECREATION, VEHICLES, FINANCIAL_SERVICES are absent from the emulator's content-category catalog (and CRIMINAL_ACTIVITY is served in place of CRIMINAL_AND_ILLEGAL_ACTIVITIES), so the emulator's later categories appear at those positions.
5. Knock-on check: call CreateFirewallRule with FirewallRuleType = FirewallAdvancedContentCategory and Category = LIFESTYLE (or HOME_AND_GARDEN / SPORTS_AND_RECREATION / VEHICLES / FINANCIAL_SERVICES / CRIMINAL_AND_ILLEGAL_ACTIVITIES), and with PartnerThreatProtection value INFOBLOX_CRITICAL_RISK. The emulator refuses each with 400 ValidationException '[RSLVR-02610] Invalid FirewallRuleType value: <value>'; real DNS Firewall creates the rule.
