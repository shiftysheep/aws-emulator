Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-catalog-list-firewall-rule-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-catalog-list-firewall-rule-types route53resolver-dns-firewall-rule-group-and-rules
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|ListFirewallRuleTypes|2xx->2xx|$.FirewallRuleTypes[*]
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 41f4b68c555944b5f17811ddb091688115c9a4f1

# route53resolver ListFirewallRuleTypes serves a rule-type catalogue whose membership and order diverge from AWS

> _Note: this issue was identified against the code base at commit `41f4b68c555944b5f17811ddb091688115c9a4f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFirewallRuleTypes

## Description
Two divergent clusters, both caused by the single static rule-type catalogue that backs ListFirewallRuleTypes: it is missing a whole vendor's PartnerThreatProtection rows and emits the rows it does have in an order AWS does not use, so every position from the first divergent index onward is shifted and compares wrong. This is NOT the already-open issue 20261216T223040Z-route53resolver-listfirewallruletypes-refuses-any-ruletype-filter-outside-a.md, which concerns refusal of the RuleType FILTER; this is about the CONTENT of the 200 response. It also is not covered by the resolved issue 20261215T031726Z-route53resolver-listfirewallruletypes-omits-the-partnerthreatprotection-rule-type-family.md: that fix added the Palo Alto Networks rows only, and a resolved issue never covers a live failure.

Cause 1 of 2 (fixture route53resolver-catalog-list-firewall-rule-types, step task#1): a catalogue listing answers HTTP 200, but the served FirewallRuleTypes list diverges at 66 positions (indices 0 through 65).
AWS: recorded behavior only — Smithy (route53resolver) models ListFirewallRuleTypes.FirewallRuleTypes as a list of FirewallRuleTypeDefinition and enumerates no catalogue content, so the recording is the requirement. The recorded response begins with the PartnerThreatProtection rows of the Infoblox vendor: RuleType 'PartnerThreatProtection', Values INFOBLOX_INFORMATIONAL, INFOBLOX_LOW_RISK, INFOBLOX_MEDIUM_RISK, INFOBLOX_HIGH_RISK, each with Description 'Threat protection powered by Infoblox', DisplayName 'Infoblox - <tier>' and SubscriptionInfo {VendorName 'Infoblox', ProductId 'prod-hj7btqc2xlacw'}; the Palo Alto Networks PartnerThreatProtection rows follow, and the Amazon Web Services-managed FirewallAdvancedContentCategory rows come after the partner rows.
Emulator: serves no Infoblox rows at all. Index 0 is the Palo Alto Networks row {RuleType 'PartnerThreatProtection', Value 'PANW_DYNAMIC_DNS_HOSTED_DOMAINS', DisplayName 'Palo Alto Networks - Dynamic DNS Hosted Domains', Description 'Threat protection powered by Palo Alto Networks', SubscriptionInfo {VendorName 'Palo Alto Networks', ProductId 'prod-mc6bdgaeu2tfm'}}, index 1 PANW_PARKED_DOMAINS, index 2 PANW_PROXY_AVOIDANCE_AND_ANONYMIZERS, and so on — i.e. the Palo Alto rows occupy the positions AWS gives to Infoblox, and the Palo Alto rows themselves are ordered differently from the recording.

Cause 2 of 2 (fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12): the same operation diverges at 56 positions (indices 4 through 59); indices 0 through 3 agree.
AWS: recorded behavior only — the recording still has PartnerThreatProtection / Palo Alto Networks rows at indices 4 onward (Values PANW_NEWLY_REGISTERED_DOMAINS, PANW_GRAYWARE_DOMAINS, PANW_PHISHING_DOMAINS, PANW_MALWARE_DOMAINS, each Description 'Threat protection powered by Palo Alto Networks', SubscriptionInfo {VendorName 'Palo Alto Networks', ProductId 'prod-mc6bdgaeu2tfm'}), so the complete partner block precedes the Amazon Web Services-managed categories.
Emulator: from index 4 it has already moved on to FirewallAdvancedContentCategory rows (Value 'ADULT_CONTENT' / DisplayName 'Adult content', 'ALCOHOL_AND_TOBACCO' / 'Alcohol and tobacco', 'CRIMINAL_ACTIVITY' / 'Criminal activity', ... each Description 'Matches DNS queries for domains in the Amazon Web Services-managed <category> content category.'), because its partner block is short by the missing vendor's rows.

Why: a client that reads the rule-type catalogue to discover which managed and partner threat-protection domain lists it may reference — the documented way to build a DNS Firewall rule against a managed list — never sees the Infoblox PartnerThreatProtection variants, so those rules can never be constructed against the emulator. Any client that indexes, paginates (the operation is paginated on FirewallRuleTypes with MaxResults/NextToken) or diffs the catalogue positionally reads a different row than it would on AWS from the first divergent index onward, because a missing row shifts every later row.

Fix: the ListFirewallRuleTypes handler's static rule-type catalogue (the table it serves FirewallRuleTypeDefinition rows from) — add the missing vendor's PartnerThreatProtection rows with their DisplayName/Description/SubscriptionInfo, and emit the catalogue in AWS's recorded order (the full PartnerThreatProtection block, vendor-grouped as recorded, before the FirewallAdvancedContentCategory block) rather than whatever order the table happens to be declared in. No per-row value from a single recording is a requirement beyond the Value/RuleType/DisplayName/Description/SubscriptionInfo tuples the recording fixes for each catalogue row.

Traces: route53resolver-catalog-list-firewall-rule-types#task#1; route53resolver-dns-firewall-rule-group-and-rules#task#12.

## Evidence
Cause 1 — fixture route53resolver-catalog-list-firewall-rule-types, step task#1, ListFirewallRuleTypes, expected 200 / actual 200, 66 diverging indices:
  $.FirewallRuleTypes[0]: expected {'RuleType': 'PartnerThreatProtection', 'Value': 'INFOBLOX_INFORMATIONAL', 'DisplayName': 'Infoblox - Informational', 'Description': 'Threat protection powered by Infoblox', 'SubscriptionInfo': {'VendorName': 'Infoblox', 'ProductId': 'prod-hj7btqc2xlacw'}}, got {'RuleType': 'PartnerThreatProtection', 'Value': 'PANW_DYNAMIC_DNS_HOSTED_DOMAINS', 'DisplayName': 'Palo Alto Networks - Dynamic DNS Hosted Domains', 'Description': 'Threat protection powered by Palo Alto Networks', 'SubscriptionInfo': {'VendorName': 'Palo Alto Networks', 'ProductId': 'prod-mc6bdgaeu2tfm'}}
  $.FirewallRuleTypes[1]: expected INFOBLOX_LOW_RISK ('Infoblox - Low Risk'), got PANW_PARKED_DOMAINS ('Palo Alto Networks - Parked Domains')
  $.FirewallRuleTypes[2]: expected INFOBLOX_MEDIUM_RISK ('Infoblox - Medium Risk'), got PANW_PROXY_AVOIDANCE_AND_ANONYMIZERS ('Palo Alto Networks - Proxy Avoidance and Anonymizers')
  $.FirewallRuleTypes[3]: expected INFOBLOX_HIGH_RISK ('Infoblox - High Risk'), got a further Palo Alto Networks row
  ... indices 4 through 65 likewise shifted; no row with VendorName 'Infoblox' appears anywhere in the emulator's response.

Cause 2 — fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12, ListFirewallRuleTypes, expected 200 / actual 200, 56 diverging indices (0-3 match):
  $.FirewallRuleTypes[4]: expected {'RuleType': 'PartnerThreatProtection', 'Value': 'PANW_NEWLY_REGISTERED_DOMAINS', 'DisplayName': 'Palo Alto Networks - Newly Registered Domains', 'Description': 'Threat protection powered by Palo Alto Networks', 'SubscriptionInfo': {'VendorName': 'Palo Alto Networks', 'ProductId': 'prod-mc6bdgaeu2tfm'}}, got {'RuleType': 'FirewallAdvancedContentCategory', 'Value': 'ADULT_CONTENT', 'DisplayName': 'Adult content', 'Description': 'Matches DNS queries for domains in the Amazon Web Services-managed adult content content category.'}
  $.FirewallRuleTypes[5]: expected PANW_GRAYWARE_DOMAINS, got ALCOHOL_AND_TOBACCO
  $.FirewallRuleTypes[6]: expected PANW_PHISHING_DOMAINS, got CRIMINAL_ACTIVITY
  $.FirewallRuleTypes[7]: expected PANW_MALWARE_DOMAINS, got a further FirewallAdvancedContentCategory row
  ... through index 59.

## Steps to Reproduce
1. Replay fixture route53resolver-catalog-list-firewall-rule-types, step task#1: call route53resolver:ListFirewallRuleTypes with no RuleType filter. The response is 200 but FirewallRuleTypes[0] is a Palo Alto Networks PartnerThreatProtection row; AWS returns the Infoblox PartnerThreatProtection rows (INFOBLOX_INFORMATIONAL, INFOBLOX_LOW_RISK, INFOBLOX_MEDIUM_RISK, INFOBLOX_HIGH_RISK, SubscriptionInfo VendorName 'Infoblox', ProductId 'prod-hj7btqc2xlacw') there.
2. Scan the whole returned list for any row with SubscriptionInfo.VendorName == 'Infoblox': the emulator returns none.
3. Replay fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12: the same call diverges from index 4, where the emulator has already started the FirewallAdvancedContentCategory block while AWS still has PartnerThreatProtection / Palo Alto Networks rows.
4. Control: the complete PartnerThreatProtection block (all vendors, in the recorded vendor-grouped order) must precede the first FirewallAdvancedContentCategory row.
5. Re-replay both fixture steps above to confirm the fix.
