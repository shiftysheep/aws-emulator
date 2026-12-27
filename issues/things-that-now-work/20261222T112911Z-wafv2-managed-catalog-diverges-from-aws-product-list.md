Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-catalog-describe-all-managed-products
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-catalog-describe-all-managed-products wafv2-catalog-describe-all-managed-products-cloudfront wafv2-catalog-list-available-managed-rule-groups wafv2-catalog-list-available-managed-rule-groups-cloudfront
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|DescribeAllManagedProducts|2xx->2xx|$.ManagedProducts[*]
Issue-Key: wafv2|ListAvailableManagedRuleGroups|2xx->2xx|$.ManagedRuleGroups[Name="AWSManagedRulesAISecurityRuleSet"].Description
Issue-Related: 20261217T011258Z-wafv2-managed-rule-group-catalog-is-missing-the-api.md
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 90f472c4671da63bc805ebb36f4ecfb772337480

# wafv2 managed catalog diverges from AWS: product list truncated to AWS vendors and rule group entries still wrong

> _Note: this issue was identified against the code base at commit `90f472c4671da63bc805ebb36f4ecfb772337480`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAllManagedProducts

## Description
Three causes in the static catalog WAFv2 publishes about which managed rule groups and managed products exist. All three are the same fault seen from three read paths: the emulator's catalog table holds only the Amazon Web Services vendor rows it was seeded with, in its own order and with its own wording, instead of the catalog WAF publishes.

