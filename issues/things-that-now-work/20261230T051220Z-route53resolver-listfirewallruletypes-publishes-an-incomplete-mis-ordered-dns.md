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
Issue-Commit: 61de967c7b88c2d30e51073e9b393f2be8fdeecf

# route53resolver ListFirewallRuleTypes publishes an incomplete, mis-ordered DNS Firewall rule-type catalog

> _Note: this issue was identified against the code base at commit `61de967c7b88c2d30e51073e9b393f2be8fdeecf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFirewallRuleTypes

## Description
ListFirewallRuleTypes answers 200 with a FirewallRuleTypes list whose MEMBERSHIP and ORDER both diverge from the catalog AWS publishes. The emulator serves a hard-coded catalog of 34 definitions (12 PartnerThreatProtection feeds + 16 FirewallAdvancedContentCategory + 3 FirewallAdvancedThreatCategory + 3 DnsThreatProtection); the recorded AWS responses carry at least 60-66 definitions, include partner feeds and content categories the emulator never publishes, and report the AWS-managed content categories in a service-defined order that is not the emulator's alphabetical-by-identifier order. Because the SAME catalog is what a rule's FirewallRuleType value is validated against (state::published_rule_type_values / unpublished_rule_type_value), every value AWS publishes but the emulator omits is also refused at CreateFirewallRule/UpdateFirewallRule time.

Two recorded catalog reads diverge; both are the same defect in the published catalog data, so they are bundled here, but each must be closed:

Cause 1 of 2 — unfiltered catalog read diverges from index 4 onward (fixture route53resolver-catalog-list-firewall-rule-types, step task#1).
AWS: recorded behavior only — the Smithy model does not enumerate the catalog (ListFirewallRuleTypes output FirewallRuleTypes -> FirewallRuleTypeDefinitions; RuleTypeName and RuleTypeValue are plain strings with @length 0..128, and SubscriptionInfo names only one example vendor), so the recording is the contract. The recording publishes, among others, the PartnerThreatProtection feeds INFOBLOX_CRITICAL_RISK (DisplayName 'Infoblox - Critical Risk', SubscriptionInfo {VendorName 'Infoblox', ProductId 'prod-hj7btqc2xlacw'}), PANW_HIJACKED_DOMAINS ('Palo Alto Networks - Hijacked Domains') and PANW_COMMAND_AND_CONTROL_DOMAINS ('Palo Alto Networks - Command and Control Domains'), and FirewallAdvancedContentCategory values the emulator does not have at all, including VIOLENCE_AND_HATE_SPEECH / FOR_KIDS / ONLINE_ADS reported in that published order with Description 'Content category: <display name>'. The response runs to at least index 65.
Emulator: answers 200 but serves a shorter, differently ordered list — at index 4 it serves PANW_DYNAMIC_DNS_HOSTED_DOMAINS where AWS serves INFOBLOX_CRITICAL_RISK, at index 10 PANW_PHISHING_DOMAINS where AWS serves PANW_HIJACKED_DOMAINS, at index 14 the content category CRIMINAL_ACTIVITY where AWS serves PANW_COMMAND_AND_CONTROL_DOMAINS, and from there on every remaining index (through 65) is wrong or absent. Its content categories are ordered alphabetically (ADULT_CONTENT, ALCOHOL_AND_TOBACCO, CRIMINAL_ACTIVITY, ...) and carry Description 'Matches DNS queries for domains in the Amazon Web Services-managed criminal activity content category.' instead of AWS's 'Content category: ...' wording.

Cause 2 of 2 — catalog read taken inside the rule-group/rules workflow diverges from index 8 onward (fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12).
AWS: recorded behavior only. The recording serves PANW_COMMAND_AND_CONTROL_DOMAINS at index 8 and then begins the AWS-managed content categories with VIOLENCE_AND_HATE_SPEECH (index 9), FOR_KIDS (10), ONLINE_ADS (11), each RuleType FirewallAdvancedContentCategory with Description 'Content category: <display name>' and no SubscriptionInfo; the response runs to at least index 59.
Emulator: answers 200 and serves PANW_NEWLY_REGISTERED_DOMAINS at index 8, PANW_GRAYWARE_DOMAINS at 9, PANW_PHISHING_DOMAINS at 10, PANW_MALWARE_DOMAINS at 11 — i.e. the partner block has a different length and feed order — and never publishes FOR_KIDS or ONLINE_ADS at any index. Every index from 8 to 59 diverges.

Why: a client that enumerates the rule types to build a picker, or that validates a FirewallRuleType before writing a rule, sees a catalog that is missing feeds and categories AWS sells and offers, and sees them in an order that is not AWS's — so paginated reads (MaxResults/NextToken index into this order) return different pages than AWS for the same cursor, and a rule naming a real published value such as PANW_HIJACKED_DOMAINS, PANW_COMMAND_AND_CONTROL_DOMAINS, INFOBLOX_CRITICAL_RISK, FOR_KIDS or ONLINE_ADS is rejected as unpublished even though AWS accepts it.

Fix: the published-catalog data and its reported order in this service's state, not the handler — the handler only pages what the catalog hands it. The catalog's vendor/feed table, the content-category and threat-category value lists, the per-variant catalog order, and the Description/DisplayName projection for AWS-managed values all need to match the recorded AWS catalog (membership, order and wording). Nothing here is account state, so no handler or serializer change is implied.

Traces: route53resolver-catalog-list-firewall-rule-types#task#1; route53resolver-dns-firewall-rule-group-and-rules#task#12. Code: services/service-com-amazonaws-route53resolver-route53resolver/src/state/firewall_rule_types.rs lines 56-200 (FIREWALL_RULE_TYPE_CATALOG_ORDER, PUBLISHED_CONTENT_CATEGORIES, PUBLISHED_THREAT_CATEGORIES, PUBLISHED_PARTNER_VENDORS) and lines 300-340 (published_partner_definitions / managed_rule_type_definition); handler services/service-com-amazonaws-route53resolver-route53resolver/src/ops/list_firewall_rule_types.rs line 189. No open issue covers this operation (the three open route53resolver issues cover CloudFormation resource types/provisioners and the AssociateResolverQueryLogConfig not-found message).

## Evidence
Cause 1 — fixture route53resolver-catalog-list-firewall-rule-types, step task#1, expected status 200, actual status 200, verdict mismatch:
  $.FirewallRuleTypes[4]: expected {'RuleType': 'PartnerThreatProtection', 'Value': 'INFOBLOX_CRITICAL_RISK', 'DisplayName': 'Infoblox - Critical Risk', 'Description': 'Threat protection powered by Infoblox', 'SubscriptionInfo': {'VendorName': 'Infoblox', 'ProductId': 'prod-hj7btqc2xlacw'}}, got {'RuleType': 'PartnerThreatProtection', 'Value': 'PANW_DYNAMIC_DNS_HOSTED_DOMAINS', ...}
  $.FirewallRuleTypes[10]: expected Value 'PANW_HIJACKED_DOMAINS' (DisplayName 'Palo Alto Networks - Hijacked Domains'), got Value 'PANW_PHISHING_DOMAINS'
  $.FirewallRuleTypes[14]: expected Value 'PANW_COMMAND_AND_CONTROL_DOMAINS' (DisplayName 'Palo Alto Networks - Command and Control Domains'), got {'RuleType': 'FirewallAdvancedContentCategory', 'Value': 'CRIMINAL_ACTIVITY', 'DisplayName': 'Criminal activity', 'Description': 'Matches DNS queries for domains in the Amazon Web Services-managed criminal activity content category.'}
  $.FirewallRuleTypes[15]: expected {'RuleType': 'FirewallAdvancedContentCategory', 'Value': 'VIOLENCE_AND_HATE_SPEECH', 'DisplayName': 'Violence and Hate Speech', 'Description': 'Content category: Violence and Hate Speech'}, missing
  divergence spans $.FirewallRuleTypes[4] and [10] through [65] — 57 positions.

Cause 2 — fixture route53resolver-dns-firewall-rule-group-and-rules, step task#12, expected status 200, actual status 200, verdict mismatch:
  $.FirewallRuleTypes[8]: expected Value 'PANW_COMMAND_AND_CONTROL_DOMAINS', got Value 'PANW_NEWLY_REGISTERED_DOMAINS'
  $.FirewallRuleTypes[9]: expected {'RuleType': 'FirewallAdvancedContentCategory', 'Value': 'VIOLENCE_AND_HATE_SPEECH', 'DisplayName': 'Violence and Hate Speech', 'Description': 'Content category: Violence and Hate Speech'}, got Value 'PANW_GRAYWARE_DOMAINS'
  $.FirewallRuleTypes[10]: expected {'RuleType': 'FirewallAdvancedContentCategory', 'Value': 'FOR_KIDS', 'DisplayName': 'For Kids', 'Description': 'Content category: For Kids'}, got Value 'PANW_PHISHING_DOMAINS'
  $.FirewallRuleTypes[11]: expected {'RuleType': 'FirewallAdvancedContentCategory', 'Value': 'ONLINE_ADS', 'DisplayName': 'Online Ads', 'Description': 'Content category: Online Ads'}, got Value 'PANW_MALWARE_DOMAINS'
  divergence spans $.FirewallRuleTypes[8] through [59] — 52 positions.

In the quoted messages/descriptions the fixed text is the template ('Threat protection powered by <VendorName>' for partner feeds, 'Content category: <DisplayName>' for AWS-managed content categories, DisplayName '<VendorName> - <product name>' for partner feeds); the vendor names, product ids and category identifiers are catalog values, not per-run values.

Emulator source confirming the cause: PUBLISHED_PARTNER_VENDORS publishes 4 Infoblox feeds (INFOBLOX_INFORMATIONAL/LOW_RISK/MEDIUM_RISK/HIGH_RISK — no CRITICAL_RISK) and 8 Palo Alto Networks feeds (no HIJACKED_DOMAINS, no COMMAND_AND_CONTROL_DOMAINS); PUBLISHED_CONTENT_CATEGORIES holds 16 alphabetically ordered identifiers with no FOR_KIDS or ONLINE_ADS.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture route53resolver-catalog-list-firewall-rule-types step task#1 — an unfiltered ListFirewallRuleTypes. Compare the FirewallRuleTypes array element-by-element against the recorded response: positions 4 and 10-65 diverge, and INFOBLOX_CRITICAL_RISK, PANW_HIJACKED_DOMAINS, PANW_COMMAND_AND_CONTROL_DOMAINS, FOR_KIDS and ONLINE_ADS are absent from the emulator's list entirely.
3. Cause 2: replay fixture route53resolver-dns-firewall-rule-group-and-rules step task#12 — the ListFirewallRuleTypes read taken inside the rule-group/rules workflow. Positions 8-59 diverge the same way.
4. Secondary check: call CreateFirewallRule with FirewallRuleType naming one of the values AWS publishes but the emulator omits (e.g. PANW_HIJACKED_DOMAINS or FOR_KIDS); the emulator refuses it as an unpublished rule-type value because the same catalog backs that validation.
