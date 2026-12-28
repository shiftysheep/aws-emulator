Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-catalog-list-available-managed-rule-groups
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-catalog-list-available-managed-rule-groups wafv2-catalog-list-available-managed-rule-groups-cloudfront wafv2-check-capacity-headers-match-scope-enum
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|ListAvailableManagedRuleGroups|2xx->2xx|$.ManagedRuleGroups[Name="AWSManagedRulesAISecurityRuleSet"]
Issue-Key: wafv2|ListAvailableManagedRuleGroups|2xx->2xx|$.ManagedRuleGroups[Name="AWSManagedRulesAPISecurityRuleSet"]
Issue-Key: wafv2|CheckCapacity|2xx->2xx|$.Capacity
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 4969611d00509e0d46df4a54fb24b5fd96939771

# Managed rule group catalog is missing the API and AI Security rule sets and CheckCapacity undercounts

> _Note: this issue was identified against the code base at commit `4969611d00509e0d46df4a54fb24b5fd96939771`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAvailableManagedRuleGroups

## Description
Two causes in the data WAFv2 publishes about what it can run and what running it costs.

Cause 1 of 2: ListAvailableManagedRuleGroups omits two AWS-vendor rule groups.
AWS: recorded behavior — the AWS vendor catalog includes `AWSManagedRulesAPISecurityRuleSet` ("The API Security rule group contains rules that detect JWT attack constructs such as unsigned tokens, key confusion and key identifier injection, and behavioral attacks for object level authorization abuse, enumeration, credential stuffing, and probing of API routes and arguments.", `VersioningSupported` true) and `AWSManagedRulesAISecurityRuleSet` ("The AI Security rule group contains rules that classify LLM, MCP and Agent2Agent traffic, enforce compliance to the MCP and Agent2Agent protocols. It integrates with Amazon Bedrock Guardrails to evaluate content on both the request and the response, helping protect against prompt injection, jailbreak attempts, harmful content and sensitive data disclosure.", `VersioningSupported` true), for both REGIONAL and CLOUDFRONT scope. Each entry carries `VendorName` `AWS`, `Name`, `Description` and `VersioningSupported`.
Emulator: both entries are absent from the listing (the rest of the catalog matches).
Why: a client that discovers rule groups from this listing cannot find either group, so a deployment that references them is unreachable through discovery — and open issue 20261216T210048Z-iam-sts-wafv2-… records CreateWebACL refusing `AWSManagedRulesAISecurityRuleSet` with WAFNonexistentItemException, which is the same absence seen from the write side. That issue is about the CreateWebACL refusal, not about this listing, so this cause is filed here.
Fix: the managed rule group catalog (the `catalog` component of `services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs`) — add both groups for both scopes. Hypothesis: the catalog predates these two groups.
Traces: wafv2-catalog-list-available-managed-rule-groups#task#1 (cluster also covers wafv2-catalog-list-available-managed-rule-groups-cloudfront#task#1).

Cause 2 of 2: CheckCapacity returns a capacity far above WAF's for the same rule list.
AWS: Smithy `CheckCapacity` returns `Capacity` (`ConsumedCapacity`, `@range(min 0)`) — "the capacity required by the rules and scope"; recorded behavior for the fixture's rule list is 3 WCUs, for both REGIONAL and CLOUDFRONT.
Emulator: 200 with `Capacity` 13 for the same request.
Why: WCU is a hard web-ACL budget (1500 by default), so a caller sizing a rule set against the emulator's arithmetic either over-provisions or, in the other direction, has its capacity checks disagree with what AWS will accept.
Fix: the capacity model (the `capacity` component) — the per-statement cost arithmetic for the statement kinds in this fixture's rule list.
Traces: wafv2-check-capacity-headers-match-scope-enum#task#1 (cluster also covers #task#2, the CLOUDFRONT scope).

Note: the managed PRODUCT catalog (DescribeAllManagedProducts) diverges too, but that is already owned by open issue 20261216T183907Z-wafv2-captcha-api-key-value-integration-url-and.md and is not refiled here.

## Evidence
Cause 1 — verdict `mismatch`, status 200 both sides: `$.ManagedRuleGroups[Name="AWSManagedRulesAPISecurityRuleSet"]` expected the entry above, got None; `$.ManagedRuleGroups[Name="AWSManagedRulesAISecurityRuleSet"]` expected the entry above, got None. Same on the CLOUDFRONT fixture.
Cause 2 — `$.Capacity`: expected 3, got 13 (status 200 both sides, both scopes).

## Steps to Reproduce
1. ListAvailableManagedRuleGroups with VendorName AWS and Scope REGIONAL (fixture wafv2-catalog-list-available-managed-rule-groups, task#1), then with Scope CLOUDFRONT (…-cloudfront, task#1): neither listing contains AWSManagedRulesAPISecurityRuleSet or AWSManagedRulesAISecurityRuleSet.
2. CheckCapacity with the fixture's rule list under Scope REGIONAL (wafv2-check-capacity-headers-match-scope-enum#task#1) and CLOUDFRONT (#task#2): Capacity comes back 13 where WAF reports 3.
