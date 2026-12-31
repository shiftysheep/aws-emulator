Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.bot-control-catalog-lists-targeted-rules-their-labels-and-versions-past-3
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.bot-control-catalog-lists-targeted-rules-their-labels-and-versions-past-3|run#12|AssertionError|assert DDOS_RULES <= ddos_rules, (
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 1043ded3d239bcec00e3369849d638929656cbdc

# wafv2: DescribeManagedRuleGroup for AWSManagedRulesAntiDDoSRuleSet omits the DDoSRequests rule, listing only two of the group's three rules

> _Note: this issue was identified against the code base at commit `1043ded3d239bcec00e3369849d638929656cbdc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeManagedRuleGroup

## Description
Cause 1 of 1: DescribeManagedRuleGroup(VendorName='AWS', Name='AWSManagedRulesAntiDDoSRuleSet', Scope='REGIONAL') returns a Rules list that is missing the DDoSRequests rule. Failing check: wafv2.bot-control-catalog-lists-targeted-rules-their-labels-and-versions-past-3.

AWS: DescribeManagedRuleGroup answers with the full rule inventory of the named AWS-managed rule group — Smithy: DescribeManagedRuleGroupResponse.Rules targets RuleSummaries (a list), with Capacity, LabelNamespace, AvailableLabels and ConsumedLabels alongside it; the modeled refusals are WAFNonexistentItemException / WAFInvalidParameterException and none of them is in play here (the call succeeds, 200). The model does not enumerate the member rules of any managed group — recorded behavior and the AWS anti-DDoS managed rule group documentation referenced by the check (https://docs.aws.amazon.com/waf/latest/developerguide/aws-managed-rule-groups-anti-ddos.html) define the group as carrying exactly three rules: ChallengeAllDuringEvent, ChallengeDDoSRequests and DDoSRequests, each with its own Action.

Emulator: the call returns 200 but Rules contains only ['ChallengeAllDuringEvent', 'ChallengeDDoSRequests'] — DDoSRequests is absent from the group's catalog entry. The two rules that are listed are correct, so the group exists and is served; it is the inventory that is short one rule.

Why: a client that enumerates the anti-DDoS group to build a WebACL with per-rule RuleActionOverrides or ExcludedRules cannot discover or target DDoSRequests at all; any override or exclusion naming it will be rejected as an unknown rule, and capacity/behaviour planning done from the catalog is computed from a group two-thirds the real size. Console-style and IaC tooling that renders the rule list shows an incomplete group.

Fix: the static managed-rule-group catalog that backs DescribeManagedRuleGroup in the wafv2 crate — the AWSManagedRulesAntiDDoSRuleSet entry must carry all three rules (and an Action for each, as the check also asserts for the two present); the handler itself is serving the entry correctly.

Traces: wafv2.bot-control-catalog-lists-targeted-rules-their-labels-and-versions-past-3 (the Bot Control assertions in the same check — version listing past Version_3.0, common/TGT_ rules, their awswaf:managed:aws:bot-control: labels, and CheckCapacity agreement — all passed; the check fails only on the anti-DDoS rule inventory).

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 320/338 passed; wafv2 scored 241/246.

Expected (AWS): DescribeManagedRuleGroup(VendorName='AWS', Name='AWSManagedRulesAntiDDoSRuleSet', Scope='REGIONAL')['Rules'] contains the names ChallengeAllDuringEvent, ChallengeDDoSRequests and DDoSRequests, each entry carrying an Action.

Actual (emulator): AssertionError: AWSManagedRulesAntiDDoSRuleSet lacks ['DDoSRequests']; it listed ['ChallengeAllDuringEvent', 'ChallengeDDoSRequests'] (check_wafv2_bot_control_catalog_lists_targeted_rules_their_labels_and_versions_past_3.py line 96). No error code or non-2xx status is involved — the response is well-formed and 200, the Rules list is simply incomplete.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running wafv2.bot-control-catalog-lists-targeted-rules-their-labels-and-versions-past-3.
2. Or directly: wafv2.describe_managed_rule_group(VendorName='AWS', Name='AWSManagedRulesAntiDDoSRuleSet', Scope='REGIONAL').
3. Observe Rules = [{'Name': 'ChallengeAllDuringEvent', ...}, {'Name': 'ChallengeDDoSRequests', ...}] — no DDoSRequests entry.
4. Requirement: all three documented rules are listed, each with an Action.