Cause 1 of 3: DescribeAllManagedProducts (Scope REGIONAL) returns a catalog that diverges from entry 11 onward.
AWS: Smithy DescribeAllManagedProducts takes Scope (required) and returns ManagedProducts (list of ManagedProductDescriptor with VendorName, ManagedRuleSetName, ProductId, ProductLink, ProductTitle, ProductDescription, SnsTopicArn, IsVersioningSupported, IsAdvancedManagedRuleSet); modeled errors WAFInternalErrorException (500), WAFInvalidOperationException (400), WAFInvalidParameterException (400). Recorded behavior: the catalog is NOT AWS-only — after the Amazon Web Services Managed Rules rows it continues with Amazon Web Services Marketplace seller rows, each carrying a seller VendorName (for example F5, ThreatSTOP), a ManagedRuleSetName, a marketplace ProductLink (https://aws.amazon.com/marketplace/pp/<listing-id>), SnsTopicArn 'n/a', IsVersioningSupported false and IsAdvancedManagedRuleSet false. The recording runs to roughly fifty entries.
Emulator: 200, but the array holds a different row at every position from index 11 to the end — at index 11 the recording has the seller row ManagedRuleSetName 'OWASP_Managed' (VendorName F5) while the emulator has an Amazon Web Services row ('AWSManagedRulesCommonRuleSet'), at index 12 the recording has 'Managed_ITAR_OFAC' (VendorName ThreatSTOP) while the emulator has 'AWSManagedRulesAdminProtectionRuleSet', and so on through index 48; no Marketplace-seller row appears anywhere in the emulator's answer, so no row carries a ProductLink or SnsTopicArn 'n/a'.
Why: this operation IS the discovery surface for managed products. A client enumerating it to pick a rule group, to resolve a ProductId it must pass to later calls, or to find the SNS topic to subscribe to, finds neither the Marketplace products nor their ProductIds and links, and any index- or count-based assertion over the catalog disagrees with AWS.
Fix: the managed-product catalog data (the catalog component of services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs) — the seeded rows and their order, extended with the Marketplace-seller rows. Hypothesis: the catalog was seeded from the Amazon Web Services Managed Rules list only.
Traces: wafv2-catalog-describe-all-managed-products#task#1.

Cause 2 of 3: DescribeAllManagedProducts (Scope CLOUDFRONT) diverges the same way.
AWS: as Cause 1; recorded behavior shows the CLOUDFRONT catalog carrying the same Marketplace-seller rows (one more entry than the REGIONAL recording — the keys run to index 49).
Emulator: 200 with the same AWS-vendor-only list served for CLOUDFRONT, diverging at every index from 11 to 49.
Why: as Cause 1, for distribution-scoped clients; a caller cannot tell from the emulator which products are offered at the edge.
Fix: the same catalog component, for the CLOUDFRONT scope lookup.
Traces: wafv2-catalog-describe-all-managed-products-cloudfront#task#1.

Cause 3 of 3: ListAvailableManagedRuleGroups still omits AWSManagedRulesAPISecurityRuleSet, and now returns AWSManagedRulesAISecurityRuleSet with emulator-authored Description text.
AWS: Smithy ListAvailableManagedRuleGroups returns ManagedRuleGroups (ManagedRuleGroupSummary: VendorName, Name, Description, VersioningSupported). Recorded behavior: the AWS vendor catalog contains AWSManagedRulesAPISecurityRuleSet with VersioningSupported true and Description 'The API Security rule group contains rules that detect JWT attack constructs such as unsigned tokens, key confusion and key identifier injection, and behavioral attacks for object level authorization abuse, enumeration, credential stuffing, and probing of API routes and arguments.', and AWSManagedRulesAISecurityRuleSet with Description 'The AI Security rule group contains rules that classify LLM, MCP and Agent2Agent traffic, enforce compliance to the MCP and Agent2Agent protocols. It integrates with Amazon Bedrock Guardrails to evaluate content on both the request and the response, helping protect against prompt injection, jailbreak attempts, harmful content and sensitive data disclosure.' The Description text is fixed per rule group — it is not derived from the request.
Emulator: 200; the AWSManagedRulesAPISecurityRuleSet entry is absent entirely, and the AWSManagedRulesAISecurityRuleSet entry is present but described as 'Provides protection for generative AI applications against prompt injection, prompt attacks and other misuse of a model-backed endpoint. The rule group always runs its own inspections, and can also use Amazon Bedrock Guardrails to inspect web requests, or web requests and responses.' — wording WAF never publishes.
Why: a client that discovers rule groups from this listing still cannot find the API Security rule group, so a deployment referencing it is unreachable through discovery; and a client matching on the AI Security group's published description gets text that is not AWS's.
Note: open issue 20261217T011258Z-wafv2-managed-rule-group-catalog-is-missing-the-api.md covers the earlier state of this listing (both groups absent) and the CheckCapacity undercount; the replay no longer attributes this cluster to it (the AI Security group is now present, with wrong text, and the API Security group is still missing), so this cause is filed here rather than assumed covered. Open issue 20261216T210048Z-iam-sts-wafv2-… records CreateWebACL refusing AWSManagedRulesAISecurityRuleSet, which is the write-side view of the same catalog.
Fix: the managed rule group catalog (the catalog component of services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs) — add the missing AWS-vendor group for both scopes and correct the AI Security group's Description to WAF's published sentence.
Traces: wafv2-catalog-list-available-managed-rule-groups#task#1 (cluster also covers wafv2-catalog-list-available-managed-rule-groups-cloudfront#task#1).

## Evidence
Cause 1 — fixture wafv2-catalog-describe-all-managed-products step task#1, verdict mismatch, status 200 expected and 200 actual. $.ManagedProducts[11]: expected {'VendorName': 'F5', 'ManagedRuleSetName': 'OWASP_Managed', 'ProductId': 'b2430cdc-707c-418d-b253-871f4c0bd53d', 'ProductLink': 'https://aws.amazon.com/marketplace/pp/B077PJGPWH', 'ProductTitle': 'Web Exploits OWASP Rules', 'SnsTopicArn': 'n/a', 'IsVersioningSupported': False, 'IsAdvancedManagedRuleSet': False}, got {'VendorName': 'AWS', 'ManagedRuleSetName': 'AWSManagedRulesCommonRuleSet', 'ProductId': 'be970441-e25f-48c9-a2a2-86b87dea319e', 'ProductTitle': 'Core rule set (CRS)', ...}. $.ManagedProducts[12]: expected the ThreatSTOP 'Managed_ITAR_OFAC' row, got 'AWSManagedRulesAdminProtectionRuleSet'. Divergent keys continue for every index through $.ManagedProducts[48].
Cause 2 — fixture wafv2-catalog-describe-all-managed-products-cloudfront step task#1, same verdict and the same per-index divergence, keys running through $.ManagedProducts[49].
Cause 3 — fixture wafv2-catalog-list-available-managed-rule-groups step task#1 (cluster also wafv2-catalog-list-available-managed-rule-groups-cloudfront#task#1), status 200 both sides. $.ManagedRuleGroups[Name="AWSManagedRulesAPISecurityRuleSet"]: expected {'VendorName': 'AWS', 'Name': 'AWSManagedRulesAPISecurityRuleSet', 'VersioningSupported': True, 'Description': 'The API Security rule group contains rules that detect JWT attack constructs such as unsigned tokens, key confusion and key identifier injection, and behavioral attacks for object level authorization abuse, enumeration, credential stuffing, and probing of API routes and arguments.'}, got None. $.ManagedRuleGroups[Name="AWSManagedRulesAISecurityRuleSet"].Description: expected 'The AI Security rule group contains rules that classify LLM, MCP and Agent2Agent traffic, enforce compliance to the MCP and Agent2Agent protocols. It integrates with Amazon Bedrock Guardrails to evaluate content on both the request and the response, helping protect against prompt injection, jailbreak attempts, harmful content and sensitive data disclosure.', got 'Provides protection for generative AI applications against prompt injection, prompt attacks and other misuse of a model-backed endpoint. The rule group always runs its own inspections, and can also use Amazon Bedrock Guardrails to inspect web requests, or web requests and responses.'

## Steps to Reproduce
1. Call DescribeAllManagedProducts with Scope REGIONAL (fixture wafv2-catalog-describe-all-managed-products, step task#1): the returned ManagedProducts list contains only Amazon Web Services vendor rows — no Marketplace-seller row (no entry with a ProductLink or SnsTopicArn 'n/a') appears, and every entry from index 11 on differs from the recording.
2. Call DescribeAllManagedProducts with Scope CLOUDFRONT (fixture wafv2-catalog-describe-all-managed-products-cloudfront, step task#1): same list, same divergence from index 11 through 49.
3. Call ListAvailableManagedRuleGroups with VendorName AWS and Scope REGIONAL (fixture wafv2-catalog-list-available-managed-rule-groups, step task#1), then with Scope CLOUDFRONT (…-cloudfront, step task#1): AWSManagedRulesAPISecurityRuleSet is absent from both listings, and the AWSManagedRulesAISecurityRuleSet entry carries emulator-authored Description text instead of WAF's.

## Resolution

Cause 3 — FIXED. The managed rule group catalogue (`services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/catalog.rs`) now publishes `AWSManagedRulesAPISecurityRuleSet`, and the `AWSManagedRulesAISecurityRuleSet` entry carries its publisher's description instead of emulator-authored wording. Every reader builds from that one catalogue, so the group is now listed, reported as a managed product, described with its capacity and rules, offered a version, and accepted by a `ManagedRuleGroupStatement` that names it. Both `wafv2-catalog-list-available-managed-rule-groups` fixtures replay clean.

Causes 1 and 2 — DECLINED. `DescribeAllManagedProducts` already reports the union both vendor families publish, in both scopes; what remains divergent is reference DATA — which further Amazon Web Services Marketplace listings exist, and the `ProductId`, `ProductTitle` and `ProductLink` each vendor assigns its product. No AWS rule computes a vendor-assigned `ProductId`, and no source available in this checkout states the remaining listings, so satisfying `$.ManagedProducts[*]` would mean transplanting the recorded array itself rather than following a rule. The catalogue's policy is to publish a listing only once a source states both the identity it is published under and the texts its descriptor carries, so no half-sourced row was added and no publisher text was invented.
